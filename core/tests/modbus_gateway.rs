//! `buildings/modbus-gateway`: 40 room units behind one Modbus gateway, seen by Modbus clients.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bsim_core::clock::{Control, Mode, Speed, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::commands::Edit;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, Problem, file};
use bsim_core::points::PointId;
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{AddressBook, AddressList, Servers};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio_modbus::client::sync::{Context, Reader, Writer, tcp};
use tokio_modbus::slave::{Slave, SlaveContext};
use tokio_modbus::{ExceptionCode, ProtocolError};

#[expect(clippy::disallowed_methods, reason = "the servers run in real time")]
fn now() -> Instant {
    Instant::now()
}

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);

const COUNT: u8 = 40;
const GATEWAY: &str = "gateway-1";
/// Of the gateway, and of room unit 1. No other device is behind either of them.
const GATEWAY_BREAKER: &str = "breaker-1";
const UNIT_1_BREAKER: &str = "breaker-2";

/// What the gateway says when the device does not answer.
const NO_ANSWER: ExceptionCode = ExceptionCode::GatewayTargetDevice;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/modbus-gateway")
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

/// The building after a change of its `equipment.json`.
fn changed(change: impl FnOnce(&mut Vec<Json>)) -> Result<Building, Vec<Problem>> {
    let copy = TempDir::new().expect("a temporary folder");
    for name in ["building", "rooms", "constructions", "connections"] {
        let name = format!("{name}.json");
        fs::copy(folder().join(&name), copy.path().join(&name)).expect("a copy");
    }
    let text = fs::read_to_string(folder().join("equipment.json")).expect("a file");
    let mut json: Json = serde_json::from_str(&text).expect("JSON");
    change(json["equipment"].as_array_mut().expect("a list"));
    fs::write(copy.path().join("equipment.json"), json.to_string()).expect("a file");
    file::load(copy.path(), &library())
}

/// The gateway in the list of a building.
fn gateway(equipment: &mut [Json]) -> &mut Json {
    let mut all = equipment.iter_mut();
    all.find(|it| it["id"] == GATEWAY).expect("the gateway")
}

/// A building that is served. It ends when this is dropped.
struct Served {
    control: Control<Request>,
    book: AddressBook,
    clock: Option<JoinHandle<()>>,
}

impl Served {
    fn at(speed: f64) -> Self {
        let building = file::load(&folder(), &library()).expect("it should be valid");
        let mut clock = Simulation::start(building);
        let control = clock.control();
        control.set_mode(Mode::Batch);
        clock.run_until(steps_in(Duration::from_secs(60)));
        control.set_mode(Mode::Fast(Speed::new(speed).expect("a speed")));
        let modbus = Modbus::new(0);
        let servers = Servers::start(&[&modbus], clock.simulated(), control.clone());
        let servers = servers.expect("the servers should start");
        let book = servers.address_book();
        let clock = thread::spawn(move || {
            clock.run();
            drop(servers);
        });
        Self {
            control,
            book,
            clock: Some(clock),
        }
    }

    fn list(&self, device: &str) -> Option<AddressList> {
        let lists = self.book.now();
        lists
            .iter()
            .find(|it| it.device.as_str() == device)
            .cloned()
    }

    fn client(&self) -> Client {
        let list = self.list("room-unit-1").expect("an address");
        Client::connect((list.host, list.port).into())
    }

    fn command(&self, command: Command) {
        let (answer, answered) = channel();
        let answer = Box::new(move |outcome| drop(answer.send(outcome)));
        self.control.send(Request::Change(command, answer));
        let outcome = answered.recv_timeout(PATIENCE).expect("an answer");
        assert_eq!(outcome, Ok(()));
    }

    fn switch(&self, breaker: &str, on: bool) {
        self.command(Command::ChangePhysically {
            point: PointId::new(id("floor-board-1"), id(breaker)),
            value: Value::Switch(on),
        });
    }

