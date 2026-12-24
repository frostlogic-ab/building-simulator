//! The BMS against a small Modbus device that is made here, from the bytes up,
//! so that a mistake in the library or in the core cannot hide.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime};

use bsim_bms::config::Project;
use bsim_bms::modbus_client::Poller;
use bsim_bms::points::{CannotDecide, Point, Quality, Value};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const INTERVAL: Duration = Duration::from_secs(10);
const TRIES: u32 = 3;

/// What a device was asked for, except by [`TestDevice::set`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    Input { first: u16, count: u16 },
    Holding { first: u16, count: u16 },
    Write { address: u16, register: u16 },
}

#[derive(Clone, Copy, PartialEq)]
enum Behaviour {
    Answers,
    /// It takes requests and never answers.
    Hangs,
    /// It closes the connection at every request.
    Closes,
    /// It answers one request on each connection, and closes the next time.
    ClosesWhenIdle,
    /// It does what it is asked to, but the answer to a write is lost.
    LosesAnswersToWrites,
    /// A write is lost before it is done.
    LosesWrites,
    /// It has no time to write.
    Busy,
}

struct State {
    behaviour: Behaviour,
    input: BTreeMap<u16, u16>,
    holding: BTreeMap<u16, u16>,
    /// Holding registers that accept a write and keep their value, as in Hand.
    stuck: BTreeSet<u16>,
    /// The largest value that can be written.
    largest: u16,
    connections: usize,
    asked: Vec<Asked>,
}

/// A Modbus TCP server on a port of its own.
struct TestDevice {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
}

impl TestDevice {
    fn start(input: &[(u16, u16)], holding: &[(u16, u16)]) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let address = listener.local_addr().expect("an address");
        let state = Arc::new(Mutex::new(State {
            behaviour: Behaviour::Answers,
            input: input.iter().copied().collect(),
            holding: holding.iter().copied().collect(),
            stuck: BTreeSet::new(),
            largest: u16::MAX,
            connections: 0,
            asked: Vec::new(),
        }));
        let shared = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = Arc::clone(&shared);
                state.lock().expect("the state").connections += 1;
                // An error means that the client is gone.
                thread::spawn(move || drop(serve(stream, &state)));
            }
        });
        Self { address, state }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the state")
    }

    fn behave(&self, behaviour: Behaviour) {
        self.state().behaviour = behaviour;
    }

    /// Changes a holding register as another client would.
    fn set(&self, address: u16, register: u16) {
        self.state().holding.insert(address, register);
    }

    fn holding(&self, address: u16) -> u16 {
        self.state().holding[&address]
    }

    /// What it was asked since the last time.
    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut self.state().asked)
    }

    /// What was written since the last time, as address and register.
    fn writes(&self) -> Vec<(u16, u16)> {
        let asked = self.asked().into_iter();
        let writes = asked.filter_map(|it| match it {
            Asked::Write { address, register } => Some((address, register)),
            _ => None,
        });
        writes.collect()
    }
}

fn serve(mut stream: TcpStream, state: &Mutex<State>) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let mut answered = 0;
    loop {
        // Transaction, protocol, length and unit, then function and two numbers.
        let mut request = [0; 12];
        stream.read_exact(&mut request)?;
        let number = |at: usize| u16::from_be_bytes([request[at], request[at + 1]]);
        let (function, first, second) = (request[7], number(8), number(10));

        let answer = {
            let mut state = state.lock().expect("the state");
            match state.behaviour {
                Behaviour::Hangs => continue,
                Behaviour::Closes => return Ok(()),
                Behaviour::ClosesWhenIdle if answered > 0 => return Ok(()),
                _ => {}
            }
            match state.answer(function, first, second) {
                Some(answer) => answer,
                None => continue,
            }
        };
        let answer = answer.unwrap_or_else(|exception| vec![function | 0x80, exception]);
        let mut message = request[..4].to_vec();
        let length = u16::try_from(1 + answer.len()).expect("a short answer");
        message.extend(length.to_be_bytes());
        message.push(request[6]);
        message.extend(answer);
        stream.write_all(&message)?;
        answered += 1;
    }
}

