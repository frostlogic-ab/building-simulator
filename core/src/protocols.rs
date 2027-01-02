//! One interface to the network protocols, with one implementation per protocol.
//!
//! [`Servers`] serves every device that has points on the network. A [`Protocol`]
//! gets the [`Device`]s and a [`Network`], and nothing else of the simulation: it
//! can read what is commanded and measured, and write as anyone on the network
//! can. Neither can tell a true value. No other file knows which library speaks a
//! protocol.
//!
//! A device without power is silent, and so is one whose controller is a program of your
//! own while that does not work. [`Network`] then gives [`NoAnswer::Silent`], and the
//! server ends the connection without an answer. A program that is a server itself has a
//! computer of its own, so the simulator cannot silence it.
//!
//! Many small devices can be behind a Modbus gateway, which has one address for all of them. A
//! device there that is silent is one that the gateway gets no answer from, and it says so. When
//! the gateway is silent, so are they all.
//!
//! The servers follow the building. A device that is added gets an address of its own,
//! which it keeps for the rest of the run. One that is removed is silent, and has the
//! same address again when that is undone. [`AddressBook`] says where each device is now.
//!
//! A device can also have a program that is a server itself, as the real product will be.
//! Nothing here listens for it. It is in the address lists as the others are, and
//! [`AddressBook::answers`] says whether its program is there.
//!
//! A person chooses which protocols each device speaks, also while the building runs. That
//! never disturbs the connections to other devices, or those to the same one over another
//! protocol.
//!
//! The servers listen on 127.0.0.1 only, because these protocols take commands
//! from anyone who reaches them. A [`Gate`] lets others on the local network in, over one
//! network card, for as long as a person wants that. Only OPC UA then asks who they are.

mod access;
mod address_list;
pub mod bacnet;
pub mod modbus;
pub mod opcua;
mod own;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::panic;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use tokio::runtime::{self, Handle, Runtime};
use tokio::sync::{oneshot, watch};
use tokio::{select, task};

pub use access::{Access, Gate, NetworkInterface, NotServed, interfaces};
pub use address_list::{AddressList, Place, PointAddress, Table, write_csv, write_json};

use access::GateKeeper;

use crate::clock::{Control, Mode, Moment};
use crate::equipment::description::{OwnServer, ProtocolName};
use crate::model::Id;
use crate::model::values::{Value, ValueKind};
use crate::points::{self, PointId, Priority, Readings, Refused, Sender, TrendLogs};
use crate::simulation::{Command, Request, Simulation};

/// A way to offer devices on the network.
pub trait Protocol {
    fn name(&self) -> ProtocolName;

    /// How clients find each device and its points. A device that does not use
    /// this protocol is left out. One with a server of its own is where that says.
    fn address_lists(&self, devices: &[Device]) -> Vec<AddressList>;

    /// Listens for clients of these devices on `runtime`, until that is dropped. It opens
    /// no port for a device with a server of its own.
    ///
    /// # Errors
    /// If one device cannot be served. Then none is.
    fn serve(
        &self,
        devices: &[Device],
        network: &Network,
        runtime: &Handle,
    ) -> Result<Box<dyn Serving>, CannotServe>;
}

/// One list for each device, over its usual protocol, as the setup of a BMS has them. A device
/// that does not speak that has the first of its others.
pub fn lists_for_bms(
    simulation: &Simulation,
    protocols: &[&dyn Protocol],
) -> BTreeMap<Id, AddressList> {
    let building = simulation.building();
    let equipment = building.equipment().iter();
    let usual = equipment.map(|it| (&it.id, building.type_of(it).protocol));
    let usual: BTreeMap<_, _> = usual.collect();
    let devices = Device::all(simulation);
    let mut lists: BTreeMap<Id, AddressList> = BTreeMap::new();
    for list in protocols.iter().flat_map(|it| it.address_lists(&devices)) {
        let is_usual = usual.get(&list.device) == Some(&list.protocol);
        if is_usual || !lists.contains_key(&list.device) {
            lists.insert(list.device.clone(), list);
        }
    }
    lists
}

