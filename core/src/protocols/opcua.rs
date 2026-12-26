//! OPC UA: each device has a server of its own, at a port of its own on 127.0.0.1. When the
//! devices are open to the local network, it has the same port at another address of this
//! computer too.
//!
//! A server has one object, with a variable for each point. Both have the ids that they have in
//! the building as their names. A variable says what its unit and range are, whether it can be
//! written, and how good its value is. All times are simulated ones.
//!
//! What a client gets:
//!
//! | Status | When |
//! |---|---|
//! | `GoodLocalOverride` | An actuator does not follow the network: it is in Hand, or a protection has taken it over |
//! | `BadWaitingForInitialData` | There is no value yet |
//! | `BadOutOfRange` | A write is outside the range |
//! | `BadNotWritable` | The point can only be read |
//! | `BadTypeMismatch` | A write has another type than the variable |
//!
//! The history of a variable is the trend log of its point: one record for each simulated
//! minute of the last day. A log holds what a device can know, so there are no true values here
//! either.
//!
//! A device that is silent, does not speak OPC UA or was removed closes each connection without
//! an answer, as over Modbus.
//!
//! Every server can sign and encrypt, with a certificate that [`Secrets`] keeps. Programs on this
//! computer do not have to, and need no password. Those on the local network need both, and a
//! write of theirs has the name of the user in the activity list.
//!
//! The library knows neither which address a client has nor that a device can be silent. So
//! [`front`] stands before it and passes on the messages.

mod front;
mod history;
mod nodes;
mod secrets;
mod server;
mod units;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener as StdListener};
use std::path::PathBuf;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;

use self::secrets::Secrets;
use self::server::{Reach, Server};
use super::modbus::{close, own_ports};
use super::{
    AddressList, CannotServe, Device, Followed, Network, NotServed, Place, PointAddress, Protocol,
    Serving,
};
use crate::equipment::description::ProtocolName;
use crate::link::user_folder;
use crate::model::Id;

/// The port of the first device, which is the usual one for OPC UA. The others follow.
pub const FIRST_PORT: u16 = 4840;

const PROTOCOL: ProtocolName = ProtocolName::OpcUa;

/// How many ports are tried for a device that is added, before it stays without one.
const TRIES: usize = 1000;

/// Where the servers keep their certificate, and the user who may connect from other computers.
pub fn folder_of_user() -> Option<PathBuf> {
    Some(user_folder()?.join("opcua"))
}

/// Serves devices over OPC UA.
#[derive(Clone, Debug)]
pub struct Opcua {
    first_port: u16,
    secrets: Arc<Secrets>,
}

impl Opcua {
    /// Gives the first device `first_port` and each other device the next one, also those that
    /// do not speak OPC UA. Nobody else's port then changes when one begins to. With 0, every
    /// device gets any port that is free.
    ///
    /// The servers keep their secrets in `folder`. Without one, they have no signed connections.
    pub fn new(first_port: u16, folder: Option<PathBuf>) -> Self {
        Self {
            first_port,
            secrets: Arc::new(Secrets::new(folder)),
        }
    }

    /// The port of each device that the simulator answers for, in the order in which they come.
    fn ports(&self, taken: &BTreeSet<u16>) -> impl Iterator<Item = u16> {
        let (first, step) = (self.first_port, u16::from(self.first_port != 0));
        let ports = (0..=u16::MAX).map(move |i| first.saturating_add(i * step));
        ports.filter(|it| !taken.contains(it))
    }
}

/// Whether a device has a port here, also when that is not open. A Modbus gateway has no points
/// and passes on nothing else, so the devices behind it have ports of their own.
fn has_port(device: &Device) -> bool {
    device.own_server.is_none() && device.gateway.is_none()
}

fn served(devices: &[Device]) -> impl Iterator<Item = &Device> {
    devices.iter().filter(|it| has_port(it))
}

fn address_list(device: &Device, port: u16, network_host: Option<Ipv4Addr>) -> AddressList {
    let points = device.points.iter().map(|it| {
        let place = Place::Node {
            node_id: nodes::node_id(&it.id.point).to_string(),
            data_type: nodes::data_type(&it.kind),
        };
        PointAddress::new(&it.id.point, it.access, &it.kind, place)
    });
    AddressList {
        device: device.id.clone(),
        name: device.name.clone(),
        protocol: PROTOCOL,
        host: Ipv4Addr::LOCALHOST,
        network_host,
        port,
        device_number: None,
        unit_number: None,
        gateway: None,
        own_server: false,
        points: points.collect(),
    }
}

