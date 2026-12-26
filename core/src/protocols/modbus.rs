//! Modbus TCP: each device has a port of its own, on 127.0.0.1, or shares that of a gateway. When the devices are open to the
//! local network, it has the same one at another address of this computer too.
//!
//! Every point is one register of 16 bits with a sign. Points that can only be
//! read are input registers and the others are holding registers, both in the
//! order of the point list. A holding register reads back what is asked for,
//! which differs from the last write when Hand or a protection is in force.
//!
//! A number is multiplied by a power of ten, so that it keeps its decimals. The
//! address list says by how much. A switch is 0 or 1.
//!
//! What a client gets when it asks for something impossible:
//!
//! | Exception | When |
//! |---|---|
//! | 1, illegal function | Something else than reading and writing registers |
//! | 2, illegal data address | There is no such register, or, for a write, the point can only be read |
//! | 3, illegal data value | The value is out of range, or the number of registers is |
//! | 4, device failure | The simulation has ended |
//! | 11, gateway target device failed to respond | Only from a gateway: the device with this unit number has no power, or there is none |
//!
//! A device that is silent, does not speak Modbus or was removed answers nothing at all, not even with an
//! exception. The connection is closed instead. A device without power would keep its clients waiting,
//! but a BMS that the building waits for would then slow down the time of all the rest.
//!
//! The unit number in a request is not looked at when there is one device behind the port.
//!
//! A gateway has one port for many devices, and the unit number says which of them is meant.
//! Behind it is a serial line, which carries one request at a time: whoever asks waits until
//! those before are done, whichever device they are for. The line is part of the building, so it
//! is as much faster as the building runs. A gateway without power is silent like any device,
//! and so is everything behind it.
//!
//! A device whose own program is a Modbus server gets no port here, and nobody else gets
//! the one of that program. Its address list is what its type says.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener as StdListener};
use std::ops::{Range, RangeInclusive};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;
use tokio::time::{self, Instant};
use tokio_modbus::client::{Client as _, tcp};
use tokio_modbus::server::Service;
use tokio_modbus::server::tcp::Server;
use tokio_modbus::{ExceptionCode, Request, Response, SlaveRequest};

use super::{
    AddressList, CannotServe, Device, DevicePoint, Followed, Network, NoAnswer, NotServed,
    NotWritten, Place, PointAddress, Protocol, Serving, Table, wait_for,
};
use crate::equipment::description::{ModbusPoint, ModbusServer, OwnServer, ProtocolName};
use crate::model::Id;
use crate::model::values::{Value, ValueKind};
use crate::points::{Access, Readings, Refused};

/// The port of the first device. The others follow.
pub const FIRST_PORT: u16 = 5021;

const PROTOCOL: ProtocolName = ProtocolName::ModbusTcp;
/// What address lists call the way that a register is read.
const DATA_TYPE: &str = "int16";

/// How many registers one request can read, and how many it can write. The
/// protocol sets these.
const READABLE: RangeInclusive<usize> = 1..=125;
const WRITABLE: RangeInclusive<usize> = 1..=123;

/// Serves devices over Modbus TCP.
#[derive(Clone, Copy, Debug)]
pub struct Modbus {
    first_port: u16,
}

impl Modbus {
    /// Gives the first device `first_port` and each other device the next one.
    /// With 0, every device gets any port that is free.
    pub fn new(first_port: u16) -> Self {
        Self { first_port }
    }

    /// The port of each device that the simulator answers for, in the order in which they
    /// come. Those in `taken` are left out.
    fn ports(self, taken: &BTreeSet<u16>) -> impl Iterator<Item = u16> {
        let step = u16::from(self.first_port != 0);
        let ports = (0..=u16::MAX).map(move |i| self.first_port.saturating_add(i * step));
        ports.filter(|it| !taken.contains(it))
    }
}

/// Where the program of this device listens, if it is a Modbus server.
fn own_server(device: &Device) -> Option<&ModbusServer> {
    let OwnServer::ModbusTcp(server) = device.own_server.as_ref()?;
    Some(server)
}