/// The devices that are served over one protocol.
pub trait Serving: Send {
    /// Serves these devices, those that speak this protocol, and no others. One that cannot be
    /// served is tried again the next time.
    ///
    /// With `open_on`, others on the local network reach them at that address of this computer
    /// too, and without it none does. Neither disturbs the connections from this computer.
    fn follow(&mut self, devices: &[Device], open_on: Option<Ipv4Addr>) -> Followed;
}

/// What came of [`Serving::follow`].
#[derive(Default)]
pub struct Followed {
    /// How clients find each device, with the ports that are really used.
    pub lists: Vec<AddressList>,
    pub not_served: Vec<NotServed>,
}

/// A piece of equipment as the network knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: Id,
    pub name: String,
    /// What it speaks. It counts for nothing with a server of its own.
    pub protocols: BTreeSet<ProtocolName>,
    /// In the order of the point list of its type.
    pub points: Vec<DevicePoint>,
    /// The server in its own program, which answers in the place of the simulator. It then
    /// has no `points` here.
    pub own_server: Option<OwnServer>,
    /// What it passes on, when it is a Modbus gateway. It then has no `points` here.
    pub gateway: Option<Gateway>,
}

/// What is behind a Modbus gateway.
#[derive(Clone, Debug, PartialEq)]
pub struct Gateway {
    /// How long its serial line is busy with one request, in the time of the building.
    pub request_time: Duration,
    /// The devices by their unit numbers.
    pub devices: BTreeMap<u8, Id>,
}

/// One point that a device offers.
#[derive(Clone, Debug, PartialEq)]
pub struct DevicePoint {
    pub id: PointId,
    pub kind: ValueKind,
    pub access: points::Access,
}

impl Device {
    /// Every device with points on the network, in the order of the building. Those with a
    /// server of their own are here too, and so are gateways and those that speak no protocol
    /// now.
    pub fn all(simulation: &Simulation) -> Vec<Self> {
        let building = simulation.building();
        let readings = simulation.points().readings();
        let devices = building.equipment().iter().map(|equipment| {
            let equipment_type = building.type_of(equipment);
            let points = equipment_type.points.iter();
            let points = points.filter_map(|point| {
                let id = PointId::new(equipment.id.clone(), point.id().clone());
                let reading = readings.get(&id)?;
                Some(DevicePoint {
                    kind: reading.spec.kind.clone(),
                    access: reading.access,
                    id,
                })
            });
            let gateway = equipment_type.network.gateway().map(|it| {
                let request_time = match it.request_time.value(equipment) {
                    Value::Number(ms) => Duration::from_secs_f64(ms / 1000.0),
                    Value::Switch(_) => unreachable!("the type is checked"),
                };
                let devices = equipment.devices.iter();
                let devices = devices.map(|it| (it.unit_number, it.device.clone()));
                Gateway {
                    request_time,
                    devices: devices.collect(),
                }
            });
            Self {
                id: equipment.id.clone(),
                name: equipment.name.clone(),
                protocols: building.protocols_of(equipment),
                points: points.collect(),
                own_server: equipment_type.network.own().cloned(),
                gateway,
            }
        });
        let is_there =
            |it: &Self| !it.points.is_empty() || it.own_server.is_some() || it.gateway.is_some();
        devices.filter(is_there).collect()
    }

    /// Whether the simulator answers for it over this protocol.
    fn speaks(&self, protocol: ProtocolName) -> bool {
        self.own_server.is_none() && self.protocols.contains(&protocol)
    }
}

/// What a device can know between two steps.
struct Known<'a> {
    at: Moment,
    /// How far its clock is ahead of UTC.
    utc_offset_h: f64,
    readings: Readings<'a>,
    logs: &'a TrendLogs,
}

/// All that a protocol server can reach of the simulation.
#[derive(Clone)]
pub struct Network {
    control: Control<Request>,
    /// What passes on the requests, for devices that are behind a gateway.
    gateway: Option<Id>,
}

/// Why nothing could be read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoAnswer {
    /// The device must not answer at all.
    Silent,
    /// The gateway in front of the device works, but the device does not answer it.
    NotBehindGateway,
    /// The clock ended before it could be done.
    Ended,
}

/// Why a write was not done.
#[derive(Clone, Debug, PartialEq)]
pub enum NotWritten {
    /// With [`Refused::Silent`], the device must not answer at all.
    Refused(Refused),
    /// The clock ended before it could be done.
    Ended,
}