    fn set_request_time(&self, ms: f64) {
        self.command(Command::Edit(Edit::ChangeSetting {
            equipment: id(GATEWAY),
            setting: id("request-time"),
            value: Value::Number(ms),
        }));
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

/// One connection to the gateway.
struct Client(Context);

/// What was read, the exception that came in its place, or nothing at all.
#[derive(Debug, PartialEq)]
enum Heard {
    Registers(Vec<u16>),
    Exception(ExceptionCode),
    Silence,
}

impl From<Result<Result<Vec<u16>, ExceptionCode>, tokio_modbus::Error>> for Heard {
    fn from(answer: Result<Result<Vec<u16>, ExceptionCode>, tokio_modbus::Error>) -> Self {
        match answer {
            Ok(Ok(registers)) => Self::Registers(registers),
            Ok(Err(code)) => Self::Exception(code),
            Err(tokio_modbus::Error::Transport(_)) => Self::Silence,
            // Such as the unit number of another device.
            Err(tokio_modbus::Error::Protocol(error @ ProtocolError::HeaderMismatch { .. }))
            | Err(tokio_modbus::Error::Protocol(error)) => panic!("{error}"),
        }
    }
}

impl Client {
    fn connect(address: SocketAddr) -> Self {
        let mut client = tcp::connect_with_timeout(address, Some(PATIENCE)).expect("a connection");
        client.set_timeout(Some(PATIENCE));
        Self(client)
    }

    fn setpoint(&mut self, unit: u8) -> Heard {
        self.0.set_slave(Slave(unit));
        self.0.read_holding_registers(0, 1).into()
    }

    fn input(&mut self, unit: u8, first: u16, count: u16) -> Heard {
        self.0.set_slave(Slave(unit));
        self.0.read_input_registers(first, count).into()
    }

    fn write(&mut self, unit: u8, setpoint: u16) -> Heard {
        self.0.set_slave(Slave(unit));
        let written = self.0.write_single_register(0, setpoint);
        written.map(|it| it.map(|()| vec![setpoint])).into()
    }
}

/// Asks again until this is so. Something that lost its power needs a while to start.
fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = now();
    while !is_so() {
        assert!(begun.elapsed() < PATIENCE, "this never happened: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn each_device_is_read_and_written_by_its_unit_number() {
    let served = Served::at(60.0);
    let port = served.list("room-unit-1").expect("a list").port;
    for unit in 1..=COUNT {
        let list = served.list(&format!("room-unit-{unit}")).expect("a list");
        assert_eq!((list.port, list.unit_number), (port, Some(unit)));
        assert_eq!(list.gateway, Some(id(GATEWAY)));
    }
    // The gateway has no points, and what is not behind it has a port of its own.
    assert_eq!(served.list(GATEWAY), None);
    let board = served.list("floor-board-1").expect("a list");
    assert_ne!(board.port, port);
    assert_eq!((board.unit_number, board.gateway), (None, None));

    let mut client = served.client();
    for unit in 1..=COUNT {
        assert_eq!(client.setpoint(unit), Heard::Registers(vec![210]), "{unit}");
        let written = 180 + u16::from(unit);
        assert_eq!(client.write(unit, written), Heard::Registers(vec![written]));
    }
    // Each has its own, so no write went to another one.
    for unit in 1..=COUNT {
        let expected = Heard::Registers(vec![180 + u16::from(unit)]);
        assert_eq!(client.setpoint(unit), expected, "{unit}");
        let Heard::Registers(input) = client.input(unit, 0, 3) else {
            panic!("no answer from {unit}");
        };
        assert!((150..=250).contains(&input[0]), "{input:?} at {unit}");
    }
}

#[test]
fn a_device_without_power_gives_an_exception_for_its_unit_only() {
    let served = Served::at(60.0);
    let mut client = served.client();
    served.switch(UNIT_1_BREAKER, false);
    wait_until("unit 1 is off", || {
        client.setpoint(1) == Heard::Exception(NO_ANSWER)
    });
    assert_eq!(client.write(1, 200), Heard::Exception(NO_ANSWER));
    // One that is off does not say either that a request is wrong.
    assert_eq!(client.input(1, 1000, 1), Heard::Exception(NO_ANSWER));
    assert_eq!(client.write(1, 9999), Heard::Exception(NO_ANSWER));
    for unit in 2..=COUNT {
        assert_eq!(client.setpoint(unit), Heard::Registers(vec![210]), "{unit}");
    }
    served.switch(UNIT_1_BREAKER, true);
    wait_until("unit 1 is back", || {
        client.setpoint(1) == Heard::Registers(vec![210])
    });
}

#[test]
fn without_power_to_the_gateway_all_devices_are_silent() {
    let served = Served::at(60.0);
    served.switch(GATEWAY_BREAKER, false);
    wait_until("the gateway is off", || {
        served.client().setpoint(1) == Heard::Silence
    });
    for unit in 1..=COUNT {
        assert_eq!(served.client().setpoint(unit), Heard::Silence, "{unit}");
        assert_eq!(served.client().write(unit, 200), Heard::Silence, "{unit}");
    }
    // Also for a number that nobody has.
    assert_eq!(served.client().setpoint(99), Heard::Silence);

    served.switch(GATEWAY_BREAKER, true);
    wait_until("the gateway is back", || {
        served.client().setpoint(1) == Heard::Registers(vec![210])
    });
    let mut client = served.client();
    for unit in 1..=COUNT {
        assert_eq!(client.setpoint(unit), Heard::Registers(vec![210]), "{unit}");
    }
}

#[test]
fn a_unit_number_that_nobody_has_gives_an_exception() {
    let served = Served::at(60.0);
    let mut client = served.client();
    for unit in [0, COUNT + 1, 247, 255] {
        assert_eq!(client.setpoint(unit), Heard::Exception(NO_ANSWER), "{unit}");
        let written = client.write(unit, 200);
        assert_eq!(written, Heard::Exception(NO_ANSWER), "{unit}");
    }
    // A device that is there says itself what is wrong, on the same connection.
    let wrong_address = Heard::Exception(ExceptionCode::IllegalDataAddress);
    assert_eq!(client.input(2, 1000, 1), wrong_address);
    let wrong_value = Heard::Exception(ExceptionCode::IllegalDataValue);
    assert_eq!(client.write(2, 9999), wrong_value);
    assert_eq!(client.setpoint(2), Heard::Registers(vec![210]));
}

/// How long four clients at once need for five requests each, all to other devices.
fn time_for_twenty(served: &Served) -> Duration {
    let mut clients: Vec<_> = (0..4).map(|_| served.client()).collect();
    let begun = now();
    thread::scope(|scope| {
        for (first, client) in (1..).step_by(5).zip(&mut clients) {
            scope.spawn(move || {
                for unit in first..first + 5 {
                    assert_eq!(client.setpoint(unit), Heard::Registers(vec![210]));
                }
            });
        }
    });
    begun.elapsed()
}

#[test]
fn requests_wait_in_turn_for_as_long_as_is_set() {
    let served = Served::at(1.0);
    served.set_request_time(100.0);
    // A client gets its answer when the line is free again. A timer that was late makes the next
    // request shorter, but only the last one can still be early by that.
    let twenty = Duration::from_millis(20 * 100);
    let slack = Duration::from_millis(50);
    wait_until("the new time counts", || {
        let begun = now();
        served.client().setpoint(1);
        begun.elapsed() > slack
    });
    let slow = time_for_twenty(&served);
    assert!(slow > twenty - slack, "{slow:?}");
    assert!(slow < 2 * twenty, "{slow:?}");

    // The line is part of the building, and that runs ten times as fast now.
    let fast = Speed::new(10.0).expect("a speed");
    served.control.set_mode(Mode::Fast(fast));
    let faster = time_for_twenty(&served);
    assert!(faster > twenty / 10 - slack, "{faster:?}");
    assert!(faster < slow / 2, "{faster:?}, not {slow:?}");
}

#[test]
fn a_device_that_is_removed_leaves_its_unit_number_until_that_is_undone() {
    let served = Served::at(60.0);
    let mut client = served.client();
    let address = served.list("room-unit-7").expect("a list");
    served.command(Command::Edit(Edit::Remove {
        equipment: id("room-unit-7"),
    }));
    wait_until("it is gone", || served.list("room-unit-7").is_none());
    assert_eq!(client.setpoint(7), Heard::Exception(NO_ANSWER));
    assert_eq!(client.setpoint(8), Heard::Registers(vec![210]));
    served.command(Command::Undo);
    wait_until("it is back", || {
        served.list("room-unit-7") == Some(address.clone())
    });
    wait_until("it answers", || {
        client.setpoint(7) == Heard::Registers(vec![210])
    });
}

#[test]
fn without_the_gateway_its_devices_have_ports_of_their_own_until_that_is_undone() {
    let served = Served::at(60.0);
    let shared = served.list("room-unit-1").expect("a list");
    served.command(Command::Edit(Edit::Remove {
        equipment: id(GATEWAY),
    }));
    let ports = || {
        let lists = (1..=COUNT).filter_map(|it| served.list(&format!("room-unit-{it}")));
        let own = lists.filter(|it| it.unit_number.is_none());
        let ports: std::collections::BTreeSet<_> = own.map(|it| it.port).collect();
        ports.len()
    };
    wait_until("each has a port", || ports() == usize::from(COUNT));
    let alone = served.client().setpoint(1);
    assert_eq!(alone, Heard::Registers(vec![210]));
    served.command(Command::Undo);
    wait_until("they share one again", || {
        served.list("room-unit-1") == Some(shared.clone())
    });
    wait_until("they answer there", || {
        served.client().setpoint(40) == Heard::Registers(vec![210])
    });
}

/// The problem that keeps the building with these devices behind the gateway from loading.
#[track_caller]
fn refused(change: impl FnOnce(&mut Vec<Json>)) -> (String, String) {
    let mut problems = changed(change).expect_err("it should be refused");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    let problem = problems.remove(0);
    assert_eq!(problem.file, "equipment.json");
    (problem.field, problem.message)
}

#[test]
fn two_devices_with_the_same_unit_number_are_refused() {
    let (field, message) = refused(|it| gateway(it)["devices"][4]["unit_number"] = json!(3));
    assert_eq!(field, "equipment[2].devices[4].unit_number");
    assert_eq!(message, "\"room-unit-3\" has the unit number 3 already");
}

#[test]
fn a_list_of_devices_that_makes_no_sense_is_refused() {
    let first = "equipment[2].devices[0]";
    let device = |id: &'static str| {
        move |it: &mut Vec<Json>| gateway(it)["devices"][0]["device"] = json!(id)
    };
    for (id, expected) in [
        ("nobody", "there is no equipment"),
        (GATEWAY, "has no points"),
        ("electricity-supply-1", "has no points"),
    ] {
        let (field, message) = refused(device(id));
        assert_eq!(field, format!("{first}.device"), "{id}");
        assert!(message.contains(expected), "{message}");
    }
    let (_, message) = refused(device("room-unit-2"));
    assert!(message.contains("already behind"), "{message}");

    for number in [0, 248] {
        let (field, _) = refused(|it| {
            gateway(it)["devices"][0]["unit_number"] = json!(number);
        });
        assert_eq!(field, format!("{first}.unit_number"), "{number}");
    }
    let (field, message) = refused(|it| {
        let devices = gateway(it)["devices"].take();
        gateway(it)["devices"] = json!([]);
        it[1]["devices"] = devices;
    });
    assert_eq!(field, "equipment[1].devices");
    assert!(message.contains("only a Modbus gateway"), "{message}");
}

#[test]
fn the_unit_numbers_are_saved_with_the_building() {
    let building = changed(|it| gateway(it)["devices"][0]["unit_number"] = json!(100));
    let building = building.expect("it should be valid");
    let copy = TempDir::new().expect("a temporary folder");
    file::save(&building, copy.path()).expect("it should be saved");
    assert_eq!(file::load(copy.path(), &library()), Ok(building));
}