/// The ports of all programs that are Modbus servers.
pub(super) fn own_ports(devices: &[Device]) -> BTreeSet<u16> {
    let servers = devices.iter().filter_map(own_server);
    servers.map(|it| it.address.port()).collect()
}

/// Those that have a port here. One that does not speak Modbus has one too. Nobody else's port
/// then changes when it begins to, and a program that looks for it there does not have to wait.
fn served(devices: &[Device]) -> impl Iterator<Item = &Device> {
    let behind = behind_gateways(devices);
    let has_port = move |it: &&Device| it.own_server.is_none() && !behind.contains_key(&it.id);
    devices.iter().filter(has_port)
}

/// The gateway in front of each device that is behind one, and its unit number there.
fn behind_gateways(devices: &[Device]) -> BTreeMap<&Id, (&Device, u8)> {
    let all = devices.iter().flat_map(|gateway| {
        let behind = gateway.gateway.iter().flat_map(|it| &it.devices);
        behind.map(move |(&number, device)| (device, (gateway, number)))
    });
    all.collect()
}

/// Where a port is: here, and on the local network if it is open to that.
#[derive(Clone, Copy)]
struct At {
    port: u16,
    network_host: Option<Ipv4Addr>,
}

/// The address list of every device that a client can find, when those with a port have it
/// where `at` says.
fn all_address_lists(devices: &[Device], at: &BTreeMap<&Id, At>) -> Vec<AddressList> {
    let behind = behind_gateways(devices);
    let lists = devices.iter().filter_map(|device| {
        if let Some(server) = own_server(device) {
            return Some(own_address_list(device, server));
        }
        // A gateway has no points to list.
        if !device.speaks(PROTOCOL) || device.gateway.is_some() {
            return None;
        }
        let registers = Registers::of(device);
        let Some(&(gateway, number)) = behind.get(&device.id) else {
            return Some(registers.address_list(device, *at.get(&device.id)?));
        };
        if !gateway.speaks(PROTOCOL) {
            return None;
        }
        Some(AddressList {
            unit_number: Some(number),
            gateway: Some(gateway.id.clone()),
            ..registers.address_list(device, *at.get(&gateway.id)?)
        })
    });
    lists.collect()
}

/// Whether a Modbus server answers at this address. A refusal is an answer too. It is
/// asked for one of its `points`, so a program that only holds the port does not count.
pub(super) async fn answers(ModbusServer { address, points }: &ModbusServer) -> bool {
    let Some(ModbusPoint {
        table,
        address: register,
        ..
    }) = points.first()
    else {
        return false;
    };
    let request = match table {
        Table::Input => Request::ReadInputRegisters(*register, 1),
        Table::Holding => Request::ReadHoldingRegisters(*register, 1),
    };
    match TcpStream::connect(address).await {
        Ok(stream) => tcp::attach(stream).call(request).await.is_ok(),
        Err(_) => false,
    }
}

impl Default for Modbus {
    fn default() -> Self {
        Self::new(FIRST_PORT)
    }
}

impl Protocol for Modbus {
    fn name(&self) -> ProtocolName {
        PROTOCOL
    }

    fn address_lists(&self, devices: &[Device]) -> Vec<AddressList> {
        let taken = own_ports(devices);
        let at = |port| At {
            port,
            network_host: None,
        };
        let ports = served(devices).zip(self.ports(&taken));
        let ports = ports.map(|(device, port)| (&device.id, at(port)));
        all_address_lists(devices, &ports.collect())
    }

    fn serve(
        &self,
        devices: &[Device],
        network: &Network,
        runtime: &Handle,
    ) -> Result<Box<dyn Serving>, CannotServe> {
        let mut serving = Ports {
            modbus: *self,
            network: network.clone(),
            runtime: runtime.clone(),
            served: BTreeMap::new(),
            taken: own_ports(devices),
        };
        // All ports first, so that no device is served when one cannot be.
        let mut listeners = Vec::new();
        for (device, port) in served(devices).zip(self.ports(&serving.taken)) {
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            let cannot_listen = |error| CannotServe::CannotListen {
                device: device.id.clone(),
                protocol: PROTOCOL,
                address,
                error,
            };
            let listener = Listener::at(address, runtime).map_err(cannot_listen)?;
            listeners.push((device, listener));
        }
        for (device, listener) in listeners {
            serving.listen(device, listener);
        }
        Ok(Box::new(serving))
    }
}