impl Protocol for Opcua {
    fn name(&self) -> ProtocolName {
        PROTOCOL
    }

    fn address_lists(&self, devices: &[Device]) -> Vec<AddressList> {
        let taken = own_ports(devices);
        let lists = served(devices).zip(self.ports(&taken));
        let lists = lists.filter(|(device, _)| device.speaks(PROTOCOL));
        lists
            .map(|(device, port)| address_list(device, port, None))
            .collect()
    }

    fn serve(
        &self,
        devices: &[Device],
        network: &Network,
        runtime: &Handle,
    ) -> Result<Box<dyn Serving>, CannotServe> {
        let mut serving = Ports {
            opcua: self.clone(),
            network: network.clone(),
            runtime: runtime.clone(),
            served: BTreeMap::new(),
        };
        let taken = own_ports(devices);
        for (device, port) in served(devices).zip(self.ports(&taken)) {
            let mut served = Served::at(port);
            if device.speaks(PROTOCOL) {
                let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
                let cannot_listen = |error| CannotServe::CannotListen {
                    device: device.id.clone(),
                    protocol: PROTOCOL,
                    address: address.into(),
                    error,
                };
                served.open_here(runtime).map_err(cannot_listen)?;
            }
            serving.served.insert(device.id.clone(), served);
        }
        if devices.iter().any(|it| it.speaks(PROTOCOL)) {
            // It takes a while the first time, and nobody has to wait for it. Whoever connects
            // first hears why it did not work.
            let secrets = Arc::clone(&self.secrets);
            runtime.spawn_blocking(move || drop(secrets.certificate(Ipv4Addr::LOCALHOST)));
        }
        Ok(Box::new(serving))
    }
}

/// Every device that has had a port in this run. It keeps the number when it is removed, because
/// that can be undone.
struct Ports {
    opcua: Opcua,
    network: Network,
    runtime: Handle,
    served: BTreeMap<Id, Served>,
}

struct Served {
    /// 0 until any free one is found.
    port: u16,
    /// On this computer. It is open from the first time that the device speaks OPC UA.
    here: Option<Listening>,
    network: Option<Listening>,
}

/// An open port. Its connections end when the task does.
struct Listening {
    address: SocketAddrV4,
    task: JoinHandle<()>,
    offer: watch::Sender<Option<Arc<Server>>>,
}

impl Listening {
    fn at(address: SocketAddrV4, runtime: &Handle) -> io::Result<Self> {
        let listener = StdListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let _in_runtime = runtime.enter();
        let listener = TcpListener::from_std(listener)?;
        let (offer, offered) = watch::channel(None);
        Ok(Self {
            address: SocketAddrV4::new(*address.ip(), port),
            task: runtime.spawn(front::listen(listener, offered)),
            offer,
        })
    }

    /// Serves this device here. Those who are connected stay when it is still the same one.
    fn serve(&self, device: &Device, reach: Reach, ports: &(Network, Arc<Secrets>)) {
        let is_same = |it: &Arc<Server>| {
            // Its name is only text, and a client keeps the one that it has read.
            let ours = &it.device;
            (&ours.id, &ours.points) == (&device.id, &device.points)
        };
        self.offer.send_if_modified(|offer| {
            if offer.as_ref().is_some_and(is_same) {
                return false;
            }
            let (network, secrets) = ports;
            *offer = Some(Arc::new(Server {
                device: Arc::new(device.clone()),
                network: network.clone(),
                secrets: Arc::clone(secrets),
                address: self.address,
                reach,
                running: Mutex::new(None),
            }));
            true
        });
    }

    /// Answers nobody any more.
    fn silence(&self) {
        self.offer.send_if_modified(|it| it.take().is_some());
    }
}

impl Served {
    fn at(port: u16) -> Self {
        Self {
            port,
            here: None,
            network: None,
        }
    }