impl State {
    /// `None` when there is no answer. An error is the number of an exception.
    fn answer(&mut self, function: u8, first: u16, second: u16) -> Option<Result<Vec<u8>, u8>> {
        const ILLEGAL_ADDRESS: u8 = 2;
        const ILLEGAL_VALUE: u8 = 3;
        const BUSY: u8 = 6;

        let read = |table: &BTreeMap<u16, u16>| {
            let addresses = (0..second).map(|i| first + i);
            let registers: Option<Vec<_>> = addresses.map(|it| table.get(&it).copied()).collect();
            let bytes: Vec<_> = registers
                .ok_or(ILLEGAL_ADDRESS)?
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect();
            let count = u8::try_from(bytes.len()).map_err(|_| ILLEGAL_VALUE)?;
            Ok([vec![function, count], bytes].concat())
        };
        match function {
            3 => {
                let answer = read(&self.holding);
                let count = second;
                self.asked.push(Asked::Holding { first, count });
                Some(answer)
            }
            4 => {
                let answer = read(&self.input);
                let count = second;
                self.asked.push(Asked::Input { first, count });
                Some(answer)
            }
            6 => {
                self.asked.push(Asked::Write {
                    address: first,
                    register: second,
                });
                match self.behaviour {
                    Behaviour::LosesWrites => return None,
                    Behaviour::Busy => return Some(Err(BUSY)),
                    _ => {}
                }
                if second > self.largest {
                    return Some(Err(ILLEGAL_VALUE));
                }
                if !self.stuck.contains(&first) {
                    self.holding.insert(first, second);
                }
                if self.behaviour == Behaviour::LosesAnswersToWrites {
                    return None;
                }
                let bytes = [first.to_be_bytes(), second.to_be_bytes()].concat();
                Some(Ok([vec![function], bytes].concat()))
            }
            _ => panic!("the BMS should not use function {function}"),
        }
    }
}

fn number(id: &str, table: &str, address: u16, scale: f64, unit: &str) -> Json {
    let access = if table == "input" {
        "read"
    } else {
        "read-write"
    };
    json!({
        "point": id, "access": access, "table": table, "register": 30001,
        "address": address, "data_type": "int16", "kind": "number", "scale": scale,
        "unit": unit, "min": -50.0, "max": 100.0,
    })
}

fn switch(id: &str, table: &str, address: u16) -> Json {
    let mut point = number(id, table, address, 1.0, "");
    point["kind"] = json!("switch");
    point["unit"] = Json::Null;
    point["min"] = json!(0.0);
    point["max"] = json!(1.0);
    point
}

/// A project folder with these devices, which goes when it is dropped.
fn project(timeout_s: f64, devices: &[(&str, SocketAddr, Vec<Json>)]) -> TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let write = |file: &str, content: Json| {
        let path = folder.path().join(file);
        fs::write(path, content.to_string()).expect("a file");
    };
    let poll = json!({
        "interval_s": INTERVAL.as_secs(), "timeout_s": timeout_s, "tries": TRIES,
    });
    write(
        "project.json",
        json!({ "format_version": 1, "name": "Test", "poll": poll }),
    );
    fs::create_dir(folder.path().join("devices")).expect("a folder");
    for (id, address, points) in devices {
        let list = json!({
            "device": id, "name": format!("Device {id}"), "protocol": "modbus-tcp",
            "host": address.ip(), "port": address.port(), "points": points,
        });
        write(&format!("devices/{id}.json"), list);
    }
    folder
}

/// A BMS with a clock that only moves when the test says so.
struct Bms {
    poller: Poller,
    now: SystemTime,
}