/// How many ports are tried for a device that is added, before it stays without one.
const TRIES: usize = 1000;

/// Every device that has had a port in this run. It keeps the port when it is removed,
/// because nobody else may answer there, and the removal can be undone.
struct Ports {
    modbus: Modbus,
    network: Network,
    runtime: Handle,
    served: BTreeMap<Id, Served>,
    /// Where programs listen themselves.
    taken: BTreeSet<u16>,
}

struct Served {
    port: u16,
    listening: JoinHandle<()>,
    /// Shared with the connections to it.
    answers: SharedAnswers,
    /// The one behind it, if it is a gateway.
    line: Arc<SerialLine>,
    /// The same port for others on the local network.
    outside: Option<Outside>,
}

/// Another device can come under the same id, with other points.
type SharedAnswers = Arc<RwLock<Answers>>;

/// Who answers at a port.
#[derive(Clone, Default)]
enum Answers {
    /// The device does not speak Modbus.
    #[default]
    Nobody,
    Device(Arc<Registers>),
    Gateway(Arc<Units>),
}

/// The devices behind a gateway.
struct Units {
    gateway: Id,
    /// By unit number. One that does not speak Modbus is left out.
    devices: BTreeMap<u8, Arc<Registers>>,
    request_time: Duration,
    line: Arc<SerialLine>,
}

/// The wire behind a gateway. Whoever holds the lock has it, and the others get it in the order
/// in which they came.
///
/// It keeps how much longer than it had to the last request took, because the timer of a
/// computer can be many milliseconds late. The next ones are so much shorter.
type SerialLine = Mutex<Duration>;

/// A port that is open to the local network. The connections from there end when this is
/// dropped.
struct Outside {
    address: Ipv4Addr,
    listening: JoinHandle<()>,
    _open: watch::Sender<()>,
}

/// Closes a port, and returns when that is done.
pub(super) fn close(runtime: &Handle, listening: JoinHandle<()>) {
    listening.abort();
    // It was stopped, and says nothing else.
    let _ = wait_for(runtime, listening);
}

/// A port that nobody is served at yet.
struct Listener {
    port: u16,
    server: Server,
}

impl Listener {
    fn at(address: SocketAddr, runtime: &Handle) -> io::Result<Self> {
        Self::new(StdListener::bind(address)?, runtime)
    }

    fn new(listener: StdListener, runtime: &Handle) -> io::Result<Self> {
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let _in_runtime = runtime.enter();
        let server = Server::new(TcpListener::from_std(listener)?);
        Ok(Self { port, server })
    }
}

impl Ports {
    fn listen(&mut self, device: &Device, Listener { port, server }: Listener) {
        let answers = SharedAnswers::default();
        let connected = Arc::clone(&answers);
        let running = run(server, connected, self.network.clone(), None);
        let served = Served {
            port,
            listening: self.runtime.spawn(running),
            answers,
            line: Arc::default(),
            outside: None,
        };
        self.served.insert(device.id.clone(), served);
    }

    /// A listener at the next port that no device has and no other program uses.
    fn next_free(&self) -> Option<Listener> {
        let is_taken = |port| port != 0 && self.served.values().any(|it| it.port == port);
        let ports = self.modbus.ports(&self.taken).filter(|&it| !is_taken(it));
        ports
            .take(TRIES)
            .find_map(|port| Listener::at((Ipv4Addr::LOCALHOST, port).into(), &self.runtime).ok())
    }

