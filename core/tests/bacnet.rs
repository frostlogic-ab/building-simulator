//! The devices of `buildings/one-room` on the network, seen by BACnet clients. A client from
//! another author is in `tests/protocols/bacnet.mjs`.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Stdio};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bacnet_client::client::{BACnetClient, Broadcast, Station};
use bacnet_encoding::primitives::{decode_application_value, encode_property_value};
use bacnet_services::who_is::DeviceInstanceRange;
use bacnet_transport::bip::{BipMode, BipTransport, ForeignDeviceConfig};
use bacnet_types::constructed::{PropertyReference, ReadAccessSpecification};
use bacnet_types::enums::{EngineeringUnits, ErrorCode, ObjectType, PropertyIdentifier as P};
use bacnet_types::error::{Error, RemoteError};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bsim_core::clock::{Clock, Control, Mode, Speed, steps_in};
use bsim_core::equipment::description::{Given, MovedBy, Point, ProtocolName};
use bsim_core::equipment::{Library, library};
use bsim_core::model::commands::Edit;
use bsim_core::model::file;
use bsim_core::model::values::{Quantity, Value, ValueKind};
use bsim_core::points::{Activity, Change, PointId, Points, Sender, What};
use bsim_core::protocols::bacnet::{Bacnet, FIRST_DEVICE};
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{AddressBook, AddressList, Place, PointAddress, Servers};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value as Json, json};
use tokio::runtime::Runtime;

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long a client waits before it says that nobody answered.
const SILENCE: Duration = Duration::from_millis(700);
const MINUTE: Duration = Duration::from_secs(60);

const UNIT: &str = "ahu-1";
const ROOM_UNIT: &str = "room-unit-1";

fn one_room() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room")
}

/// Every type speaks BACnet, so that the air handling unit does too. It has more points.
fn all_on_bacnet() -> Library {
    let mut library = library();
    for equipment in library.values_mut() {
        Arc::make_mut(equipment).protocol = ProtocolName::BacnetIp;
    }
    library
}

fn start(library: &Library) -> Clock<Simulation> {
    let building = file::load(&one_room(), library).expect("one-room should be valid");
    Simulation::start(building)
}

fn point(device: &str, point: &str) -> PointId {
    format!("{device}/{point}").parse().expect("a point")
}

/// A building that is served over both protocols. It ends when this is dropped.
struct Served {
    control: Control<Request>,
    lists: Vec<AddressList>,
    book: AddressBook,
    clock: Option<JoinHandle<()>>,
}

impl Served {
    /// After `time` at full speed, and then in `mode`.
    fn after(time: Duration, mode: Mode, library: &Library) -> Self {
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
    fn paused() -> Self {
        Self::after(20 * MINUTE, Mode::Paused, &all_on_bacnet())
    }

    fn list(&self, device: &str, protocol: &str) -> &AddressList {
        let mut lists = self.lists.iter();
        let list =
            lists.find(|it| it.device.as_str() == device && it.protocol.to_string() == protocol);
        list.unwrap_or_else(|| panic!("{device} is not on {protocol}"))
    }

    fn client(&self) -> Client {
        Client::connect(self.list(ROOM_UNIT, "bacnet-ip").port)
    }

    fn look<T: Send + 'static>(&self, look: impl FnOnce(&Points) -> T + Send + 'static) -> T {
        let (show, shown) = mpsc::channel();
        let look = move |_, simulation: &Simulation| {
            show.send(look(simulation.points())).expect("a listener");
        };
        self.control.send(Request::Look(Box::new(look)));
        shown.recv_timeout(PATIENCE).expect("a look")
    }

    fn activity(&self) -> Vec<Activity> {
        self.look(|points| points.activity().to_vec())
    }