impl Bms {
    /// It waits long enough for a device that answers, also on a busy computer.
    fn new(devices: &[(&str, SocketAddr, Vec<Json>)]) -> Self {
        Self::with_timeout(5.0, devices)
    }

    /// For devices that will not answer. They come back in time on any computer.
    fn impatient(devices: &[(&str, SocketAddr, Vec<Json>)]) -> Self {
        Self::with_timeout(0.7, devices)
    }

    fn with_timeout(timeout_s: f64, devices: &[(&str, SocketAddr, Vec<Json>)]) -> Self {
        let folder = project(timeout_s, devices);
        let project = Project::load(folder.path()).expect("a project");
        let now = SystemTime::UNIX_EPOCH;
        Self {
            poller: Poller::new(&project, now),
            now,
        }
    }

    async fn poll(&mut self) {
        self.now = self.poller.next();
        self.poller.poll(self.now).await;
    }

    fn decide(&mut self, point: &str, value: f64) {
        let points = self.poller.points_mut();
        let decided = points.decide("unit", point, Value::Number(value));
        decided.expect("a value that is possible");
    }

    fn quality(&self, device: &str) -> Quality {
        let device = self.poller.points().device(device);
        device.expect("a device").quality()
    }

    fn point(&self, device: &str, point: &str) -> &Point {
        let point = self.poller.points().point(device, point);
        point.expect("a point")
    }

    fn value(&self, point: &str) -> Option<Value> {
        self.point("unit", point).last().map(|it| it.value)
    }
}

/// One device with a setpoint of 21.0 °C in holding register 4.
fn with_setpoint() -> (TestDevice, Vec<Json>) {
    let device = TestDevice::start(&[], &[(4, 210)]);
    let points = vec![number("setpoint", "holding", 4, 0.1, "°C")];
    (device, points)
}

#[tokio::test]
async fn values_are_read_with_their_scale_time_and_quality() {
    let minus_12_5 = (-125_i16).cast_unsigned();
    let device = TestDevice::start(&[(0, minus_12_5), (1, 150), (2, 1), (3, 0)], &[(0, 213)]);
    let points = vec![
        number("outdoor", "input", 0, 0.1, "°C"),
        number("flow", "input", 1, 10.0, "l/s"),
        switch("running", "input", 2),
        switch("alarm", "input", 3),
        number("setpoint", "holding", 0, 0.1, "°C"),
    ];
    let mut bms = Bms::new(&[("unit", device.address, points)]);
    assert_eq!(bms.quality("unit"), Quality::NeverRead);
    assert_eq!(bms.point("unit", "flow").quality(), Quality::NeverRead);
    assert_eq!(bms.point("unit", "flow").to_string(), "never read");
    assert_eq!(bms.value("flow"), None);

    bms.poll().await;
    bms.poll().await;
    assert_eq!(bms.quality("unit"), Quality::Online);
    for (point, value, text) in [
        ("outdoor", Value::Number(-12.5), "-12.5 °C"),
        ("flow", Value::Number(1500.0), "1500 l/s"),
        ("running", Value::Switch(true), "on"),
        ("alarm", Value::Switch(false), "off"),
        ("setpoint", Value::Number(21.3), "21.3 °C"),
    ] {
        let point = bms.point("unit", point);
        let last = point.last().expect("a value");
        assert_eq!(last.value, value);
        assert_eq!(last.at, SystemTime::UNIX_EPOCH + INTERVAL);
        assert_eq!(point.quality(), Quality::Online);
        assert_eq!(point.to_string(), text);
    }
    // Reading alone never writes, and one connection is enough.
    assert_eq!(device.writes(), []);
    assert_eq!(device.state().connections, 1);
}