    /// Lets others reach the device at this address, or nobody without one.
    fn open(&mut self, device: &Id, open_on: Option<Ipv4Addr>) -> Result<(), String> {
        let Some(served) = self.served.get_mut(device) else {
            return Ok(());
        };
        if served.outside.as_ref().map(|it| it.address) == open_on {
            return Ok(());
        }
        if let Some(Outside { listening, .. }) = served.outside.take() {
            close(&self.runtime, listening);
        }
        let Some(address) = open_on else {
            return Ok(());
        };
        let there = SocketAddr::from((address, served.port));
        let listener = Listener::at(there, &self.runtime).map_err(|error| {
            if error.kind() == io::ErrorKind::AddrInUse {
                format!("another program already uses {there}")
            } else {
                format!("cannot listen on {there}: {error}")
            }
        })?;
        let (open, closed) = watch::channel(());
        let running = run(
            listener.server,
            Arc::clone(&served.answers),
            self.network.clone(),
            Some(closed),
        );
        served.outside = Some(Outside {
            address,
            listening: self.runtime.spawn(running),
            _open: open,
        });
        Ok(())
    }
}

impl Serving for Ports {
    fn follow(&mut self, devices: &[Device], open_on: Option<Ipv4Addr>) -> Followed {
        self.taken = own_ports(devices);
        let behind = behind_gateways(devices);
        for device in devices {
            // The type of the device may have been another one until now, or its gateway may
            // have come back.
            if (device.own_server.is_some() || behind.contains_key(&device.id))
                && let Some(Served {
                    listening, outside, ..
                }) = self.served.remove(&device.id)
            {
                let outside = outside.map(|it| it.listening);
                for it in [Some(listening), outside].into_iter().flatten() {
                    close(&self.runtime, it);
                }
            }
        }
        let mut followed = Followed::default();
        let mut at = BTreeMap::new();
        for device in served(devices) {
            let speaks = device.speaks(PROTOCOL);
            // What a gateway cannot do, nobody behind it can either.
            let units = units_of(device, devices);
            let not_served = |only_from_network, reason: String| {
                let behind = units.values().map(|it| it.id.clone());
                let all = [device.id.clone()].into_iter().chain(behind);
                let all = all.map(move |device| NotServed {
                    device,
                    protocol: PROTOCOL,
                    only_from_network,
                    reason: reason.clone(),
                });
                all.collect::<Vec<_>>()
            };
            if !self.served.contains_key(&device.id) {
                let Some(listener) = self.next_free() else {
                    if speaks {
                        let reason = "this computer has no free port for it".to_owned();
                        followed.not_served.extend(not_served(false, reason));
                    }
                    continue;
                };
                self.listen(device, listener);
            }
            let opened = self.open(&device.id, open_on.filter(|_| speaks));
            let network_host = open_on.filter(|_| opened.is_ok());
            if let Err(reason) = opened {
                followed.not_served.extend(not_served(true, reason));
            }
            let served = &self.served[&device.id];
            let port = served.port;
            at.insert(&device.id, At { port, network_host });
            let answers = match &device.gateway {
                _ if !speaks => Answers::Nobody,
                None => Answers::Device(Arc::new(Registers::of(device))),
                Some(gateway) => {
                    let registers = |it: &Device| Arc::new(Registers::of(it));
                    let units = units.iter().map(|(&number, it)| (number, registers(it)));
                    Answers::Gateway(Arc::new(Units {
                        gateway: device.id.clone(),
                        devices: units.collect(),
                        request_time: gateway.request_time,
                        line: Arc::clone(&served.line),
                    }))
                }
            };
            let shared = served.answers.write();
            *shared.unwrap_or_else(PoisonError::into_inner) = answers;
        }
        followed.lists = all_address_lists(devices, &at);
        // Nobody finds those that were removed, but their ports are still there.
        let is_there = |id: &Id| devices.iter().any(|it| it.id == *id);
        let gone = self.served.keys().filter(|&id| !is_there(id)).cloned();
        for device in gone.collect::<Vec<_>>() {
            // Closing cannot fail.
            let _ = self.open(&device, None);
        }
        followed
    }
}

/// The devices behind `gateway` that speak Modbus, by unit number.
fn units_of<'a>(gateway: &Device, devices: &'a [Device]) -> BTreeMap<u8, &'a Device> {
    let behind = gateway.gateway.iter().flat_map(|it| &it.devices);
    let units = behind.filter_map(|(&number, id)| {
        let device = devices.iter().find(|it| it.id == *id)?;
        device.speaks(PROTOCOL).then_some((number, device))
    });
    units.collect()
}