    fn change(&self, command: Command) {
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
fn real_time() -> Instant {
    Instant::now()
}

/// Asks from this computer, as any other program would.
struct Client {
    runtime: Runtime,
    bacnet: BACnetClient<BipTransport>,
}

impl Client {
    fn connect(router: u16) -> Self {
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
    fn search(&self) -> BTreeSet<u32> {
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
    fn station(&self, device: u32) -> Station {
        let station = self.bacnet.resolve_device(device);
        self.runtime.block_on(station).expect("a device")
    }

    fn read(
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
    fn read_all(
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

    fn write(
        &self,
        device: u32,
        object: ObjectIdentifier,
        property: P,
        value: &PropertyValue,
    ) -> Result<(), Error> {
        let mut encoded = bytes::BytesMut::new();
        encode_property_value(&mut encoded, value).expect("a value");
        let station = self.station(device);
        let encoded = encoded.to_vec();
        let write = self
            .bacnet
            .write_property(&station, object, property, None, encoded, None);
        self.runtime.block_on(write)
    }
}

fn values(encoded: &[u8]) -> Vec<PropertyValue> {
    let mut values = Vec::new();
    let mut at = 0;
    while at < encoded.len() {
        let (value, next) = decode_application_value(encoded, at).expect("a value");
        values.push(value);
        at = next;
    }
    values
}

fn object(address: &PointAddress) -> ObjectIdentifier {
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
fn object_of(list: &AddressList, name: &str) -> ObjectIdentifier {
    let mut points = list.points.iter();
    object(points.find(|it| it.point.as_str() == name).expect(name))
}

fn number(list: &AddressList) -> u32 {
    list.device_number.expect("a device number")
}

/// What a client should be given for `value`.
fn sent(value: Value) -> PropertyValue {
    match value {
        Value::Switch(on) => PropertyValue::Enumerated(on.into()),
        Value::Number(number) => PropertyValue::Real(number as f32),
    }
}

fn text(text: &str) -> PropertyValue {
    PropertyValue::CharacterString(text.to_owned())
}

fn error_code(outcome: Result<(), Error>) -> ErrorCode {
    match outcome {
        Err(Error::Remote(RemoteError::Error { code, .. })) => code,
        other => panic!("{other:?} is not an error of the device"),
    }
}

fn has_no_answer<T: std::fmt::Debug>(outcome: Result<T, Error>) -> bool {
    matches!(outcome, Err(Error::Remote(RemoteError::Abort { .. })))
}

#[test]
fn a_client_finds_each_device_with_a_number_and_a_name_of_its_own() {
    let served = Served::paused();
    let client = served.client();
    assert_eq!(client.search(), [FIRST_DEVICE, FIRST_DEVICE + 1].into());
    for (device, name) in [(UNIT, "Air handling unit"), (ROOM_UNIT, "Room unit")] {
        let number = number(served.list(device, "bacnet-ip"));
        let itself = ObjectIdentifier::new(ObjectType::DEVICE, number).expect("a device");
        let read = |property| client.read(number, itself, property).expect("an answer");
        assert_eq!(read(P::OBJECT_NAME), text(device));
        assert_eq!(read(P::DESCRIPTION), text(name));
        // It has no other time than that of the simulation, which it does not tell.
        assert!(client.read(number, itself, P::LOCAL_TIME).is_err());
    }
}

#[test]
fn names_units_and_ranges_are_those_of_the_modbus_address_list() {
    let served = Served::paused();
    let client = served.client();
    client.search();
    for device in [UNIT, ROOM_UNIT] {
        let modbus = served.list(device, "modbus-tcp");
        let bacnet = served.list(device, "bacnet-ip");
        assert_eq!(bacnet.name, modbus.name);
        // The same but for the place, in another order.
        let about = |list: &AddressList| -> BTreeSet<String> {
            let points = list.points.iter();
            let about = points.map(|it| {
                let (point, unit) = (&it.point, &it.unit);
                format!(
                    "{point} {:?} {} {unit:?} {} {}",
                    it.access, it.kind, it.min, it.max
                )
            });
            about.collect()
        };
        assert_eq!(about(bacnet), about(modbus));

        // And that is what the device says itself.
        for it in &modbus.points {
            let object = object_of(bacnet, it.point.as_str());
            let read = |property| client.read(number(bacnet), object, property);
            assert_eq!(read(P::OBJECT_NAME).ok(), Some(text(it.point.as_str())));
            let Some(unit) = &it.unit else {
                assert!(read(P::UNITS).is_err(), "a switch has no unit");
                continue;
            };
            let expected = match unit.as_str() {
                "°C" => EngineeringUnits::DEGREES_CELSIUS,
                "%" => EngineeringUnits::PERCENT,
                "l/s" => EngineeringUnits::LITERS_PER_SECOND,
                "Pa" => EngineeringUnits::PASCALS,
                "ppm" => EngineeringUnits::PARTS_PER_MILLION,
                other => panic!("what is {other} in BACnet?"),
            };
            let units = PropertyValue::Enumerated(expected.to_raw());
            assert_eq!(read(P::UNITS).ok(), Some(units), "{}", it.point);
            for (property, end) in [(P::MIN_PRES_VALUE, it.min), (P::MAX_PRES_VALUE, it.max)] {
                let end = PropertyValue::Real(end as f32);
                assert_eq!(read(property).ok(), Some(end), "{}", it.point);
            }
        }
    }
}

#[test]
fn a_client_gets_what_is_measured_and_never_what_is_true() {
    // Every sensor shows so much too little that it cannot be mistaken for the truth.
    const OFFSET: f64 = -5.0;
    let mut library = all_on_bacnet();
    for equipment in library.values_mut() {
        let equipment = Arc::make_mut(equipment);
        for sensor in &mut equipment.sensors {
            sensor.accuracy.offset = OFFSET.min(-2.0 * sensor.accuracy.rounding);
        }
        for actuator in &mut equipment.actuators {
            if let MovedBy::Motor(motor) = &mut actuator.by
                && let Some(sensor) = &mut motor.position_sensor
            {
                sensor.offset = OFFSET;
            }
        }
    }
    let served = Served::after(20 * MINUTE, Mode::Paused, &library);
    let client = served.client();
    client.search();

    // All but the four that the unit reports itself, and what is only commanded.
    for (device, with_a_true_value) in [(UNIT, 11), (ROOM_UNIT, 2)] {
        let list = served.list(device, "bacnet-ip");
        let objects: Vec<_> = list.points.iter().map(object).collect();
        let read = client.read_all(number(list), &objects, &[P::PRESENT_VALUE]);
        let mut count = 0;
        for (address, read) in list.points.iter().zip(read) {
            let id = point(device, address.point.as_str());
            let values = served.look(move |points| points.values(&id));
            let values = values.expect("a point");
            let expected = values.measured.or(values.commanded).expect("a value");
            assert_eq!(read, [sent(expected)], "{}", address.point);
            if let Some(true_value) = values.true_value {
                assert_ne!(read, [sent(true_value)], "{}", address.point);
                count += 1;
            }
        }
        assert_eq!(count, with_a_true_value, "{device}");
    }
}

/// The same building always runs the same way, so a second one tells what every step should
/// look like.
#[test]
fn all_values_in_an_answer_are_from_one_step() {
    const SPEED: f64 = 60.0;
    const TIME: Duration = Duration::from_secs(3);
    let library = all_on_bacnet();
    let served = Served::after(
        Duration::ZERO,
        Mode::Fast(Speed::new(SPEED).expect("a speed")),
        &library,
    );
    let list = served.list(UNIT, "bacnet-ip").clone();
    let clients = [served.client(), served.client()];
    let answers = thread::scope(|scope| {
        let clients = clients.map(|client| {
            let list = &list;
            scope.spawn(move || {
                client.search();
                let objects: Vec<_> = list.points.iter().map(object).collect();
                // Too long for one packet, so that it comes in parts.
                let properties = [P::PRESENT_VALUE, P::OBJECT_NAME, P::UNITS, P::STATUS_FLAGS];
                let analog = objects.iter().copied();
                let analog = analog.filter(|it| it.object_type() == ObjectType::ANALOG_INPUT);
                let analog: Vec<_> = analog.collect();
                let end = real_time() + TIME;
                let mut answers: Vec<Vec<PropertyValue>> = Vec::new();
                while real_time() < end {
                    let read = client.read_all(number(list), &analog, &properties);
                    answers.push(read.into_iter().map(|mut it| it.remove(0)).collect());
                }
                answers
            })
        });
        clients.map(|it| it.join().expect("the client works"))
    });

    let mut twin = start(&library);
    twin.control().set_mode(Mode::Batch);
    let mut steps: Vec<Vec<PropertyValue>> = Vec::new();
    let last = served.control.status().now.step();
    let names = list.points.iter();
    let names = names.filter(|it| object(it).object_type() == ObjectType::ANALOG_INPUT);
    let names: Vec<_> = names.map(|it| point(UNIT, it.point.as_str())).collect();
    for step in 0..=last {
        twin.run_until(step);
        let points = twin.simulated().points();
        let measured = names.iter().map(|id| {
            let values = points.values(id).expect("a point");
            sent(values.measured.expect("a measured value"))
        });
        steps.push(measured.collect());
    }
    for answers in answers {
        assert!(answers.len() > 20, "only {} answers", answers.len());
        let mut at = 0;
        for answer in answers {
            let later = steps[at..].iter().position(|it| *it == answer);
            at += later.unwrap_or_else(|| panic!("{answer:?} is not from one step after {at}"));
        }
        assert!(at > 20, "only came to step {at}");
    }
}

#[test]
fn a_write_is_in_the_activity_list_with_the_address_of_the_client() {
    let served = Served::paused();
    let client = served.client();
    client.search();
    let list = served.list(UNIT, "bacnet-ip");
    let setpoint = object_of(list, "supply-air-setpoint");
    let before = served.activity().len();

    // 21.3 is not a round number in 32 bits.
    let written = PropertyValue::Real(21.3);
    let outcome = client.write(number(list), setpoint, P::PRESENT_VALUE, &written);
    outcome.expect("it is written");
    // It is done when the answer comes.
    let read = client.read(number(list), setpoint, P::PRESENT_VALUE);
    assert_eq!(read.ok(), Some(written));

    let new = served.activity().split_off(before);
    let expected = What::Point {
        point: point(UNIT, "supply-air-setpoint"),
        change: Change::Write,
        old: Value::Number(24.0),
        new: Value::Number(21.3),
    };
    assert_eq!(new.len(), 1, "{new:?}");
    assert_eq!(new[0].what, expected);
    let mac = client.bacnet.local_mac().to_vec();
    let address = Ipv4Addr::new(mac[0], mac[1], mac[2], mac[3]);
    let port = u16::from_be_bytes([mac[4], mac[5]]);
    assert_eq!(new[0].who, Sender::Address((address, port).into()));

    // A switch, which the other protocol sees too.
    let auto = object_of(list, "auto");
    let off = PropertyValue::Enumerated(0);
    let outcome = client.write(number(list), auto, P::PRESENT_VALUE, &off);
    outcome.expect("it is written");
    let commanded = served.look(|points| points.values(&point(UNIT, "auto")));
    let commanded = commanded.expect("a switch").commanded;
    assert_eq!(commanded, Some(Value::Switch(false)));
}

#[test]
fn impossible_writes_are_refused_and_change_nothing() {
    let served = Served::paused();
    let client = served.client();
    client.search();
    let list = served.list(UNIT, "bacnet-ip");
    let device = number(list);
    let itself = ObjectIdentifier::new(ObjectType::DEVICE, device).expect("a device");
    let before = served.activity().len();
    let setpoint = object_of(list, "supply-air-setpoint");
    let real = PropertyValue::Real;
    for (object, property, value, code) in [
        // Outside 10 to 40 °C.
        (
            setpoint,
            P::PRESENT_VALUE,
            real(9.9),
            ErrorCode::VALUE_OUT_OF_RANGE,
        ),
        (
            setpoint,
            P::PRESENT_VALUE,
            real(f32::NAN),
            ErrorCode::VALUE_OUT_OF_RANGE,
        ),
        (
            object_of(list, "auto"),
            P::PRESENT_VALUE,
            PropertyValue::Enumerated(2),
            ErrorCode::VALUE_OUT_OF_RANGE,
        ),
        (
            object_of(list, "supply-air"),
            P::PRESENT_VALUE,
            real(20.0),
            ErrorCode::WRITE_ACCESS_DENIED,
        ),
        (
            setpoint,
            P::OBJECT_NAME,
            text("mine"),
            ErrorCode::WRITE_ACCESS_DENIED,
        ),
        // Nobody may give the device another name.
        (
            itself,
            P::OBJECT_NAME,
            text("mine"),
            ErrorCode::SERVICE_REQUEST_DENIED,
        ),
    ] {
        let outcome = client.write(device, object, property, &value);
        assert_eq!(error_code(outcome), code, "{object:?} {property} {value:?}");
    }
    // Nor take a point away.
    let station = client.station(device);
    let deleted = client.bacnet.delete_object(&station, setpoint);
    let deleted = client.runtime.block_on(deleted);
    assert_eq!(error_code(deleted), ErrorCode::SERVICE_REQUEST_DENIED);
    assert_eq!(served.activity().len(), before);
    let read = client.read(device, setpoint, P::PRESENT_VALUE);
    assert_eq!(read.ok(), Some(real(24.0)));
}

#[test]
fn an_actuator_in_hand_is_overridden() {
    let served = Served::paused();
    let client = served.client();
    client.search();
    let list = served.list(UNIT, "bacnet-ip");
    let valve = object_of(list, "heating-valve");
    let flags = || {
        let read = client.read(number(list), valve, P::STATUS_FLAGS);
        match read {
            Ok(PropertyValue::BitString { data, .. }) => data,
            other => panic!("{other:?}"),
        }
    };
    // In alarm, fault, overridden and out of service, from the first bit.
    assert_eq!(flags(), [0]);
    served.change(Command::SetHand {
        point: point(UNIT, "heating-valve"),
        value: Value::Number(30.0),
    });
    assert_eq!(flags(), [0b0010_0000]);
}

/// No built-in type has a choice between states, or a unit that BACnet does not know.
#[test]
fn a_choice_between_states_is_a_multi_state_object() {
    let states = ["Off", "Auto", "Boost"].map(str::to_owned).to_vec();
    let mode = ValueKind::Number {
        unit: String::new(),
        min: 1.0,
        max: 3.0,
        states,
    };
    let quantity = |value, unit: &str| {
        Given::Fixed(Quantity {
            value: Value::Number(value),
            unit: Some(unit.to_owned()),
            source: None,
        })
    };
    let id = |text: &str| text.to_owned().try_into().expect("an id");
    let mut library = all_on_bacnet();
    let room_unit = library.get_mut("room-unit").expect("a room unit");
    Arc::make_mut(room_unit).points.extend([
        Point::Setpoint {
            id: id("mode"),
            kind: mode.clone(),
            start: quantity(2.0, ""),
        },
        Point::Status {
            id: id("mode-now"),
            kind: mode,
        },
        Point::Status {
            id: id("smell"),
            kind: ValueKind::number("olf", 0.0, 9.0),
        },
    ]);
    let served = Served::after(MINUTE, Mode::Paused, &library);
    let client = served.client();
    client.search();
    let list = served.list(ROOM_UNIT, "bacnet-ip");
    let read = |name, property| {
        let object = object_of(list, name);
        client.read(number(list), object, property)
    };
    let unsigned = |value| Some(PropertyValue::Unsigned(value));

    assert_eq!(
        object_of(list, "mode").object_type(),
        ObjectType::MULTI_STATE_VALUE
    );
    assert_eq!(
        object_of(list, "mode-now").object_type(),
        ObjectType::MULTI_STATE_INPUT
    );
    assert_eq!(read("mode", P::PRESENT_VALUE).ok(), unsigned(2));
    assert_eq!(read("mode-now", P::PRESENT_VALUE).ok(), unsigned(1));
    assert_eq!(read("mode", P::NUMBER_OF_STATES).ok(), unsigned(3));
    let station = client.station(number(list));
    let texts = client
        .bacnet
        .read_property(&station, object_of(list, "mode"), P::STATE_TEXT, None);
    let texts = client.runtime.block_on(texts).expect("an answer");
    assert_eq!(
        values(&texts.property_value),
        ["Off", "Auto", "Boost"].map(text)
    );

    let write = |value| {
        let value = PropertyValue::Unsigned(value);
        client.write(
            number(list),
            object_of(list, "mode"),
            P::PRESENT_VALUE,
            &value,
        )
    };
    write(3).expect("it is written");
    assert_eq!(read("mode", P::PRESENT_VALUE).ok(), unsigned(3));
    for wrong in [0, 4] {
        assert_eq!(error_code(write(wrong)), ErrorCode::VALUE_OUT_OF_RANGE);
    }

    // The same number is in the register.
    let mut modbus = served.list(ROOM_UNIT, "modbus-tcp").points.iter();
    let mode = modbus.find(|it| it.point.as_str() == "mode");
    let mode = mode.expect("a register");
    assert!(matches!(mode.place, Place::Register { scale: 1.0, .. }));
    assert_eq!(mode.states, ["Off", "Auto", "Boost"]);

    let none = PropertyValue::Enumerated(EngineeringUnits::NO_UNITS.to_raw());
    assert_eq!(read("smell", P::UNITS).ok(), Some(none));
    assert_eq!(read("smell", P::DESCRIPTION).ok(), Some(text("In olf")));
}

fn another_room_unit() -> Command {
    let equipment = json!({
        "id": "room-unit-2",
        "name": "Another room unit",
        "type": "room-unit",
        "room": "room-1",
        "position": { "x_m": 3, "y_m": 0.1, "z_m": 1.5 },
        "settings": { "setpoint": { "value": 20, "unit": "°C" } },
    });
    Command::Edit(Edit::Add {
        equipment: serde_json::from_value(equipment).expect("equipment"),
        connections: vec![],
    })
}

#[test]
fn a_device_that_comes_gets_the_next_number_and_one_that_goes_is_silent() {
    // As in the design, so that the air handling unit is not on BACnet.
    let served = Served::after(MINUTE, Mode::Paused, &library());
    let client = served.client();
    let (room_unit, other) = (FIRST_DEVICE + 1, FIRST_DEVICE + 2);
    assert_eq!(client.search(), [room_unit].into());
    let wait_for = |expected: &[u32]| {
        let end = real_time() + PATIENCE;
        loop {
            let lists = served.book.now();
            let numbers: Vec<_> = lists.iter().filter_map(|it| it.device_number).collect();
            if numbers == expected {
                return;
            }
            assert!(real_time() < end, "{numbers:?}, not {expected:?}");
            thread::sleep(Duration::from_millis(5));
        }
    };

    served.change(another_room_unit());
    wait_for(&[room_unit, other]);
    assert_eq!(client.search(), [room_unit, other].into());
    let setpoint = ObjectIdentifier::new(ObjectType::ANALOG_VALUE, 1).expect("an object");
    let read = client.read(other, setpoint, P::PRESENT_VALUE);
    assert_eq!(read.ok(), Some(PropertyValue::Real(20.0)));

    let equipment = ROOM_UNIT.to_owned().try_into().expect("an id");
    served.change(Command::Edit(Edit::Remove { equipment }));
    wait_for(&[other]);
    assert_eq!(client.search(), [other].into());
    let read = client.read(room_unit, setpoint, P::PRESENT_VALUE);
    assert!(has_no_answer(read));
    let value = PropertyValue::Real(22.0);
    let written = client.write(room_unit, setpoint, P::PRESENT_VALUE, &value);
    assert!(has_no_answer(written));

    served.change(Command::Undo);
    wait_for(&[room_unit, other]);
    assert_eq!(client.search(), [room_unit, other].into());
}

// The program.

/// `bsim-core serve`, as the app starts it.
struct Serve(Child);

impl Serve {
    fn start(options: &[&str]) -> Self {
        let mut child = process::Command::new(env!("CARGO_BIN_EXE_bsim-core"))
            .arg("serve")
            .arg(one_room())
            .args(["--modbus-port", "0"])
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("bsim-core should start");
        let stdin = child.stdin.as_mut().expect("standard input");
        writeln!(stdin, "a-key-for-tests-with-40-characters-in-it").expect("the key");
        Self(child)
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        // It has usually ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Addresses of this computer where a server on all addresses would be reached.
fn other_addresses() -> Vec<IpAddr> {
    let mut others: Vec<IpAddr> = Vec::new();
    // macOS has only one of the 127 addresses.
    let other = IpAddr::from(Ipv4Addr::new(127, 0, 0, 2));
    if TcpListener::bind((other, 0)).is_ok() {
        others.push(other);
    }
    // The address on the local network, if there is one. This sends nothing: it only asks
    // which address would be used to reach the other one.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("a socket");
    if socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).is_ok() {
        others.push(socket.local_addr().expect("an address").ip());
    }
    others
}

#[test]
fn by_default_it_answers_only_on_this_computer() {
    let mut serve = Serve::start(&["--bacnet-port", "0"]);
    let stdout = serve.0.stdout.as_mut().expect("standard output");
    let mut lines = BufReader::new(stdout).lines().map(|it| it.expect("a line"));
    let line = lines.find(|it| it.contains(" bacnet-ip ")).expect("a line");
    let address = line.strip_prefix("room-unit-1 bacnet-ip 127.0.0.1:");
    let address = address.and_then(|it| it.strip_suffix(" device 1002"));
    let port: u16 = address.expect(&line).parse().expect("a port");

    // Asks the router to register a foreign device, which it answers directly. Any BACnet
    // program begins with that. The first four bytes are for BACnet/IP: its type, what is asked
    // for and the length. The last two are the seconds that it is for.
    let register = [0x81, 0x05, 0, 6, 0, 60];
    let registers = |from: IpAddr, to: IpAddr| {
        let socket = UdpSocket::bind((from, 0)).expect("a socket");
        socket.set_read_timeout(Some(SILENCE)).expect("a time");
        let mut answer = [0; 100];
        let sent = socket.send_to(&register, SocketAddr::from((to, port)));
        let is_answered = sent.is_ok() && socket.recv_from(&mut answer).is_ok();
        // A result with the code 0.
        is_answered.then(|| answer[..6] == [0x81, 0, 0, 6, 0, 0])
    };
    let here = IpAddr::from(Ipv4Addr::LOCALHOST);
    assert_eq!(registers(here, here), Some(true));
    let others = other_addresses();
    assert!(!others.is_empty(), "this computer has only 127.0.0.1");
    for other in others {
        assert_eq!(registers(other, other), None, "{port} is open on {other}");
        // A server on all addresses would have taken this one too.
        #[cfg(windows)]
        UdpSocket::bind((other, port)).expect("nobody listens there");
    }
}

#[test]
fn a_busy_port_gives_a_clear_message() {
    let busy = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
    let port = busy.local_addr().expect("an address").port();
    let mut serve = Serve::start(&["--bacnet-port", &port.to_string()]);
    let mut message = String::new();
    let stderr = serve.0.stderr.as_mut().expect("standard error");
    // To the end, which comes when the program has ended.
    stderr.read_to_string(&mut message).expect("a message");
    assert!(!serve.0.wait().expect("a status").success());
    let expected =
        format!("cannot serve the BACnet devices: another program already uses 127.0.0.1:{port}");
    assert!(message.starts_with(&expected), "{message}");
    assert!(message.contains("--bacnet-port"), "{message}");
}

fn addresses(options: &[&str]) -> String {
    let output = process::Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("addresses")
        .arg(one_room())
        .args(options)
        .output()
        .expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

#[test]
fn addresses_lists_the_numbers_of_devices_and_objects() {
    let csv = addresses(&[]);
    // Those for Modbus TCP come first.
    let mut lines = csv.lines().filter(|it| it.contains(",bacnet-ip,"));
    let first = "room-unit-1,Room unit,bacnet-ip,127.0.0.1,47808,room-temperature,read,\
                 ,,,,number,,°C,0,50,1002,analog-input,1,";
    assert_eq!(lines.next(), Some(first));
    assert_eq!(lines.count(), 3);

    let json = addresses(&["--format", "json", "--bacnet-port", "50000"]);
    let lists: Json = serde_json::from_str(&json).expect("JSON");
    let list = &lists[2];
    assert_eq!(list["port"], 50000);
    assert_eq!(list["device_number"], 1002);
    let setpoint = json!({
        "point": "setpoint", "access": "read-write", "object_type": "analog-value",
        "instance": 1, "kind": "number", "unit": "°C", "min": 5.0, "max": 35.0,
    });
    assert_eq!(list["points"][1], setpoint);

    // The files for a BMS project lie apart from those that it does not know.
    let folder = tempfile::tempdir().expect("a folder");
    let out = folder.path().join("addresses");
    addresses(&["--out", out.to_str().expect("a path")]);
    let file = std::fs::read_to_string(out.join("bacnet-ip/room-unit-1.json"));
    let file: Json = serde_json::from_str(&file.expect("a file")).expect("JSON");
    assert_eq!(file["device_number"], 1002);
    assert!(out.join("room-unit-1.json").exists());
}

#[test]
fn a_choice_needs_a_number_for_each_state() {
    let types = Path::new(env!("CARGO_MANIFEST_DIR")).join("../equipment");
    let text = std::fs::read_to_string(types.join("room-unit/equipment.json"));
    let mut equipment: Json = serde_json::from_str(&text.expect("a file")).expect("JSON");
    let folder = tempfile::tempdir().expect("a folder");
    let own = folder.path().join("own-unit");
    std::fs::create_dir(&own).expect("a folder");
    let mut problems_with = |max: u32| {
        let kind = json!({ "number": {
            "unit": "", "min": 1, "max": max, "states": ["Off", "Auto", "Boost"],
        }});
        let points = equipment["points"].as_array_mut().expect("a list");
        points.truncate(4);
        points.push(json!({ "status": { "id": "mode", "kind": kind } }));
        std::fs::write(own.join("equipment.json"), equipment.to_string()).expect("a file");
        let problems = bsim_core::equipment::load(&own).err().unwrap_or_default();
        let problems = problems.iter().map(ToString::to_string);
        problems.collect::<Vec<_>>()
    };
    assert!(problems_with(3).is_empty());
    let problems = problems_with(4);
    assert_eq!(problems.len(), 1, "{problems:?}");
    let expected = "points[4].status.kind.number.states has 3 states, so min must be 1 and max";
    assert!(
        problems[0].replace(": ", " ").contains(expected),
        "{problems:?}"
    );
}
