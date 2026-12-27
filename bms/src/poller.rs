//! Keeps what the BMS knows up to date, over whatever protocol each device speaks.
//!
//! [`Poller::poll`] asks every device once and writes what the BMS has decided. It gets the time
//! from its caller, so the BMS can have a time of its own. Only the time limit for an answer is
//! always real.
//!
//! Each protocol has a client with the same interface: [`modbus_client`], [`bacnet_client`] and
//! [`opcua_client`].
//!
//! [`Poller::exchanges`] has the last requests, for whoever wants to see what the BMS says on the
//! network.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::{join_all, join3};

use crate::bacnet_client::{self, Network};
use crate::config::{Project, Protocol};
use crate::modbus_client;
use crate::opcua_client::{self, Caller, Security};
use crate::points::{Points, Value};

/// How many of the last requests are kept.
const KEPT: usize = 200;

/// Keeps [`Points`] up to date.
pub struct Poller {
    points: Points,
    /// In the order of the devices.
    clients: Vec<Client>,
    /// The connections to the Modbus devices. Those behind a gateway share one.
    lines: Vec<modbus_client::Line>,
    /// The BACnet networks that the devices are in.
    networks: Vec<Arc<Network>>,
    /// The way to the OPC UA devices.
    caller: Arc<Caller>,
    timeout: Duration,
    interval: Duration,
    next: SystemTime,
    exchanges: VecDeque<Exchange>,
    /// How many there have been, also those that are not kept any more.
    exchanged: u64,
}

/// A request to a device, and how it answered. Or a notice from a device, which nobody answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Exchange {
    /// Counts all requests to all devices, from 1.
    pub number: u64,
    /// The time of the poll that it belongs to.
    pub at: SystemTime,
    pub device: String,
    /// Where on this computer it came from. The device knows the BMS by this address.
    /// `None` when there was no connection.
    pub from: Option<SocketAddr>,
    pub request: Asked,
    /// What the device answered with, or why there is nothing.
    pub answer: Result<Answer, String>,
    /// Whether the device answered at all. It also does that to say no.
    pub answered: bool,
}

/// What a device was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Modbus(modbus_client::Asked),
    Bacnet(bacnet_client::Asked),
    OpcUa(opcua_client::Asked),
}

/// What a device answered with.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Over Modbus.
    Registers(Vec<u16>),
    /// Over BACnet and OPC UA, one for each object or node of the request. `None` is for one that
    /// it cannot give, and there are none at all in the answer to a request for something else.
    Values(Vec<Option<Value>>),
}

/// A request with its answer, as in [`Exchange`].
pub(crate) struct Said {
    pub from: Option<SocketAddr>,
    pub request: Asked,
    pub answer: Result<Answer, String>,
    pub answered: bool,
}

/// Speaks with one device.
enum Client {
    Modbus {
        client: modbus_client::Client,
        /// Where its connection is in the list of the poller.
        line: usize,
    },
    Bacnet(bacnet_client::Client),
    OpcUa(opcua_client::Client),
}

impl Poller {
    /// The first poll is due at `now`. It trusts the OPC UA devices that the user has said yes to.
    pub fn new(project: &Project, now: SystemTime) -> Self {
        Self::with_security(project, Arc::new(Security::of_user(Vec::new())), now)
    }

    /// The same, but `security` says which OPC UA devices it trusts.
    pub fn with_security(project: &Project, security: Arc<Security>, now: SystemTime) -> Self {
        let timeout = project.poll.timeout;
        let caller = Arc::new(Caller::new(security, timeout));
        let mut networks = Vec::new();
        let mut lines: Vec<modbus_client::Line> = Vec::new();
        let clients = project.devices.iter().map(|device| match device.protocol {
            Protocol::ModbusTcp => {
                let address = device.address();
                let line = lines.iter().position(|it| it.address() == address);
                let line = line.unwrap_or_else(|| {
                    lines.push(modbus_client::Line::new(address, timeout));
                    lines.len() - 1
                });
                let client = modbus_client::Client::new(device);
                Client::Modbus { client, line }
            }
            Protocol::BacnetIp => {
                let network = behind(device.address(), &mut networks, timeout);
                let priority = project.bacnet.write_priority;
                let client = bacnet_client::Client::new(device, network, priority);
                Client::Bacnet(client)
            }
            Protocol::OpcUa => {
                Client::OpcUa(opcua_client::Client::new(device, Arc::clone(&caller)))
            }
        });
        Self {
            clients: clients.collect(),
            points: Points::new(project),
            lines,
            networks,
            caller,
            timeout,
            interval: project.poll.interval,
            next: now,
            exchanges: VecDeque::new(),
            exchanged: 0,
        }
    }

