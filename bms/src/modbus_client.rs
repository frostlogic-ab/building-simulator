//! Reads and writes a device over Modbus TCP. No other file knows which library speaks the
//! protocol.
//!
//! [`Client::poll`] reads the device once and writes what the BMS has decided.
//!
//! A device gets one connection, its [`Line`], which is kept. After a request without an answer
//! it is closed, so that a late answer cannot be taken for the next one. The next
//! poll connects again.
//!
//! All devices behind a gateway share one [`Line`]. [`poll_in_turn`] asks them one after another,
//! as the serial line behind the gateway can only carry one request at a time. Otherwise most
//! requests would wait there, and some for longer than the time limit.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use tokio::net::TcpStream;
use tokio::time;
use tokio_modbus::client::{Client as _, Context, tcp};
use tokio_modbus::slave::{Slave, SlaveContext as _};
use tokio_modbus::{Error, ExceptionCode, Request, Response};

use crate::config::{self, Kind, Place, Table};
use crate::points::{Device, Order, Value, in_steps};
use crate::poller::{self, Said};

/// How many registers one request can read. The protocol sets this.
const READABLE: usize = 125;

/// What a device was asked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Asked {
    Read {
        table: Table,
        first: u16,
        count: u16,
    },
    /// Always a holding register.
    Write { address: u16, register: u16 },
}

/// The connection to one device, or to the gateway in front of several.
pub(crate) struct Line {
    address: SocketAddr,
    timeout: Duration,
    /// `None` when it has to connect first.
    connection: Option<Context>,
    /// This end of the last connection.
    from: Option<SocketAddr>,
}

/// Speaks with one device.
pub(crate) struct Client {
    unit: Slave,
    groups: Vec<Group>,
    /// Each request of this poll.
    said: Vec<Said>,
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
    /// Nobody listens at the address, so nobody behind it can be reached either.
    NoConnection(String),
    /// The device could not be reached, or did not answer in time.
    NoAnswer(String),
    /// A connection that worked is gone.
    Broken(String),
    /// The device answered that it cannot do this.
    Refused(ExceptionCode),
}

/// Polls the devices behind one address, one after another. It returns when each has answered or
/// run out of time.
pub(crate) async fn poll_in_turn(
    line: &mut Line,
    devices: Vec<(&mut Device, &mut Client)>,
    now: SystemTime,
) {
    let mut no_connection: Option<String> = None;
    for (device, client) in devices {
        if let Some(why) = &no_connection {
            // It would only take more time to try again for each of them.
            client.not_asked(device, why);
        } else {
            no_connection = client.poll(line, device, now).await.err();
        }
    }
}

impl Client {
    pub(crate) fn new(device: &config::Device) -> Self {
        Self {
            // A device without a unit number has the address for itself.
            unit: device.unit.map_or(Slave::tcp_device(), Slave),
            groups: groups(&device.points),
            said: Vec::new(),
        }
    }

