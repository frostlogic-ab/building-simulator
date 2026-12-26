//! `buildings/one-room` on BACnet/IP, and a client that asks from this computer.

#![allow(dead_code, reason = "each test uses only some of it")]

use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bacnet_client::client::{BACnetClient, Broadcast, CovEvent, Station};
use bacnet_encoding::primitives::{decode_application_value, encode_property_value};
use bacnet_services::who_is::DeviceInstanceRange;
use bacnet_transport::bip::{BipMode, BipTransport, ForeignDeviceConfig};
use bacnet_types::constructed::{PropertyReference, ReadAccessSpecification};
use bacnet_types::enums::{ErrorCode, ObjectType, PropertyIdentifier as P};
use bacnet_types::error::{Error, RemoteError};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bsim_core::clock::{Clock, Control, Mode, steps_in};
use bsim_core::equipment::description::ProtocolName;
use bsim_core::equipment::{Library, library};
use bsim_core::model::commands::Edit;
use bsim_core::model::file;
use bsim_core::model::values::Value;
use bsim_core::points::{Activity, PointId, Points, Sender};
use bsim_core::protocols::bacnet::Bacnet;
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{AddressBook, AddressList, Place, PointAddress, Servers};
use bsim_core::simulation::{Command, Request, Simulation};
use tokio::runtime::Runtime;

/// Longer than anything here takes, also on a busy computer.
pub const PATIENCE: Duration = Duration::from_secs(20);
/// How long a client waits before it says that nobody answered.
pub const SILENCE: Duration = Duration::from_millis(700);
pub const MINUTE: Duration = Duration::from_secs(60);

pub const UNIT: &str = "ahu-1";
pub const ROOM_UNIT: &str = "room-unit-1";

pub fn one_room() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room")
}

/// Every type speaks BACnet, so that the air handling unit does too. It has more points.
pub fn all_on_bacnet() -> Library {
    let mut library = library();
    for equipment in library.values_mut() {
        Arc::make_mut(equipment).protocol = ProtocolName::BacnetIp;
    }
    library
}

pub fn start(library: &Library) -> Clock<Simulation> {
    let building = file::load(&one_room(), library).expect("one-room should be valid");
    Simulation::start(building)
}

pub fn point(device: &str, point: &str) -> PointId {
    format!("{device}/{point}").parse().expect("a point")
}

/// A building that is served over the protocols that its devices speak. It ends when this is dropped.
pub struct Served {
    pub control: Control<Request>,
    pub lists: Vec<AddressList>,
    pub book: AddressBook,
    clock: Option<JoinHandle<()>>,
}

impl Served {
    /// After `time` at full speed, and then in `mode`.
    pub fn after(time: Duration, mode: Mode, library: &Library) -> Self {
        let mut clock = start(library);
        let control = clock.control();
        control.set_mode(Mode::Batch);
        clock.run_until(steps_in(time));
        control.set_mode(mode);

        let (modbus, bacnet) = (Modbus::new(0), Bacnet::new(0));
        let servers = Servers::start(&[&modbus, &bacnet], clock.simulated(), control.clone());
        let servers = servers.expect("the servers should start");
        let lists = servers.address_lists().to_vec();
        let book = servers.address_book();
        let clock = thread::spawn(move || {
            clock.run();
            drop(servers);
        });
        Self {
            control,
            lists,
            book,
            clock: Some(clock),
        }
    }

    /// Standing still, after enough time for everything to have moved.
    pub fn paused() -> Self {
        Self::after(20 * MINUTE, Mode::Paused, &all_on_bacnet())
    }

    pub fn list(&self, device: &str, protocol: &str) -> &AddressList {
        let mut lists = self.lists.iter();
        let list =
            lists.find(|it| it.device.as_str() == device && it.protocol.to_string() == protocol);
        list.unwrap_or_else(|| panic!("{device} is not on {protocol}"))
    }

    /// The addresses of a device that begins to speak Modbus as well now.
    pub fn with_modbus(&self, device: &str) -> AddressList {
        self.change(Command::Edit(Edit::SetProtocol {
            equipment: point(device, "any").device,
            protocol: ProtocolName::ModbusTcp,
            on: true,
        }));
        let end = real_time() + PATIENCE;
        loop {
            let lists = self.book.now();
            let mut lists = lists.iter().filter(|it| it.device.as_str() == device);
            if let Some(list) = lists.find(|it| it.protocol == ProtocolName::ModbusTcp) {
                return list.clone();
            }
            assert!(real_time() < end, "{device} does not speak Modbus");
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn client(&self) -> Client {
        Client::connect(self.list(ROOM_UNIT, "bacnet-ip").port)
    }

    pub fn look<T: Send + 'static>(&self, look: impl FnOnce(&Points) -> T + Send + 'static) -> T {
        let (show, shown) = mpsc::channel();
        let look = move |_, simulation: &Simulation| {
            show.send(look(simulation.points())).expect("a listener");
        };
        self.control.send(Request::Look(Box::new(look)));
        shown.recv_timeout(PATIENCE).expect("a look")
    }

    pub fn activity(&self) -> Vec<Activity> {
        self.look(|points| points.activity().to_vec())
    }

    pub fn change(&self, command: Command) {
        let (answer, answered) = mpsc::channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("a listener"));
        self.control.send(Request::Change(command, answer));
        assert_eq!(answered.recv_timeout(PATIENCE), Ok(Ok(())));
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.control.stop();
        if let Some(clock) = self.clock.take() {
            let ended = clock.join();
            assert!(ended.is_ok() || thread::panicking(), "the clock panicked");
        }
    }
}