    /// The last requests, the oldest first. Devices are asked at the same time, so
    /// those of one poll are in the order of the devices.
    pub fn exchanges(&self) -> impl Iterator<Item = &Exchange> {
        self.exchanges.iter()
    }

    pub fn points(&self) -> &Points {
        &self.points
    }

    /// To decide on values. They are written at the next poll.
    pub fn points_mut(&mut self) -> &mut Points {
        &mut self.points
    }

    /// The BACnet network behind this router. A search there and the polls share one connection.
    pub fn network(&mut self, router: SocketAddr) -> Arc<Network> {
        behind(router, &mut self.networks, self.timeout)
    }

    /// The way to the OPC UA servers.
    pub fn caller(&self) -> &Arc<Caller> {
        &self.caller
    }

    /// When the next poll is due. Polls are whole intervals apart, however long
    /// each one takes. Those that are missed are left out. After a poll before it
    /// was due, they count from there, because the clock was then set back.
    pub fn next(&self) -> SystemTime {
        self.next
    }

    /// Asks all devices at the same time, but those behind one gateway in turn, and writes what was decided since the
    /// last poll. It returns when each has answered or run out of time.
    pub async fn poll(&mut self, now: SystemTime) {
        self.next = self.next.min(now);
        let late = now.duration_since(self.next).unwrap_or_default();
        let missed = late.as_nanos() / self.interval.as_nanos();
        let missed = u32::try_from(missed).unwrap_or(u32::MAX);
        self.next += self.interval * missed.saturating_add(1);

        let devices = self.points.devices_mut().iter_mut();
        let mut in_turn: Vec<_> = self.lines.iter_mut().map(|it| (it, Vec::new())).collect();
        let (mut alone, mut in_sessions) = (Vec::new(), Vec::new());
        for (device, client) in devices.zip(&mut self.clients) {
            match client {
                Client::Modbus { client, line } => in_turn[*line].1.push((device, client)),
                Client::Bacnet(client) => alone.push(client.poll(device, now)),
                Client::OpcUa(client) => in_sessions.push(client.poll(device, now)),
            }
        }
        let in_turn = in_turn.into_iter();
        let in_turn = in_turn.map(|(line, all)| modbus_client::poll_in_turn(line, all, now));
        join3(join_all(in_turn), join_all(alone), join_all(in_sessions)).await;

        for (device, client) in self.points.devices().iter().zip(&mut self.clients) {
            for said in client.said() {
                self.exchanged += 1;
                self.exchanges.push_back(Exchange {
                    number: self.exchanged,
                    at: now,
                    device: device.config().id.clone(),
                    from: said.from,
                    request: said.request,
                    answer: said.answer,
                    answered: said.answered,
                });
            }
        }
        let too_many = self.exchanges.len().saturating_sub(KEPT);
        self.exchanges.drain(..too_many);
    }
}

/// The network behind this router, which may be a new one.
fn behind(router: SocketAddr, networks: &mut Vec<Arc<Network>>, timeout: Duration) -> Arc<Network> {
    if let Some(network) = networks.iter().find(|it| it.router() == router) {
        return Arc::clone(network);
    }
    let network = Network::new(router, timeout);
    networks.push(Arc::clone(&network));
    network
}

impl Client {
    fn said(&mut self) -> Vec<Said> {
        match self {
            Self::Modbus { client, .. } => client.said(),
            Self::Bacnet(client) => client.said(),
            Self::OpcUa(client) => client.said(),
        }
    }
}