impl Network {
    pub fn new(control: Control<Request>) -> Self {
        Self {
            control,
            gateway: None,
        }
    }

    /// The same for the devices behind this gateway.
    fn behind(&self, gateway: Id) -> Self {
        Self {
            control: self.control.clone(),
            gateway: Some(gateway),
        }
    }

    /// How long something that takes `time` in the building takes in the real world. A building
    /// that runs as fast as it can does not wait, and one that stands still is as in real time.
    fn in_real_time(&self, time: Duration) -> Duration {
        match self.control.status().mode {
            Mode::Paused | Mode::Step | Mode::Live => time,
            Mode::Fast(speed) => time.div_f64(speed.get()),
            Mode::Batch => Duration::ZERO,
        }
    }

    /// Reads points of `device` between two steps, so that everything in one call
    /// belongs together.
    ///
    /// `read` runs on the thread of the clock, so it must be quick.
    ///
    /// # Errors
    /// Why there is nothing to answer with.
    pub async fn read<T: Send + 'static>(
        &self,
        device: Id,
        read: impl FnOnce(Readings<'_>) -> T + Send + 'static,
    ) -> Result<T, NoAnswer> {
        self.look(device, |now| read(now.readings)).await
    }

    /// The same for all that a device can know.
    async fn look<T: Send + 'static>(
        &self,
        device: Id,
        read: impl FnOnce(Known<'_>) -> T + Send + 'static,
    ) -> Result<T, NoAnswer> {
        let (show, shown) = oneshot::channel();
        let gateway = self.gateway.clone();
        let look = move |now, simulation: &Simulation| {
            // One that was removed has nobody left to answer. For one with a server of its
            // own, nobody here may.
            let building = simulation.building();
            let is_silent = |device: &Id| {
                let mut equipment = building.equipment().iter();
                let is_there = equipment
                    .any(|it| it.id == *device && building.type_of(it).network.own().is_none());
                !is_there || simulation.is_silent(device)
            };
            let problem = if gateway.as_ref().is_some_and(is_silent) {
                Some(NoAnswer::Silent)
            } else if !is_silent(&device) {
                None
            } else if gateway.is_some() {
                Some(NoAnswer::NotBehindGateway)
            } else {
                Some(NoAnswer::Silent)
            };
            let known = || Known {
                at: now,
                utc_offset_h: building.location().map_or(0.0, |it| it.utc_offset_h),
                readings: simulation.points().readings(),
                logs: simulation.trend_logs(),
            };
            let read = problem.map_or_else(|| Ok(read(known())), Err);
            // The client may have left in the meantime.
            drop(show.send(read));
        };
        self.control.send(Request::Look(Box::new(look)));
        shown.await.unwrap_or(Err(NoAnswer::Ended))
    }

    /// Writes all of `values` between the same two steps, or none of them when
    /// one is refused. It returns when that is done.
    ///
    /// # Errors
    /// Why nothing was written.
    pub async fn write(
        &self,
        client: impl Into<Sender>,
        values: Vec<(PointId, Value)>,
    ) -> Result<(), NotWritten> {
        let (answer, answered) = oneshot::channel();
        let who = client.into();
        let command = Command::WriteAll { who, values };
        self.send_write(command, |outcome| drop(answer.send(outcome)));
        let outcome = answered.await.map_err(|_| NotWritten::Ended)?;
        outcome.map_err(NotWritten::Refused)
    }

    /// Writes a value with a priority, or releases that priority without one.
    ///
    /// This is for a library that must have the answer before it goes on. It blocks the
    /// thread, so that must be one that nobody else needs.
    ///
    /// # Errors
    /// Why nothing was written.
    fn write_blocking(
        &self,
        client: SocketAddr,
        point: PointId,
        priority: Priority,
        value: Option<Value>,
    ) -> Result<(), NotWritten> {
        /// How often it looks whether the clock has ended, which leaves requests unanswered.
        const LOOK: Duration = Duration::from_millis(50);

        let (answer, answered) = mpsc::channel();
        let who = Sender::Address(client);
        let command = match value {
            Some(value) => Command::WriteAt {
                who,
                point,
                priority,
                value,
            },
            None => Command::Release {
                who,
                point,
                priority,
            },
        };
        self.send_write(command, move |outcome| drop(answer.send(outcome)));
        loop {
            match answered.recv_timeout(LOOK) {
                Ok(outcome) => return outcome.map_err(NotWritten::Refused),
                Err(RecvTimeoutError::Timeout) if !self.control.has_ended() => {}
                Err(_) => return Err(NotWritten::Ended),
            }
        }
    }