#[expect(clippy::disallowed_methods, reason = "the servers run in real time")]
pub fn real_time() -> Instant {
    Instant::now()
}

/// Asks from this computer, as any other program would.
pub struct Client {
    pub runtime: Runtime,
    pub bacnet: BACnetClient<BipTransport>,
}

impl Client {
    pub fn connect(router: u16) -> Self {
        let runtime = Runtime::new().expect("a runtime");
        let bacnet = runtime.block_on(async {
            let bacnet = BACnetClient::bip_builder()
                .interface(Ipv4Addr::LOCALHOST)
                .port(0)
                .broadcast_address(Ipv4Addr::LOCALHOST)
                .mode(BipMode::Foreign(ForeignDeviceConfig {
                    bbmd: (Ipv4Addr::LOCALHOST, router).into(),
                    ttl: 60,
                    renewal_interval: None,
                }))
                .apdu_timeout_ms(SILENCE.as_millis() as u64)
                .apdu_retries(0);
            bacnet.build().await.expect("a client")
        });
        let client = Self { runtime, bacnet };
        let end = real_time() + PATIENCE;
        let is_registered = || {
            let registration = client.bacnet.foreign_registration();
            registration.expect("a client").registered
        };
        while !is_registered() {
            assert!(real_time() < end, "the router does not let it in");
            thread::sleep(Duration::from_millis(5));
        }
        client
    }

    /// The numbers of all devices that say that they are there.
    pub fn search(&self) -> BTreeSet<u32> {
        let since = real_time();
        let range = DeviceInstanceRange::new(0, 4_194_302).expect("a range");
        let asked = self.bacnet.who_is(Broadcast::Global, Some(range));
        self.runtime.block_on(asked).expect("a question");
        thread::sleep(SILENCE);
        let found = self.runtime.block_on(self.bacnet.discovered_devices());
        let answered = found
            .iter()
            .filter(|it| it.last_announced.is_some_and(|at| at >= since));
        answered
            .map(|it| it.object_identifier.instance_number())
            .collect()
    }

    /// Where it is, which the client knows from an earlier search.
    pub fn station(&self, device: u32) -> Station {
        let station = self.bacnet.resolve_device(device);
        self.runtime.block_on(station).expect("a device")
    }

    pub fn read(
        &self,
        device: u32,
        object: ObjectIdentifier,
        property: P,
    ) -> Result<PropertyValue, Error> {
        let station = self.station(device);
        let read = self.bacnet.read_property(&station, object, property, None);
        let answer = self.runtime.block_on(read)?;
        Ok(values(&answer.property_value).remove(0))
    }

    /// Everything in one answer: these properties of each object, in this order.
    pub fn read_all(
        &self,
        device: u32,
        objects: &[ObjectIdentifier],
        properties: &[P],
    ) -> Vec<Vec<PropertyValue>> {
        let station = self.station(device);
        let of_each = properties.iter().map(|&it| PropertyReference {
            property_identifier: it,
            property_array_index: None,
        });
        let asked = objects.iter().map(|&it| ReadAccessSpecification {
            object_identifier: it,
            list_of_property_references: of_each.clone().collect(),
        });
        let read = self
            .bacnet
            .read_property_multiple(&station, asked.collect());
        let answer = self.runtime.block_on(read).expect("an answer");
        let results = answer.list_of_read_access_results.into_iter();
        let results = results.map(|object| {
            let read = object.list_of_results.into_iter().map(|it| {
                let property = it.property_identifier;
                let value = it.property_value;
                values(&value.unwrap_or_else(|| panic!("{property}: {:?}", it.error))).remove(0)
            });
            read.collect()
        });
        results.collect()
    }

    /// Without a priority, as most tools do.
    pub fn write(
        &self,
        device: u32,
        object: ObjectIdentifier,
        property: P,
        value: &PropertyValue,
    ) -> Result<(), Error> {
        self.write_with(device, object, property, value, None)
    }

    /// Asks for a present value with a priority. NULL releases it.
    pub fn command(
        &self,
        device: u32,
        object: ObjectIdentifier,
        priority: u8,
        value: &PropertyValue,
    ) -> Result<(), Error> {
        self.write_with(device, object, P::PRESENT_VALUE, value, Some(priority))
    }