    fn open_here(&mut self, runtime: &Handle) -> io::Result<()> {
        if self.here.is_none() {
            let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port);
            let here = Listening::at(address, runtime)?;
            self.port = here.address.port();
            self.here = Some(here);
        }
        Ok(())
    }

    /// Lets others reach the device at this address, or nobody without one.
    fn open(
        &mut self,
        open_on: Option<Ipv4Addr>,
        secrets: &Secrets,
        runtime: &Handle,
    ) -> Result<(), String> {
        let there = open_on.map(|it| SocketAddrV4::new(it, self.port));
        if self.network.as_ref().map(|it| it.address) == there {
            return Ok(());
        }
        if let Some(it) = self.network.take() {
            close(runtime, it.task);
        }
        let Some(there) = there else {
            return Ok(());
        };
        // Nobody could connect without them, and a person looks up the password now.
        secrets.certificate(*there.ip())?;
        secrets.user()?;
        let listening = Listening::at(there, runtime).map_err(|error| reason(there, &error))?;
        self.network = Some(listening);
        Ok(())
    }

    fn close_all(self, runtime: &Handle) {
        for it in [self.here, self.network].into_iter().flatten() {
            close(runtime, it.task);
        }
    }
}

/// Why a device cannot listen at `address`.
fn reason(address: SocketAddrV4, error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::AddrInUse {
        format!("another program already uses {address}")
    } else {
        format!("cannot listen on {address}: {error}")
    }
}

impl Ports {
    /// A place for a device that was added: at the next port that no device has. When the
    /// device speaks OPC UA, no other program has it either.
    fn place(&self, speaks: bool, taken: &BTreeSet<u16>) -> Option<Served> {
        let is_taken = |port| port != 0 && self.served.values().any(|it| it.port == port);
        let mut ports = self.opcua.ports(taken).filter(|&it| !is_taken(it));
        if !speaks {
            return ports.next().map(Served::at);
        }
        ports.take(TRIES).find_map(|port| {
            let mut served = Served::at(port);
            served.open_here(&self.runtime).ok()?;
            Some(served)
        })
    }
}

impl Serving for Ports {
    fn follow(&mut self, devices: &[Device], open_on: Option<Ipv4Addr>) -> Followed {
        let taken = own_ports(devices);
        let common = (self.network.clone(), Arc::clone(&self.opcua.secrets));
        let mut followed = Followed::default();
        for device in devices {
            if !has_port(device) {
                // The type of the device may have been another one until now.
                if let Some(served) = self.served.remove(&device.id) {
                    served.close_all(&self.runtime);
                }
                continue;
            }
            let speaks = device.speaks(PROTOCOL);
            let not_served = |only_from_network, reason| NotServed {
                device: device.id.clone(),
                protocol: PROTOCOL,
                only_from_network,
                reason,
            };
            if !self.served.contains_key(&device.id) {
                let Some(served) = self.place(speaks, &taken) else {
                    if speaks {
                        let reason = "this computer has no free port for it".to_owned();
                        followed.not_served.push(not_served(false, reason));
                    }
                    continue;
                };
                self.served.insert(device.id.clone(), served);
            }
            let Some(served) = self.served.get_mut(&device.id) else {
                continue;
            };
            if !speaks {
                if let Some(here) = &served.here {
                    here.silence();
                }
                // Closing cannot fail.
                let _ = served.open(None, &self.opcua.secrets, &self.runtime);
                continue;
            }
            if let Err(error) = served.open_here(&self.runtime) {
                let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, served.port);
                let reason = reason(address, &error);
                followed.not_served.push(not_served(false, reason));
                continue;
            }
            let opened = served.open(open_on, &self.opcua.secrets, &self.runtime);
            let network_host = open_on.filter(|_| opened.is_ok());
            if let Err(reason) = opened {
                followed.not_served.push(not_served(true, reason));
            }
            let places = [
                (&served.here, Reach::Here),
                (&served.network, Reach::Network),
            ];
            for (listening, reach) in places {
                if let Some(it) = listening {
                    it.serve(device, reach, &common);
                }
            }
            let list = address_list(device, served.port, network_host);
            followed.lists.push(list);
        }
        // Nobody finds those that were removed.
        for (id, served) in &mut self.served {
            if devices.iter().any(|it| it.id == *id) {
                continue;
            }
            if let Some(here) = &served.here {
                here.silence();
            }
            let _ = served.open(None, &self.opcua.secrets, &self.runtime);
        }
        followed
    }
}