#[tokio::test]
async fn neighbouring_registers_are_read_with_one_request() {
    let all: Vec<_> = (0..200).map(|it| (it, it)).collect();
    let device = TestDevice::start(&all, &all);
    // In another order than that of the registers. 3 is not in the project.
    let points = [2, 0, 1, 4, 5].map(|it| number(&format!("i{it}"), "input", it, 1.0, "Pa"));
    let mut points = points.to_vec();
    // More than the 125 that fit in one answer.
    points.extend((10..140).map(|it| number(&format!("h{it}"), "holding", it, 1.0, "Pa")));
    let mut bms = Bms::new(&[("unit", device.address, points)]);

    bms.poll().await;
    let expected = [
        Asked::Input { first: 0, count: 3 },
        Asked::Input { first: 4, count: 2 },
        Asked::Holding {
            first: 10,
            count: 125,
        },
        Asked::Holding {
            first: 135,
            count: 5,
        },
    ];
    assert_eq!(device.asked(), expected);
    for (point, value) in [("i0", 0.0), ("i2", 2.0), ("i5", 5.0), ("h139", 139.0)] {
        assert_eq!(bms.value(point), Some(Value::Number(value)), "{point}");
    }
}

#[tokio::test]
async fn polls_are_whole_intervals_apart_in_the_time_of_the_bms() {
    let mut bms = Bms::new(&[]);
    let start = SystemTime::UNIX_EPOCH;
    assert_eq!(bms.poller.next(), start);
    bms.poller.poll(start).await;
    assert_eq!(bms.poller.next(), start + INTERVAL);
    // A poll that comes late does not move the next one.
    bms.poller
        .poll(start + INTERVAL + Duration::from_secs(3))
        .await;
    assert_eq!(bms.poller.next(), start + INTERVAL * 2);
    // Those that were missed are left out.
    bms.poller
        .poll(start + INTERVAL * 7 + Duration::from_secs(1))
        .await;
    assert_eq!(bms.poller.next(), start + INTERVAL * 8);
    // The clock was set back, so they count from there.
    let earlier = start + INTERVAL * 2 + Duration::from_secs(1);
    bms.poller.poll(earlier).await;
    assert_eq!(bms.poller.next(), earlier + INTERVAL);
}

#[tokio::test]
async fn a_device_that_stops_answering_goes_silent_and_comes_back() {
    let (hangs, points) = with_setpoint();
    let (closes, _) = with_setpoint();
    let (healthy, _) = with_setpoint();
    let mut bms = Bms::impatient(&[
        ("closes", closes.address, points.clone()),
        ("hangs", hangs.address, points.clone()),
        ("healthy", healthy.address, points),
    ]);
    bms.poll().await;
    let read_at = bms.now;

    hangs.behave(Behaviour::Hangs);
    closes.behave(Behaviour::Closes);
    for tries in 1..=TRIES + 1 {
        bms.poll().await;
        let expected = if tries < TRIES {
            Quality::Online
        } else {
            Quality::Silent
        };
        for device in ["hangs", "closes"] {
            assert_eq!(bms.quality(device), expected, "{device} after {tries}");
            let point = bms.point(device, "setpoint");
            assert_eq!(point.quality(), expected, "{device} after {tries}");
            // The last value is still known, and how old it is.
            let last = point.last().expect("a value");
            assert_eq!(last.value, Value::Number(21.0));
            assert_eq!(last.at, read_at);
        }
        // One that is silent does not hold up the others.
        assert_eq!(bms.quality("healthy"), Quality::Online);
        let last = bms.point("healthy", "setpoint").last();
        assert_eq!(last.expect("a value").at, bms.now);
    }
    let silent = bms.poller.points().device("hangs").expect("a device");
    assert_eq!(silent.to_string(), "silent (no answer within 0.7 s)");
    let silent = bms.point("hangs", "setpoint").to_string();
    assert_eq!(silent, "21.0 °C, silent");

    for device in [&hangs, &closes] {
        device.set(4, 225);
        device.behave(Behaviour::Answers);
    }
    bms.poll().await;
    for device in ["hangs", "closes"] {
        assert_eq!(bms.quality(device), Quality::Online);
        let point = bms.point(device, "setpoint");
        assert_eq!(point.to_string(), "22.5 °C");
        assert_eq!(point.last().expect("a value").at, bms.now);
    }
}