    fn write_with(
        &self,
        device: u32,
        object: ObjectIdentifier,
        property: P,
        value: &PropertyValue,
        priority: Option<u8>,
    ) -> Result<(), Error> {
        let mut encoded = bytes::BytesMut::new();
        encode_property_value(&mut encoded, value).expect("a value");
        let station = self.station(device);
        let encoded = encoded.to_vec();
        let write = self
            .bacnet
            .write_property(&station, object, property, None, encoded, priority);
        self.runtime.block_on(write)
    }

    /// As the activity list names it.
    pub fn address(&self) -> Sender {
        let mac = self.bacnet.local_mac();
        let address = Ipv4Addr::new(mac[0], mac[1], mac[2], mac[3]);
        let port = u16::from_be_bytes([mac[4], mac[5]]);
        Sender::Address((address, port).into())
    }
}

pub fn values(encoded: &[u8]) -> Vec<PropertyValue> {
    let mut values = Vec::new();
    let mut at = 0;
    while at < encoded.len() {
        let (value, next) = decode_application_value(encoded, at).expect("a value");
        values.push(value);
        at = next;
    }
    values
}

pub fn object(address: &PointAddress) -> ObjectIdentifier {
    let Place::Object {
        object_type,
        instance,
    } = address.place
    else {
        panic!("{} is not an object", address.point);
    };
    let object_type = match object_type {
        "analog-input" => ObjectType::ANALOG_INPUT,
        "analog-value" => ObjectType::ANALOG_VALUE,
        "binary-input" => ObjectType::BINARY_INPUT,
        "binary-value" => ObjectType::BINARY_VALUE,
        "multi-state-input" => ObjectType::MULTI_STATE_INPUT,
        "multi-state-value" => ObjectType::MULTI_STATE_VALUE,
        other => panic!("{other}"),
    };
    ObjectIdentifier::new(object_type, instance).expect("an object")
}

/// The object of a point.
pub fn object_of(list: &AddressList, name: &str) -> ObjectIdentifier {
    let mut points = list.points.iter();
    object(points.find(|it| it.point.as_str() == name).expect(name))
}

pub fn number(list: &AddressList) -> u32 {
    list.device_number.expect("a device number")
}

/// What a client should be given for `value`.
pub fn sent(value: Value) -> PropertyValue {
    match value {
        Value::Switch(on) => PropertyValue::Enumerated(on.into()),
        Value::Number(number) => PropertyValue::Real(number as f32),
    }
}

pub fn text(text: &str) -> PropertyValue {
    PropertyValue::CharacterString(text.to_owned())
}

pub fn error_code(outcome: Result<(), Error>) -> ErrorCode {
    match outcome {
        Err(Error::Remote(RemoteError::Error { code, .. })) => code,
        other => panic!("{other:?} is not an error of the device"),
    }
}

pub fn has_no_answer<T: std::fmt::Debug>(outcome: Result<T, Error>) -> bool {
    matches!(outcome, Err(Error::Remote(RemoteError::Abort { .. })))
}

/// What a device told a client without being asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// The number that the client chose when it asked for notices.
    pub process: u32,
    pub object: ObjectIdentifier,
    /// The seconds until there are no more. 0 is never.
    pub time_left: u32,
    pub values: Vec<(P, PropertyValue)>,
}

impl Notice {
    pub fn present_value(&self) -> &PropertyValue {
        let mut values = self.values.iter();
        let value = values.find(|(property, _)| *property == P::PRESENT_VALUE);
        &value.expect("a present value").1
    }
}

/// The notices that come to a client from now on.
pub struct Notices<'a> {
    client: &'a Client,
    from: tokio::sync::broadcast::Receiver<CovEvent>,
}

impl Client {
    pub fn notices(&self) -> Notices<'_> {
        Notices {
            client: self,
            from: self.bacnet.cov_notifications(),
        }
    }
}

impl Notices<'_> {
    /// How many have come that nobody has looked at.
    pub fn waiting(&self) -> usize {
        self.from.len()
    }

    /// The next one. `None` when there is none for longer than any takes.
    pub fn next(&mut self) -> Option<Notice> {
        let next = async { tokio::time::timeout(SILENCE, self.from.recv()).await };
        let next = self.client.runtime.block_on(next).ok()?;
        let CovEvent::Object(it) = next.expect("no notice is lost") else {
            panic!("a notice about several objects");
        };
        let it = it.notification;
        let of_each = it.list_of_values.iter();
        Some(Notice {
            process: it.subscriber_process_identifier,
            object: it.monitored_object_identifier,
            time_left: it.time_remaining,
            values: of_each
                .map(|it| (it.property_identifier, values(&it.value).remove(0)))
                .collect(),
        })
    }
}