    fn send_write(
        &self,
        command: Command,
        answer: impl FnOnce(Result<(), Refused>) + Send + 'static,
    ) {
        self.control
            .send(Request::Change(command, Box::new(answer)));
    }

    /// The devices that are in the building now. `None` when the clock has ended.
    async fn devices(&self) -> Option<Vec<Device>> {
        let (show, shown) = oneshot::channel();
        let look = move |_, simulation: &Simulation| drop(show.send(Device::all(simulation)));
        self.control.send(Request::Look(Box::new(look)));
        shown.await.ok()
    }
}

/// Where each device is on the network now, in the order of the building.
#[derive(Clone, Debug)]
pub struct AddressBook {
    lists: watch::Receiver<Arc<[AddressList]>>,
    answering: watch::Receiver<Answering>,
    gate: Gate,
}

/// Whether the program of each device with a server of its own answers.
type Answering = BTreeMap<Id, bool>;

impl AddressBook {
    pub fn now(&self) -> Arc<[AddressList]> {
        Arc::clone(&self.lists.borrow())
    }

    /// Whether the program of a device with a server of its own answered when it was last
    /// asked. That is once a second. Nobody asks the other devices.
    pub fn answers(&self, device: &Id) -> bool {
        let answering = self.answering.borrow();
        answering.get(device).copied().unwrap_or(false)
    }

    /// Who can reach the devices, and how to change that.
    pub fn gate(&self) -> &Gate {
        &self.gate
    }

    /// Waits until a device has come or gone since the last time, or since this was
    /// made. `None` when the devices are not served any more.
    pub async fn changed(&mut self) -> Option<Arc<[AddressList]>> {
        self.lists.changed().await.ok()?;
        Some(Arc::clone(&self.lists.borrow_and_update()))
    }
}

/// A book that never changes.
impl From<Vec<AddressList>> for AddressBook {
    fn from(lists: Vec<AddressList>) -> Self {
        Self {
            lists: watch::channel(lists.into()).1,
            answering: watch::channel(Answering::new()).1,
            gate: Gate::new(Vec::new()).0,
        }
    }
}

/// The servers of all devices. They stop when this is dropped.
pub struct Servers {
    address_lists: Arc<[AddressList]>,
    book: AddressBook,
    _runtime: Runtime,
}

impl Servers {
    /// Serves the devices of `simulation` over each of `protocols`. `control` is
    /// that of its clock.
    ///
    /// # Errors
    /// If one device cannot be served. Then none is.
    pub fn start(
        protocols: &[&dyn Protocol],
        simulation: &Simulation,
        control: Control<Request>,
    ) -> Result<Self, CannotServe> {
        // One thread is plenty: it only passes on messages, and is not the one
        // that simulates.
        let runtime = runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("protocols")
            .enable_all()
            .build()
            .map_err(CannotServe::NoThread)?;
        let replaced = simulation.when_replaced();
        let devices = Device::all(simulation);
        let network = Network::new(control);
        let mut serving = Vec::new();
        for protocol in protocols {
            serving.push(protocol.serve(&devices, &network, runtime.handle())?);
        }
        // Always closed to the local network at first.
        let Followed { lists, not_served } = follow_all(&mut serving, &devices, None);
        let address_lists: Arc<[AddressList]> = lists.into();
        let (write, lists) = watch::channel(Arc::clone(&address_lists));
        let (own, own_now) = watch::channel(own::servers(&devices, &address_lists));
        let (answer, answering) = watch::channel(Answering::new());
        let (gate, keeper) = Gate::new(not_served);
        runtime.spawn(own::ask(own_now, answer));
        let told = Told { book: write, own };
        runtime.spawn(follow_building(replaced, network, serving, told, keeper));
        Ok(Self {
            address_lists,
            book: AddressBook {
                lists,
                answering,
                gate,
            },
            _runtime: runtime,
        })
    }

    /// Where each device was served at the start, and how to find its points there.
    pub fn address_lists(&self) -> &[AddressList] {
        &self.address_lists
    }