/// Serves those who connect. When `closed` has no sender any more, their connections end.
async fn run(
    server: Server,
    answers: SharedAnswers,
    network: Network,
    closed: Option<watch::Receiver<()>>,
) {
    let on_connected = |stream: TcpStream, client| {
        // Small answers must not wait for more to send. Without this it only
        // gets slower.
        let _ = stream.set_nodelay(true);
        let is_over = Arc::new(AtomicBool::new(false));
        let connection = Connection {
            answers: Arc::clone(&answers),
            network: network.clone(),
            client,
            is_over: Arc::clone(&is_over),
        };
        let closed = closed.clone().map(|mut it| -> Closed {
            Box::pin(async move { while it.changed().await.is_ok() {} })
        });
        let stream = Line {
            stream,
            is_over,
            closed,
        };
        async move { Ok(Some((connection, stream))) }
    };
    loop {
        // An error of one client means that it is gone or does not speak Modbus.
        let on_error = |_: io::Error| {};
        // It returns when a client could not be let in. Do not spin on that.
        let _ = server.serve(&on_connected, on_error).await;
        time::sleep(Duration::from_millis(100)).await;
    }
}

/// The registers of one device. The place in a list is the address.
struct Registers {
    device: Id,
    input: Vec<Register>,
    holding: Vec<Register>,
}

struct Register {
    point: DevicePoint,
    /// The value is what the register holds, divided by ten to the power of this.
    decimals: i32,
}

impl Registers {
    fn of(device: &Device) -> Self {
        let registers = device.points.iter().cloned().map(Register::new);
        let (input, holding) = registers.partition(|it| it.point.access == Access::Read);
        Self {
            device: device.id.clone(),
            input,
            holding,
        }
    }