#[tokio::test]
async fn a_device_that_is_not_there_goes_silent_without_a_value() {
    // A port that was free a moment ago.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let address = listener.local_addr().expect("an address");
    drop(listener);
    let points = vec![number("setpoint", "holding", 4, 0.1, "°C")];
    let mut bms = Bms::impatient(&[("unit", address, points)]);
    for _ in 1..TRIES {
        bms.poll().await;
        assert_eq!(bms.quality("unit"), Quality::NeverRead);
    }
    bms.poll().await;
    assert_eq!(bms.quality("unit"), Quality::Silent);
    assert_eq!(bms.point("unit", "setpoint").quality(), Quality::Silent);
    assert_eq!(bms.value("setpoint"), None);
}

#[tokio::test]
async fn a_device_that_closes_idle_connections_stays_online() {
    let (device, points) = with_setpoint();
    device.behave(Behaviour::ClosesWhenIdle);
    let mut bms = Bms::new(&[("unit", device.address, points)]);
    for _ in 0..5 {
        bms.poll().await;
        let last = bms.point("unit", "setpoint").last();
        assert_eq!(last.expect("a value").at, bms.now);
    }
    let unit = bms.poller.points().device("unit").expect("a device");
    assert_eq!(unit.problem(), None);
}

#[tokio::test]
async fn a_wrong_address_only_costs_the_points_that_have_it() {
    let device = TestDevice::start(&[(0, 210)], &[]);
    let points = vec![
        number("room", "input", 0, 0.1, "°C"),
        number("wrong", "holding", 9, 0.1, "°C"),
    ];
    let mut bms = Bms::new(&[("unit", device.address, points)]);
    for _ in 0..TRIES {
        bms.poll().await;
    }
    assert_eq!(bms.quality("unit"), Quality::Online);
    assert_eq!(bms.point("unit", "room").quality(), Quality::Online);
    assert_eq!(bms.point("unit", "wrong").quality(), Quality::Silent);
    let unit = bms.poller.points().device("unit").expect("a device");
    let problem = unit.problem().expect("a problem");
    assert!(
        problem.starts_with("cannot read holding register 9: "),
        "{problem}"
    );
}

#[tokio::test]
async fn a_value_is_written_once_and_a_change_by_someone_else_stays() {
    let (device, points) = with_setpoint();
    let mut bms = Bms::new(&[("unit", device.address, points)]);
    bms.poll().await;
    assert_eq!(bms.point("unit", "setpoint").difference(), None);

    bms.decide("setpoint", 22.0);
    bms.poll().await;
    assert_eq!(device.writes(), [(4, 220)]);
    // It is read back in the same poll.
    assert_eq!(bms.value("setpoint"), Some(Value::Number(22.0)));
    assert_eq!(bms.point("unit", "setpoint").difference(), None);

    // Another client writes, and the BMS keeps deciding the same. The last one is
    // the same in the steps of the register.
    device.set(4, 235);
    for value in [22.0, 22.0, 22.04] {
        bms.decide("setpoint", value);
        bms.poll().await;
        assert_eq!(device.writes(), []);
        assert_eq!(device.holding(4), 235);
        let point = bms.point("unit", "setpoint");
        assert_eq!(point.difference(), Some(Value::Number(22.0)));
        assert_eq!(point.to_string(), "23.5 °C, but the BMS asked for 22.0 °C");
    }

    bms.decide("setpoint", 22.5);
    bms.poll().await;
    bms.poll().await;
    assert_eq!(device.writes(), [(4, 225)]);
    assert_eq!(bms.point("unit", "setpoint").difference(), None);
}