    /// What was said since the last time.
    pub(crate) fn said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }

    fn not_asked(&self, device: &mut Device, why: &str) {
        self.groups.iter().for_each(|it| it.not_read(device));
        device.polled(false, Some(why.to_owned()));
    }

    /// It returns when the device has answered or run out of time.
    ///
    /// # Errors
    /// Why nobody at this address can be reached.
    async fn poll(
        &mut self,
        line: &mut Line,
        device: &mut Device,
        now: SystemTime,
    ) -> Result<(), String> {
        let groups = std::mem::take(&mut self.groups);
        let polled = self.poll_groups(line, &groups, device, now).await;
        self.groups = groups;
        polled
    }

    async fn poll_groups(
        &mut self,
        line: &mut Line,
        groups: &[Group],
        device: &mut Device,
        now: SystemTime,
    ) -> Result<(), String> {
        let mut problem = None;
        let mut groups_left = groups.iter();
        while let Some(group) = groups_left.next() {
            match self.read(line, group, device, now).await {
                Ok(()) => {}
                Err(Failed::Refused(code)) => {
                    problem = Some(format!("cannot read {group}: {code}"));
                    group.not_read(device);
                }
                Err(failed) => {
                    // It would only cost more time to ask for the others.
                    group.not_read(device);
                    groups_left.for_each(|it| it.not_read(device));
                    let is_gone = matches!(failed, Failed::NoConnection(_));
                    let why = failed.to_string();
                    device.polled(false, Some(why.clone()));
                    return if is_gone { Err(why) } else { Ok(()) };
                }
            }
        }

        for group in groups {
            match self.write(line, group, device).await {
                Ok(false) => {}
                // What it became, which can be something else. If this fails, the
                // next poll finds out.
                Ok(true) => drop(self.read(line, group, device, now).await),
                Err(why) => {
                    problem = Some(format!("after a write: {why}"));
                    break;
                }
            }
        }
        device.polled(true, problem);
        Ok(())
    }

    async fn read(
        &mut self,
        line: &mut Line,
        group: &Group,
        device: &mut Device,
        now: SystemTime,
    ) -> Result<(), Failed> {
        // It is at most 125.
        let count = group.points.len() as u16;
        let request = Asked::Read {
            table: group.table,
            first: group.first,
            count,
        };
        let had_connection = line.connection.is_some();
        let mut answer = self.ask(line, request).await;
        // Many devices close a connection that was idle for a while, or restart.
        // That does not mean that they are silent.
        if had_connection && matches!(answer, Err(Failed::Broken(_))) {
            answer = self.ask(line, request).await;
        }
        match answer? {
            Response::ReadInputRegisters(registers) | Response::ReadHoldingRegisters(registers)
                if registers.len() == group.points.len() =>
            {
                for (&point, register) in group.points.iter().zip(registers) {
                    let point = device.point_mut(point);
                    let value = decode(point.config(), register);
                    point.read(value, now);
                }
                Ok(())
            }
            _ => {
                line.connection = None;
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
    async fn write(
        &mut self,
        line: &mut Line,
        group: &Group,
        device: &mut Device,
    ) -> Result<bool, String> {
        let mut any = false;
        for (address, &point) in (group.first..).zip(&group.points) {
            let point = device.point_mut(point);
            // A register has no priorities, so nobody can let go of it.
            let Some(Order::Write(value)) = point.next_order() else {
                continue;
            };
            let register = encode(point.config(), value);
            let request = Asked::Write { address, register };
            match self.ask(line, request).await {
                Ok(_) => {
                    point.written();
                    any = true;
                }
                // It was not done, but can be later.
                Err(Failed::Refused(ExceptionCode::ServerDeviceBusy)) => {}
                Err(Failed::Refused(code)) => point.write_refused(code.to_string()),
                Err(failed) => {
                    point.write_unanswered();
                    return Err(failed.to_string());
                }
            }
        }
        Ok(any)
    }

    /// Sends one request, connects first if needed, and notes what was said.
    async fn ask(&mut self, line: &mut Line, asked: Asked) -> Result<Response, Failed> {
        let request = match asked {
            Asked::Read {
                table: Table::Input,
                first,
                count,
            } => Request::ReadInputRegisters(first, count),
            Asked::Read {
                table: Table::Holding,
                first,
                count,
            } => Request::ReadHoldingRegisters(first, count),
            Asked::Write { address, register } => Request::WriteSingleRegister(address, register),
        };
        let answer = line.send(self.unit, request).await;
        let said = match &answer {
            Ok(
                Response::ReadInputRegisters(registers) | Response::ReadHoldingRegisters(registers),
            ) => Ok(registers.clone()),
            Ok(Response::WriteSingleRegister(_, register)) => Ok(vec![*register]),
            Ok(_) => Err("the answer does not fit the request".to_owned()),
            Err(failed) => Err(failed.to_string()),
        };
        self.said.push(Said {
            from: line.from,
            request: poller::Asked::Modbus(asked),
            answer: said.map(poller::Answer::Registers),
            answered: matches!(answer, Ok(_) | Err(Failed::Refused(_))),
        });
        answer
    }
}

impl Line {
    pub(crate) fn new(address: SocketAddr, timeout: Duration) -> Self {
        Self {
            address,
            timeout,
            connection: None,
            from: None,
        }
    }

    pub(crate) fn address(&self) -> SocketAddr {
        self.address
    }

    async fn send(&mut self, unit: Slave, request: Request<'static>) -> Result<Response, Failed> {
        let mut connection = match self.connection.take() {
            Some(connection) => connection,
            None => self.connect().await?,
        };
        connection.set_slave(unit);
        let answer = time::timeout(self.timeout, connection.call(request)).await;
        let answer = answer.map_err(|_| self.no_answer())?;
        let answer = answer.map_err(|error| Failed::Broken(explain(&error)))?;
        // Only now is it certain that no answer is still on its way.
        self.connection = Some(connection);
        answer.map_err(|code| match code {
            // The gateway says this in the place of the device.
            ExceptionCode::GatewayPathUnavailable | ExceptionCode::GatewayTargetDevice => {
                Failed::NoAnswer("the gateway gets no answer from it".to_owned())
            }
            code => Failed::Refused(code),
        })
    }

    async fn connect(&mut self) -> Result<Context, Failed> {
        self.from = None;
        let stream = time::timeout(self.timeout, TcpStream::connect(self.address)).await;
        let stream = stream.map_err(|_| Failed::NoConnection(self.no_answer().to_string()))?;
        let stream =
            stream.map_err(|error| Failed::NoConnection(format!("cannot connect: {error}")))?;
        // Small requests must not wait for more to send. Without this it only gets
        // slower.
        let _ = stream.set_nodelay(true);
        self.from = stream.local_addr().ok();
        Ok(tcp::attach(stream))
    }

    fn no_answer(&self) -> Failed {
        let seconds = self.timeout.as_secs_f64();
        Failed::NoAnswer(format!("no answer within {seconds} s"))
    }
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoConnection(why) | Self::NoAnswer(why) | Self::Broken(why) => f.write_str(why),
            Self::Refused(code) => write!(f, "{code}"),
        }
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

fn decode(point: &config::Point, register: u16) -> Value {
    match point.kind {
        Kind::Switch => Value::Switch(register != 0),
        Kind::Number => Value::Number(in_steps(f64::from(register.cast_signed()), point.step)),
    }
}

/// The value has been rounded to the steps of the register, and fits in it.
fn encode(point: &config::Point, value: Value) -> u16 {
    match value {
        Value::Switch(on) => u16::from(on),
        Value::Number(number) => ((number / point.step).round() as i16).cast_unsigned(),
    }
}

/// Puts points that are next to each other in the same request. A register that
/// no point has is never asked for, because the device may not have it.
fn groups(points: &[config::Point]) -> Vec<Group> {
    let places = points.iter().enumerate();
    let mut order: Vec<_> = places
        .filter_map(|(index, point)| match point.place {
            Place::Register { table, address } => Some((table, address, index)),
            Place::Object { .. } | Place::Node { .. } => None,
        })
        .collect();
    order.sort_unstable();

    let mut groups: Vec<Group> = Vec::new();
    for (table, address, index) in order {
        match groups.last_mut() {
            Some(group) if group.continues_with(table, address) => group.points.push(index),
            _ => groups.push(Group {
                table,
                first: address,
                points: vec![index],
            }),
        }
    }
    groups
}

impl Group {
    fn continues_with(&self, table: Table, address: u16) -> bool {
        let next = usize::from(self.first) + self.points.len();
        self.table == table && next == usize::from(address) && self.points.len() < READABLE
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