    fn address_list(&self, device: &Device, At { port, network_host }: At) -> AddressList {
        let tables = [(Table::Input, &self.input), (Table::Holding, &self.holding)];
        let points = tables.into_iter().flat_map(|(table, registers)| {
            let registers = (0..).zip(registers);
            registers.map(move |(address, register)| register.point_address(table, address))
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
}

/// What the type of `device` says of the server in its program.
fn own_address_list(
    device: &Device,
    ModbusServer { address, points }: &ModbusServer,
) -> AddressList {
    AddressList {
        device: device.id.clone(),
        name: device.name.clone(),
        protocol: PROTOCOL,
        host: *address.ip(),
        network_host: None,
        port: address.port(),
        device_number: None,
        unit_number: None,
        gateway: None,
        own_server: true,
        points: points.iter().map(own_point_address).collect(),
    }
}

fn own_point_address(point: &ModbusPoint) -> PointAddress {
    let access = if point.writable {
        Access::ReadWrite
    } else {
        Access::Read
    };
    let place = Place::Register {
        table: point.table,
        register: first_register(point.table) + u32::from(point.address),
        address: point.address,
        data_type: DATA_TYPE,
        scale: point.scale,
    };
    PointAddress::new(&point.id, access, &point.kind, place)
}

/// The number that people use for the address 0 of a table.
fn first_register(table: Table) -> u32 {
    match table {
        Table::Input => 30001,
        Table::Holding => 40001,
    }
}

impl Register {
    fn new(point: DevicePoint) -> Self {
        let decimals = match point.kind {
            // Its number says which of them it is.
            ValueKind::Number { ref states, .. } if !states.is_empty() => 0,
            ValueKind::Number { min, max, .. } => decimals(min, max),
            ValueKind::Switch => 0,
        };
        Self { point, decimals }
    }

    fn point_address(&self, table: Table, address: u16) -> PointAddress {
        let place = Place::Register {
            table,
            register: first_register(table) + u32::from(address),
            address,
            data_type: DATA_TYPE,
            scale: self.shifted(1.0, -self.decimals),
        };
        let DevicePoint { id, kind, access } = &self.point;
        PointAddress::new(&id.point, *access, kind, place)
    }

    /// `None` when the device has no such point any more.
    fn read(&self, readings: &Readings<'_>) -> Option<u16> {
        let reading = readings.get(&self.point.id)?;
        Some(self.encode(reading.shown()?))
    }

    fn encode(&self, value: Value) -> u16 {
        match value {
            Value::Switch(on) => u16::from(on),
            // The scale is chosen so that every value in the range fits.
            Value::Number(number) => {
                let register = self.shifted(number, self.decimals).round() as i16;
                register.cast_unsigned()
            }
        }
    }

    /// `None` when the point cannot have this value.
    fn decode(&self, register: u16) -> Option<Value> {
        let value = match (&self.point.kind, register) {
            (ValueKind::Switch, 0) => Value::Switch(false),
            (ValueKind::Switch, 1) => Value::Switch(true),
            (ValueKind::Switch, _) => return None,
            (ValueKind::Number { .. }, _) => {
                let number = f64::from(register.cast_signed());
                Value::Number(self.shifted(number, -self.decimals))
            }
        };
        let problem = self.point.kind.problem_with(value);
        problem.is_none().then_some(value)
    }

    /// `number` with its decimal point moved. It divides by whole numbers rather
    /// than multiply by fractions, so that 213 becomes 21.3 and not
    /// 21.300000000000001.
    fn shifted(&self, number: f64, places: i32) -> f64 {
        let factor = 10_f64.powi(places.abs());
        if places < 0 {
            number / factor
        } else {
            number * factor
        }
    }
}

/// How many decimals of a number from `min` to `max` go in a register.
///
/// One, as is usual in buildings. A narrow range gets more, to have at least a
/// hundred steps. A wide one gets fewer, below 0 for tens and hundreds, to fit.
fn decimals(min: f64, max: f64) -> i32 {
    let fits = |decimals: i32| {
        let largest = min.abs().max(max.abs());
        largest * 10_f64.powi(decimals) <= f64::from(i16::MAX)
    };
    let is_fine = |decimals: i32| (max - min) * 10_f64.powi(decimals) >= 100.0;
    let enough = (1..4).find(|&it| is_fine(it)).unwrap_or(4);
    (-300..=enough).rev().find(|&it| fits(it)).unwrap_or(0)
}

/// One client that is connected to one device, or to a gateway.
struct Connection {
    answers: SharedAnswers,
    network: Network,
    client: SocketAddr,
    /// Tells the [`Line`] to close.
    is_over: Arc<AtomicBool>,
}

/// The stream to one client. The library cannot close it, but stops when there is
/// nothing more to read.
struct Line {
    stream: TcpStream,
    is_over: Arc<AtomicBool>,
    /// For a client on the local network.
    closed: Option<Closed>,
}

/// Is ready when the devices are not open to the local network any more.
type Closed = Pin<Box<dyn Future<Output = ()> + Send + Sync>>;

impl AsyncRead for Line {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(closed) = &mut self.closed
            && closed.as_mut().poll(context).is_ready()
        {
            self.closed = None;
            self.is_over.store(true, Ordering::Relaxed);
        }
        if self.is_over.load(Ordering::Relaxed) {
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.stream).poll_read(context, buffer)
    }
}

impl AsyncWrite for Line {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(context, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(context)
    }
}

/// What a gateway answers when the device that is meant does not.
const NOT_BEHIND_GATEWAY: ExceptionCode = ExceptionCode::GatewayTargetDevice;

/// Why a request does not get what it asked for.
enum Failure {
    Exception(ExceptionCode),
    /// The device is silent.
    Silent,
}

impl From<ExceptionCode> for Failure {
    fn from(code: ExceptionCode) -> Self {
        Self::Exception(code)
    }
}

impl From<NoAnswer> for Failure {
    fn from(why: NoAnswer) -> Self {
        match why {
            NoAnswer::Silent => Self::Silent,
            NoAnswer::NotBehindGateway => NOT_BEHIND_GATEWAY.into(),
            NoAnswer::Ended => Self::Exception(ExceptionCode::ServerDeviceFailure),
        }
    }
}

impl Service for Connection {
    type Request = SlaveRequest<'static>;
    /// `None` when the device is silent.
    type Response = Option<Response>;
    type Exception = ExceptionCode;
    type Future = Pin<Box<dyn Future<Output = Result<Option<Response>, ExceptionCode>> + Send>>;

    fn call(&self, SlaveRequest { slave, request }: Self::Request) -> Self::Future {
        let answers = self.answers.read();
        let answers = answers.unwrap_or_else(PoisonError::into_inner).clone();
        let network = self.network.clone();
        let client = self.client;
        let is_over = Arc::clone(&self.is_over);
        Box::pin(async move {
            let answer = match answers {
                Answers::Nobody => Err(Failure::Silent),
                Answers::Device(registers) => {
                    answer_of_device(&network, registers, client, request).await
                }
                Answers::Gateway(units) => units.answer(&network, slave, client, request).await,
            };
            match answer {
                Ok(response) => Ok(Some(response)),
                Err(Failure::Exception(code)) => Err(code),
                Err(Failure::Silent) => {
                    is_over.store(true, Ordering::Relaxed);
                    Ok(None)
                }
            }
        })
    }
}

impl Units {
    /// Passes the request on when the line is free, and returns when it is free again.
    async fn answer(
        &self,
        network: &Network,
        number: u8,
        client: SocketAddr,
        request: Request<'static>,
    ) -> Result<Response, Failure> {
        let mut late = self.line.lock().await;
        let begun = Instant::now();
        let answer = match self.devices.get(&number) {
            Some(registers) => {
                let network = network.behind(self.gateway.clone());
                answer_of_device(&network, Arc::clone(registers), client, request).await
            }
            None => {
                network.read(self.gateway.clone(), |_| ()).await?;
                Err(NOT_BEHIND_GATEWAY.into())
            }
        };
        if matches!(answer, Err(Failure::Silent)) {
            // Nothing was sent on the line.
            return answer;
        }
        let left = network.in_real_time(self.request_time);
        let left = left.saturating_sub(begun.elapsed());
        let wait = left.saturating_sub(*late);
        if wait.is_zero() {
            *late -= left;
        } else {
            let asleep = Instant::now();
            time::sleep(wait).await;
            *late = asleep.elapsed().saturating_sub(wait);
        }
        answer
    }
}

/// What the device answers, or its gateway in its place.
async fn answer_of_device(
    network: &Network,
    registers: Arc<Registers>,
    client: SocketAddr,
    request: Request<'static>,
) -> Result<Response, Failure> {
    let device = registers.device.clone();
    let answer = answer(network, registers, client, request).await;
    // What is wrong with a request is often clear without the simulation, but a silent device
    // does not even say that.
    if let Err(Failure::Exception(_)) = answer
        && let Err(why @ (NoAnswer::Silent | NoAnswer::NotBehindGateway)) =
            network.read(device, |_| ()).await
    {
        return Err(why.into());
    }
    answer
}

async fn answer(
    network: &Network,
    registers: Arc<Registers>,
    client: SocketAddr,
    request: Request<'static>,
) -> Result<Response, Failure> {
    match request {
        Request::ReadInputRegisters(first, count) => {
            let read = read(network, registers, Table::Input, first, count);
            read.await.map(Response::ReadInputRegisters)
        }
        Request::ReadHoldingRegisters(first, count) => {
            let read = read(network, registers, Table::Holding, first, count);
            read.await.map(Response::ReadHoldingRegisters)
        }
        Request::WriteSingleRegister(address, register) => {
            write(network, &registers, client, address, &[register]).await?;
            Ok(Response::WriteSingleRegister(address, register))
        }
        Request::WriteMultipleRegisters(first, written) => {
            write(network, &registers, client, first, &written).await?;
            // It is at most 123, or the write would have been refused.
            let count = written.len() as u16;
            Ok(Response::WriteMultipleRegisters(first, count))
        }
        _ => Err(ExceptionCode::IllegalFunction.into()),
    }
}

async fn read(
    network: &Network,
    registers: Arc<Registers>,
    table: Table,
    first: u16,
    count: u16,
) -> Result<Vec<u16>, Failure> {
    let range = range(first, count.into(), &READABLE)?;
    let device = registers.device.clone();
    let read = move |readings: Readings<'_>| {
        let table = match table {
            Table::Input => &registers.input,
            Table::Holding => &registers.holding,
        };
        let registers = table.get(range);
        let registers = registers.ok_or(ExceptionCode::IllegalDataAddress)?;
        let read: Option<_> = registers.iter().map(|it| it.read(&readings)).collect();
        read.ok_or(ExceptionCode::ServerDeviceFailure)
    };
    Ok(network.read(device, read).await??)
}

async fn write(
    network: &Network,
    registers: &Registers,
    client: SocketAddr,
    first: u16,
    written: &[u16],
) -> Result<(), Failure> {
    let range = range(first, written.len(), &WRITABLE)?;
    let holding = registers.holding.get(range);
    let holding = holding.ok_or(ExceptionCode::IllegalDataAddress)?;
    let values = holding.iter().zip(written).map(|(register, &written)| {
        let value = register.decode(written)?;
        Some((register.point.id.clone(), value))
    });
    let values: Option<_> = values.collect();
    let values = values.ok_or(ExceptionCode::IllegalDataValue)?;

    if network.gateway.is_some() {
        // A write says nothing about the gateway.
        network.read(registers.device.clone(), |_| ()).await?;
    }
    let written = network.write(client, values).await;
    written.map_err(|error| match error {
        NotWritten::Refused(Refused::Silent) if network.gateway.is_some() => {
            NOT_BEHIND_GATEWAY.into()
        }
        NotWritten::Refused(Refused::Silent) => Failure::Silent,
        NotWritten::Refused(Refused::BadValue(_)) => ExceptionCode::IllegalDataValue.into(),
        NotWritten::Refused(_) | NotWritten::Ended => ExceptionCode::ServerDeviceFailure.into(),
    })
}

/// Which registers a request is about. They may not exist.
fn range(
    first: u16,
    count: usize,
    allowed: &RangeInclusive<usize>,
) -> Result<Range<usize>, ExceptionCode> {
    let first = usize::from(first);
    let range = allowed.contains(&count).then(|| first..first + count);
    range.ok_or(ExceptionCode::IllegalDataValue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::points::PointId;

    fn register(min: f64, max: f64) -> Register {
        Register::new(DevicePoint {
            id: "ahu-1/air-flow".parse::<PointId>().expect("a point"),
            kind: ValueKind::number("l/s", min, max),
            access: Access::ReadWrite,
        })
    }

    #[test]
    fn every_range_fits_in_a_register_with_the_decimals_it_needs() {
        for (min, max, decimals) in [
            (-50.0, 100.0, 1),
            (0.0, 100.0, 1),
            (0.0, 3276.7, 1),
            (0.0, 3276.8, 0),
            (0.0, 10_000.0, 0),
            (0.0, 100_000.0, -1),
            (-1e9, 0.0, -5),
            (0.0, 5.0, 2),
            (0.0, 1.0, 2),
            (100.0, 100.5, 2),
            (0.0, 0.0, 4),
        ] {
            let register = register(min, max);
            assert_eq!(register.decimals, decimals, "{min} to {max}");
            for end in [min, max] {
                let encoded = register.encode(Value::Number(end));
                let wrong = (f64::from(encoded.cast_signed()) * 10_f64.powi(-decimals) - end).abs();
                assert!(wrong <= 0.5 * 10_f64.powi(-decimals), "{min} to {max}");
            }
        }
    }

    #[test]
    fn numbers_come_back_as_they_were_written() {
        let register = register(-50.0, 100.0);
        for tenths in -500_i16..=1000 {
            let value = register.decode(tenths.cast_unsigned());
            assert_eq!(value, Some(Value::Number(f64::from(tenths) / 10.0)));
            let encoded = value.map(|it| register.encode(it));
            assert_eq!(encoded, Some(tenths.cast_unsigned()));
        }
        assert_eq!(register.decode(1001), None);
        assert_eq!(register.decode((-501_i16).cast_unsigned()), None);
    }
}