#[tokio::test]
async fn a_value_that_does_not_take_is_shown_and_not_repeated() {
    let device = TestDevice::start(&[], &[(4, 210), (5, 300)]);
    device.state().stuck.insert(4);
    device.state().largest = 400;
    let points = vec![
        number("hand", "holding", 4, 0.1, "°C"),
        number("strict", "holding", 5, 0.1, "°C"),
    ];
    let mut bms = Bms::new(&[("unit", device.address, points)]);
    bms.decide("hand", 22.0);
    bms.decide("strict", 45.0);
    for _ in 0..3 {
        bms.poll().await;
        let hand = bms.point("unit", "hand");
        assert_eq!(hand.difference(), Some(Value::Number(22.0)));
        assert_eq!(hand.refusal(), None);
        let strict = bms.point("unit", "strict");
        assert_eq!(strict.difference(), Some(Value::Number(45.0)));
        assert!(strict.refusal().is_some());
        let text = strict.to_string();
        assert!(
            text.starts_with("30.0 °C, but the BMS asked for 45.0 °C (refused: "),
            "{text}"
        );
    }
    assert_eq!(device.writes(), [(4, 220), (5, 450)]);
}

#[tokio::test]
async fn a_value_waits_for_a_device_that_is_silent_or_busy() {
    let (device, points) = with_setpoint();
    let mut bms = Bms::impatient(&[("unit", device.address, points)]);
    device.behave(Behaviour::Hangs);
    bms.decide("setpoint", 22.0);
    bms.poll().await;
    // Only the last one counts.
    bms.decide("setpoint", 23.0);
    bms.poll().await;
    assert_eq!(device.asked(), []);

    device.behave(Behaviour::Busy);
    bms.poll().await;
    assert_eq!(device.writes(), [(4, 230)]);
    assert_eq!(device.holding(4), 210);

    device.behave(Behaviour::Answers);
    bms.poll().await;
    bms.poll().await;
    assert_eq!(device.writes(), [(4, 230)]);
    assert_eq!(device.holding(4), 230);
}

#[tokio::test]
async fn a_write_without_an_answer_is_repeated_only_if_it_was_not_done() {
    let (device, points) = with_setpoint();
    let mut bms = Bms::impatient(&[("unit", device.address, points)]);

    device.behave(Behaviour::LosesWrites);
    bms.decide("setpoint", 22.0);
    bms.poll().await;
    assert_eq!(device.writes(), [(4, 220)]);
    device.behave(Behaviour::Answers);
    bms.poll().await;
    bms.poll().await;
    assert_eq!(device.writes(), [(4, 220)]);
    assert_eq!(device.holding(4), 220);

    // This time it was done, and someone else has written since.
    device.behave(Behaviour::LosesAnswersToWrites);
    bms.decide("setpoint", 23.0);
    bms.poll().await;
    assert_eq!(device.writes(), [(4, 230)]);
    device.set(4, 250);
    device.behave(Behaviour::Answers);
    bms.poll().await;
    bms.poll().await;
    assert_eq!(device.writes(), []);
    let difference = bms.point("unit", "setpoint").difference();
    assert_eq!(difference, Some(Value::Number(23.0)));
}

#[tokio::test]
async fn impossible_decisions_are_refused_and_never_sent() {
    let device = TestDevice::start(&[(0, 210)], &[(4, 210)]);
    let points = vec![
        number("room", "input", 0, 0.1, "°C"),
        number("setpoint", "holding", 4, 0.1, "°C"),
    ];
    let mut bms = Bms::new(&[("unit", device.address, points)]);
    let points = bms.poller.points_mut();
    let number = Value::Number;
    for (device, point, value, expected) in [
        ("other", "setpoint", number(21.0), CannotDecide::NoSuchPoint),
        ("unit", "other", number(21.0), CannotDecide::NoSuchPoint),
        ("unit", "room", number(21.0), CannotDecide::ReadOnly),
        ("unit", "setpoint", number(100.1), CannotDecide::OutOfRange),
        (
            "unit",
            "setpoint",
            number(f64::NAN),
            CannotDecide::OutOfRange,
        ),
        (
            "unit",
            "setpoint",
            Value::Switch(true),
            CannotDecide::WrongKind,
        ),
    ] {
        assert_eq!(points.decide(device, point, value), Err(expected));
    }
    bms.poll().await;
    assert_eq!(device.writes(), []);
}

