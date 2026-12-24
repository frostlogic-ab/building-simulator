//! Reads and writes the devices over Modbus TCP. No other file knows which
//! library speaks the protocol.
//!
//! [`Poller::poll`] reads every device once and writes what the BMS has decided.
//! It gets the time from its caller, so the BMS can have a time of its own. Only
//! the time limit for an answer is always real.
//!
//! A device gets one connection, which is kept. After a request without an answer
//! it is closed, so that a late answer cannot be taken for the next one. The next
//! poll connects again.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use futures_util::future::join_all;
use tokio::net::TcpStream;
use tokio::time;
use tokio_modbus::client::{Client as _, Context, tcp};
use tokio_modbus::{Error, ExceptionCode, Request, Response};

use crate::config::{self, Project, Table};
use crate::points::{Device, Points};

/// How many registers one request can read. The protocol sets this.
const READABLE: usize = 125;

/// Keeps [`Points`] up to date.
pub struct Poller {
    points: Points,
    /// In the order of the devices.
    clients: Vec<Client>,
    interval: Duration,
    next: SystemTime,
}

impl Poller {
    /// The first poll is due at `now`.
    pub fn new(project: &Project, now: SystemTime) -> Self {
        let timeout = project.poll.timeout;
        let devices = project.devices.iter();
        Self {
            points: Points::new(project),
            clients: devices.map(|it| Client::new(it, timeout)).collect(),
            interval: project.poll.interval,
            next: now,
        }
    }

    pub fn points(&self) -> &Points {
        &self.points
    }

    /// To decide on values. They are written at the next poll.
    pub fn points_mut(&mut self) -> &mut Points {
        &mut self.points
    }

    /// When the next poll is due. Polls are whole intervals apart, however long
    /// each one takes. Those that are missed are left out. After a poll before it
    /// was due, they count from there, because the clock was then set back.
    pub fn next(&self) -> SystemTime {
        self.next
    }

    /// Reads all devices at the same time, and writes what was decided since the
    /// last poll. It returns when each has answered or run out of time.
    pub async fn poll(&mut self, now: SystemTime) {
        self.next = self.next.min(now);
        let late = now.duration_since(self.next).unwrap_or_default();
        let missed = late.as_nanos() / self.interval.as_nanos();
        let missed = u32::try_from(missed).unwrap_or(u32::MAX);
        self.next += self.interval * missed.saturating_add(1);

        let devices = self.points.devices_mut().iter_mut();
        let polls = devices.zip(&mut self.clients);
        join_all(polls.map(|(device, client)| client.poll(device, now))).await;
    }
}

/// The connection to one device.
struct Client {
    address: SocketAddr,
    timeout: Duration,
    groups: Vec<Group>,
    /// `None` when it has to connect first.
    connection: Option<Context>,
}

/// Neighbouring registers, which are read with one request.
#[derive(Debug, PartialEq)]
struct Group {
    table: Table,
    first: u16,
    /// Where the point of each register is in the list of the device.
    points: Vec<usize>,
}

/// Why a request was not done.
enum Failed {
    /// The device could not be reached, or did not answer in time.
    NoAnswer(String),
    /// A connection that worked is gone.
    Broken(String),
    /// The device answered that it cannot do this.
    Refused(ExceptionCode),
}

impl Client {
    fn new(device: &config::Device, timeout: Duration) -> Self {
        Self {
            address: device.address(),
            timeout,
            groups: groups(&device.points),
            connection: None,
        }
    }

    async fn poll(&mut self, device: &mut Device, now: SystemTime) {
        let groups = std::mem::take(&mut self.groups);
        self.poll_groups(&groups, device, now).await;
        self.groups = groups;
    }

    async fn poll_groups(&mut self, groups: &[Group], device: &mut Device, now: SystemTime) {
        let mut problem = None;
        let mut groups_left = groups.iter();
        while let Some(group) = groups_left.next() {
            match self.read(group, device, now).await {
                Ok(()) => {}
                Err(Failed::Refused(code)) => {
                    problem = Some(format!("cannot read {group}: {code}"));
                    group.not_read(device);
                }
                Err(Failed::NoAnswer(why) | Failed::Broken(why)) => {
                    // It would only cost more time to ask for the others.
                    group.not_read(device);
                    groups_left.for_each(|it| it.not_read(device));
                    device.polled(false, Some(why));
                    return;
                }
            }
        }

        for group in groups {
            match self.write(group, device).await {
                Ok(false) => {}
                // What it became, which can be something else. If this fails, the
                // next poll finds out.
                Ok(true) => drop(self.read(group, device, now).await),
                Err(why) => {
                    problem = Some(format!("after a write: {why}"));
                    break;
                }
            }
        }
        device.polled(true, problem);
    }