    /// The same, for those who need to know it when devices come and go.
    pub fn address_book(&self) -> AddressBook {
        self.book.clone()
    }
}

fn follow_all(
    serving: &mut [Box<dyn Serving>],
    devices: &[Device],
    open_on: Option<Ipv4Addr>,
) -> Followed {
    let mut all = Followed::default();
    for it in serving {
        let Followed { lists, not_served } = it.follow(devices, open_on);
        all.lists.extend(lists);
        all.not_served.extend(not_served);
    }
    all
}

/// Those who are told where the devices are.
struct Told {
    book: watch::Sender<Arc<[AddressList]>>,
    own: watch::Sender<Vec<own::Server>>,
}

/// Serves the devices that come, over the protocols that they speak, to those whom the gate
/// lets in. It does so for as long as the clock runs.
async fn follow_building(
    mut replaced: watch::Receiver<()>,
    network: Network,
    mut serving: Vec<Box<dyn Serving>>,
    told: Told,
    mut keeper: GateKeeper,
) {
    let mut open_on = None;
    loop {
        let done = select! {
            changed = replaced.changed() => {
                if changed.is_err() {
                    return;
                }
                None
            }
            Some(asked) = keeper.asked.recv() => {
                open_on = asked.open_on;
                Some(asked.done)
            }
        };
        let Some(devices) = network.devices().await else {
            return;
        };
        // A protocol may have to wait until a new device is ready.
        let followed = task::block_in_place(|| follow_all(&mut serving, &devices, open_on));
        let lists: Arc<[AddressList]> = followed.lists.into();
        // Most changes of the building, such as another size, move no device.
        replace(&told.own, own::servers(&devices, &lists));
        replace(&told.book, lists);
        let access = Access {
            open_on,
            not_served: followed.not_served,
        };
        replace(&keeper.now, access);
        if let Some(done) = done {
            // Whoever asked may be gone.
            let _ = done.send(());
        }
    }
}

/// Wakes those who listen only when something is new.
fn replace<T: PartialEq>(there: &watch::Sender<T>, new: T) {
    there.send_if_modified(|old| {
        let is_new = *old != new;
        if is_new {
            *old = new;
        }
        is_new
    });
}

/// Does `work` on `runtime` and waits for it. This thread may belong to a runtime itself, where
/// waiting like this is not allowed, so another one does it.
fn wait_for<T: Send>(runtime: &Handle, work: impl Future<Output = T> + Send) -> T {
    thread::scope(|scope| {
        let waiting = scope.spawn(|| runtime.block_on(work));
        waiting
            .join()
            .unwrap_or_else(|panic| panic::resume_unwind(panic))
    })
}

/// Why the devices are not served.
#[derive(Debug)]
pub enum CannotServe {
    /// The computer has no thread to give.
    NoThread(io::Error),
    /// The router that the devices of a protocol share cannot start.
    NoRouter {
        address: SocketAddr,
        error: io::Error,
    },
    /// A device cannot listen on its address.
    CannotListen {
        device: Id,
        protocol: ProtocolName,
        address: SocketAddr,
        error: io::Error,
    },
}

impl fmt::Display for CannotServe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoThread(error) => write!(f, "cannot start the protocol servers: {error}"),
            Self::NoRouter { address, error } if error.kind() == io::ErrorKind::AddrInUse => {
                write!(
                    f,
                    "cannot serve the BACnet devices: another program already uses {address}. \
                     It may be another building that is running, or a BACnet tool"
                )
            }
            Self::NoRouter { address, error } => {
                write!(f, "cannot serve the BACnet devices on {address}: {error}")
            }
            Self::CannotListen {
                device,
                protocol: _,
                address,
                error,
            } if error.kind() == io::ErrorKind::AddrInUse => write!(
                f,
                "cannot serve {device}: another program already uses {address}. \
                 It may be another building that is running"
            ),
            Self::CannotListen {
                device,
                protocol: _,
                address,
                error,
            } => write!(f, "cannot serve {device} on {address}: {error}"),
        }
    }
}

impl std::error::Error for CannotServe {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoThread(error)
            | Self::NoRouter { error, .. }
            | Self::CannotListen { error, .. } => Some(error),
        }
    }
}