#[test]
fn the_project_of_one_room_has_both_devices() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room/bms");
    let project = Project::load(&folder).expect("the project should be valid");
    let devices = project.devices.iter();
    let devices: Vec<_> = devices.map(|it| (&*it.id, it.points.len())).collect();
    assert_eq!(devices, [("ahu-1", 19), ("room-unit-1", 2)]);
}

#[test]
fn a_project_with_a_mistake_says_where_it_is() {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 5021));
    let setpoint = || number("setpoint", "holding", 4, 0.1, "°C");
    let changed = |field: &str, value: Json| {
        let mut point = setpoint();
        point[field] = value;
        vec![point]
    };
    let same_name = vec![setpoint(), number("setpoint", "holding", 5, 0.1, "°C")];
    let same_register = vec![setpoint(), number("other", "holding", 4, 0.1, "°C")];
    for (points, expected) in [
        (changed("table", json!("input")), "cannot be written"),
        (changed("table", json!("coil")), "points[0].table: "),
        (changed("scale", json!(0)), "the scale must be more than 0"),
        (changed("min", json!(200)), "min is more than max"),
        (same_name, "two points with this name"),
        (same_register, "another point has holding register 4"),
    ] {
        let folder = project(1.0, &[("unit", address, points)]);
        let problem = Project::load(folder.path()).expect_err(expected);
        assert!(problem.file.ends_with("devices/unit.json"), "{problem}");
        assert!(problem.text.contains(expected), "{problem}");
    }

    let folder = project(1.0, &[("a", address, vec![]), ("b", address, vec![])]);
    let problem = Project::load(folder.path()).expect_err("the same address");
    assert!(problem.text.contains("a is already at"), "{problem}");

    for timeout_s in [0.0, -1.0, INTERVAL.as_secs_f64()] {
        let folder = project(timeout_s, &[]);
        let problem = Project::load(folder.path()).expect_err("a wrong time");
        assert!(problem.text.starts_with("poll.timeout_s: "), "{problem}");
    }
    let problem = Project::load(Path::new("no-such-folder")).expect_err("no folder");
    assert!(problem.file.ends_with("project.json"), "{problem}");
}

fn list(folder: &Path) -> (Output, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-bms"))
        .arg("list")
        .arg(folder)
        .output()
        .expect("bsim-bms should start");
    let text = String::from_utf8(output.stdout.clone()).expect("UTF-8");
    (output, text)
}

#[test]
fn list_prints_every_point_with_its_unit() {
    let device = TestDevice::start(&[(0, 204), (1, 1)], &[(4, 210)]);
    let points = vec![
        number("room", "input", 0, 0.1, "°C"),
        switch("running", "input", 1),
        number("setpoint", "holding", 4, 0.1, "°C"),
    ];
    let folder = project(5.0, &[("unit", device.address, points)]);
    let (output, text) = list(folder.path());
    assert!(output.status.success(), "{output:?}");
    let expected = format!(
        "unit (Device unit, {}): online\n  \
           room      20.4 °C\n  \
           running   on\n  \
           setpoint  21.0 °C\n",
        device.address
    );
    assert_eq!(text, expected);
    assert_eq!(device.writes(), []);
}

#[test]
fn list_fails_when_a_device_is_silent() {
    let (device, points) = with_setpoint();
    device.behave(Behaviour::Hangs);
    let folder = project(0.3, &[("unit", device.address, points)]);
    let (output, text) = list(folder.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        text.contains("silent (no answer within 0.3 s)\n  setpoint  never read"),
        "{text}"
    );
}