    async fn read(
        &mut self,
        group: &Group,
        device: &mut Device,
        now: SystemTime,
    ) -> Result<(), Failed> {
        // It is at most 125.
        let count = group.points.len() as u16;
        let request = || match group.table {
            Table::Input => Request::ReadInputRegisters(group.first, count),
            Table::Holding => Request::ReadHoldingRegisters(group.first, count),
        };
        let had_connection = self.connection.is_some();
        let mut answer = self.ask(request()).await;
        // Many devices close a connection that was idle for a while, or restart.
        // That does not mean that they are silent.
        if had_connection && matches!(answer, Err(Failed::Broken(_))) {
            answer = self.ask(request()).await;
        }
        match answer? {
            Response::ReadInputRegisters(registers) | Response::ReadHoldingRegisters(registers)
                if registers.len() == group.points.len() =>
            {
                for (&point, register) in group.points.iter().zip(registers) {
                    device.point_mut(point).read(register, now);
                }
                Ok(())
            }
            _ => {
                self.connection = None;
                let why = format!("it gave the wrong number of registers for {group}");
                Err(Failed::NoAnswer(why))
            }
        }
    }

    /// Writes what was decided for the points in `group`, each on its own, so that
    /// one that is refused does not stop the others. Returns if anything was
    /// accepted.
    ///
    /// # Errors
    /// Why there was no answer. Then nobody knows if the value was written.
    async fn write(&mut self, group: &Group, device: &mut Device) -> Result<bool, String> {
        let mut any = false;
        for (address, &point) in (group.first..).zip(&group.points) {
            let point = device.point_mut(point);
            let Some(register) = point.next_write() else {
                continue;
            };
            let request = Request::WriteSingleRegister(address, register);
            match self.ask(request).await {
                Ok(_) => {
                    point.written();
                    any = true;
                }
                // It was not done, but can be later.
                Err(Failed::Refused(ExceptionCode::ServerDeviceBusy)) => {}
                Err(Failed::Refused(code)) => point.write_refused(code.to_string()),
                Err(Failed::NoAnswer(why) | Failed::Broken(why)) => {
                    point.write_unanswered();
                    return Err(why);
                }
            }
        }
        Ok(any)
    }

    /// Sends one request, and connects first if needed.
    async fn ask(&mut self, request: Request<'static>) -> Result<Response, Failed> {
        let mut connection = match self.connection.take() {
            Some(connection) => connection,
            None => self.connect().await?,
        };
        let answer = time::timeout(self.timeout, connection.call(request)).await;
        let answer = answer.map_err(|_| self.no_answer())?;
        let answer = answer.map_err(|error| Failed::Broken(explain(&error)))?;
        // Only now is it certain that no answer is still on its way.
        self.connection = Some(connection);
        answer.map_err(Failed::Refused)
    }

    async fn connect(&self) -> Result<Context, Failed> {
        let stream = time::timeout(self.timeout, TcpStream::connect(self.address)).await;
        let stream = stream.map_err(|_| self.no_answer())?;
        let stream =
            stream.map_err(|error| Failed::NoAnswer(format!("cannot connect: {error}")))?;
        // Small requests must not wait for more to send. Without this it only gets
        // slower.
        let _ = stream.set_nodelay(true);
        Ok(tcp::attach(stream))
    }

    fn no_answer(&self) -> Failed {
        let seconds = self.timeout.as_secs_f64();
        Failed::NoAnswer(format!("no answer within {seconds} s"))
    }
}

fn explain(error: &Error) -> String {
    match error {
        // The library has no error of its own for this, and gives the last one of
        // the computer, which is often none.
        Error::Transport(error) if error.raw_os_error() == Some(0) => {
            "it closed the connection".to_owned()
        }
        Error::Transport(error) if error.kind() == io::ErrorKind::InvalidData => {
            format!("it does not speak Modbus: {error}")
        }
        Error::Transport(error) => format!("the connection broke: {error}"),
        Error::Protocol(error) => format!("the answer does not fit the request: {error}"),
    }
}

/// Puts points that are next to each other in the same request. A register that
/// no point has is never asked for, because the device may not have it.
fn groups(points: &[config::Point]) -> Vec<Group> {
    let mut order: Vec<_> = points.iter().enumerate().collect();
    order.sort_by_key(|(_, point)| (point.table, point.address));

    let mut groups: Vec<Group> = Vec::new();
    for (index, point) in order {
        match groups.last_mut() {
            Some(group) if group.continues_with(point) => group.points.push(index),
            _ => groups.push(Group {
                table: point.table,
                first: point.address,
                points: vec![index],
            }),
        }
    }
    groups
}

impl Group {
    fn continues_with(&self, point: &config::Point) -> bool {
        let next = usize::from(self.first) + self.points.len();
        self.table == point.table
            && next == usize::from(point.address)
            && self.points.len() < READABLE
    }

    fn not_read(&self, device: &mut Device) {
        for &point in &self.points {
            device.point_mut(point).not_read();
        }
    }
}

/// For example `input registers 0 to 14`.
impl fmt::Display for Group {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { table, first, .. } = self;
        match self.points.len() {
            1 => write!(f, "{table} register {first}"),
            count => {
                let last = usize::from(*first) + count - 1;
                write!(f, "{table} registers {first} to {last}")
            }
        }
    }
}
