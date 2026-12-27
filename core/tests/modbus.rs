//! The devices of `buildings/one-room` on the network, seen by Modbus clients.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Output, Stdio};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bsim_core::clock::{Clock, Control, Mode, Speed, steps_in};
use bsim_core::equipment::{Library, library};
use bsim_core::model::commands::Edit;
use bsim_core::model::file;
use bsim_core::model::values::Value;
use bsim_core::points::{Activity, Change, PointId, Points, Sender, Values, What};
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{Servers, Table};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value as Json, json};
use tokio_modbus::ExceptionCode;
use tokio_modbus::client::sync::{Context, Reader, Writer, tcp};

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);
const MINUTE: Duration = Duration::from_secs(60);

/// What each input register of the unit holds, and how many steps there are to
/// one unit. Switches have one.
const UNIT_INPUT: [(&str, f64); 19] = [
    ("outdoor-air", 10.0),
    ("after-wheel", 10.0),
    ("supply-air", 10.0),
    ("extract-air", 10.0),
    ("coil-return-water", 10.0),
    ("air-flow", 1.0),
    ("supply-fan", 10.0),
    ("extract-fan", 10.0),
    ("heating-valve", 10.0),
    ("dampers", 10.0),
    ("filter-pressure-drop", 10.0),
    ("running", 1.0),
    ("frost-alarm", 1.0),
    ("low-air-flow-alarm", 1.0),
    ("filter-alarm", 1.0),
    ("supply-duct-pressure", 10.0),
    ("extract-duct-pressure", 10.0),
    ("supply-fan-power", 1.0),
    ("extract-fan-power", 1.0),
];
const UNIT_HOLDING: [(&str, f64); 6] = [
    ("auto", 1.0),
    ("supply-air-setpoint", 10.0),
    ("fan-speed-setpoint", 10.0),
    ("alarm-acknowledge", 1.0),
    ("pressure-control", 1.0),
    ("duct-pressure-setpoint", 10.0),
];
const ROOM_INPUT: [(&str, f64); 7] = [
    ("room-temperature", 10.0),
    ("radiator-valve", 10.0),
    ("co2", 1.0),
    ("humidity", 10.0),
    ("dew-point", 10.0),
    ("cooling-valve", 10.0),
    ("condensation-risk", 1.0),
];
const ROOM_HOLDING: [(&str, f64); 3] = [
    ("setpoint", 10.0),
    ("cooling-setpoint", 10.0),
    ("cold-water-temperature", 10.0),
];

/// The address of the setpoint for the supply air.
const SUPPLY_AIR_SETPOINT: u16 = 1;

fn one_room() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room")
}

fn start(library: &Library) -> Clock<Simulation> {
    let building = file::load(&one_room(), library).expect("one-room should be valid");
    Simulation::start(building)
}

fn point(device: &str, point: &str) -> PointId {
    format!("{device}/{point}").parse().expect("a point")
}

/// What a register should hold for `value`.
fn register(value: Value, steps: f64) -> u16 {
    let number = match value {
        Value::Switch(on) => f64::from(u8::from(on)),
        Value::Number(number) => number * steps,
    };
    (number.round() as i16).cast_unsigned()
}

/// What registers should hold when `version` is what they show.
fn registers(
    points: &Points,
    device: &str,
    table: &[(&str, f64)],
    version: impl Fn(&Values) -> Option<Value>,
) -> Vec<u16> {
    let registers = table.iter().map(|&(name, steps)| {
        let values = points.values(&point(device, name)).expect(name);
        register(version(&values).expect(name), steps)
    });
    registers.collect()
}

/// A building that is served. It ends when this is dropped.
struct Served {
    control: Control<Request>,
    unit: SocketAddr,
    room_unit: SocketAddr,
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

        let modbus = Modbus::new(0);
        let servers = Servers::start(&[&modbus], clock.simulated(), control.clone());
        let servers = servers.expect("the servers should start");
        let address = |device: &str| {
            let mut lists = servers.address_lists().iter();
            let list = lists.find(|it| it.device.as_str() == device);
            let list = list.expect(device);
            SocketAddr::from((list.host, list.port))
        };
        assert_eq!(servers.address_lists().len(), 2);
        let (unit, room_unit) = (address("ahu-1"), address("room-unit-1"));
        let clock = thread::spawn(move || {
            clock.run();
            drop(servers);
        });
        Self {
            control,
            unit,
            room_unit,
            clock: Some(clock),
        }
    }

    /// Standing still, after enough time for everything to have moved.
    fn paused() -> Self {
        Self::after(20 * MINUTE, Mode::Paused, &library())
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

fn client(address: SocketAddr) -> Context {
    let mut client = tcp::connect_with_timeout(address, Some(PATIENCE)).expect("a connection");
    client.set_timeout(Some(PATIENCE));
    client
}

#[test]
fn a_client_reads_every_point_of_both_devices_and_writes_a_setpoint() {
    let served = Served::paused();
    let expected = served.look(|points| {
        let of = |device, input: &[_], holding: &[_]| {
            (
                registers(points, device, input, |it| it.measured),
                registers(points, device, holding, |it| it.commanded),
            )
        };
        [
            of("ahu-1", &UNIT_INPUT, &UNIT_HOLDING),
            of("room-unit-1", &ROOM_INPUT, &ROOM_HOLDING),
        ]
    });
    // The tables above have every point that the devices offer.
    let offered = served.look(|points| points.readings().iter().count());
    let tables = [&UNIT_INPUT[..], &UNIT_HOLDING, &ROOM_INPUT, &ROOM_HOLDING];
    assert_eq!(offered, tables.iter().map(|it| it.len()).sum::<usize>());

    for (address, (input, holding)) in [served.unit, served.room_unit].into_iter().zip(expected) {
        let mut client = client(address);
        let count = |registers: &[u16]| u16::try_from(registers.len()).expect("a few");
        // Together, and then each point on its own.
        let read = client.read_input_registers(0, count(&input));
        assert_eq!(read.expect("an answer"), Ok(input.clone()));
        let read = client.read_holding_registers(0, count(&holding));
        assert_eq!(read.expect("an answer"), Ok(holding.clone()));
        for (address, &expected) in (0..).zip(&input) {
            let read = client.read_input_registers(address, 1);
            assert_eq!(read.expect("an answer"), Ok(vec![expected]), "{address}");
        }
        for (address, &expected) in (0..).zip(&holding) {
            let read = client.read_holding_registers(address, 1);
            assert_eq!(read.expect("an answer"), Ok(vec![expected]), "{address}");
        }
    }

    let mut client = client(served.unit);
    let written = client.write_single_register(SUPPLY_AIR_SETPOINT, 215);
    assert_eq!(written.expect("an answer"), Ok(()));
    let read = client.read_holding_registers(SUPPLY_AIR_SETPOINT, 1);
    assert_eq!(read.expect("an answer"), Ok(vec![215]));
    let setpoint = served.look(|points| points.values(&point("ahu-1", "supply-air-setpoint")));
    let commanded = setpoint.expect("a setpoint").commanded;
    assert_eq!(commanded, Some(Value::Number(21.5)));
}

/// Checks the bytes themselves, without the library that the server uses.
#[test]
fn a_write_is_in_the_activity_list_with_the_address_of_the_client() {
    let served = Served::paused();
    let mut stream = TcpStream::connect(served.unit).expect("a connection");
    stream.set_read_timeout(Some(PATIENCE)).expect("a time");

    let mut ask = |request: &[u8], expected: &[u8]| {
        stream.write_all(request).expect("a request");
        let mut answer = vec![0; expected.len()];
        stream.read_exact(&mut answer).expect("an answer");
        assert_eq!(answer, expected);
    };
    // Transaction, protocol, length and unit, then function, address and value.
    let write = [0, 7, 0, 0, 0, 6, 1, 6, 0, 1, 0, 180];
    ask(&write, &write);
    // Function, address and count, then function, bytes and value.
    ask(
        &[0, 8, 0, 0, 0, 6, 1, 3, 0, 1, 0, 1],
        &[0, 8, 0, 0, 0, 5, 1, 3, 2, 0, 180],
    );

    let activity = served.activity();
    let last = activity.last().expect("a change");
    let client = stream.local_addr().expect("an address");
    assert_eq!(last.who, Sender::Address(client));
    let expected = What::Point {
        point: point("ahu-1", "supply-air-setpoint"),
        change: Change::Write,
        old: Value::Number(24.0),
        new: Value::Number(18.0),
    };
    assert_eq!(last.what, expected);
}

#[test]
fn several_registers_are_written_together_or_not_at_all() {
    let served = Served::paused();
    let mut client = client(served.unit);
    let before = client.read_holding_registers(0, 4).expect("an answer");
    let activity = served.activity().len();

    // The last value is out of range, so the first two may not be written.
    let refused = client.write_multiple_registers(0, &[0, 200, 1001]);
    let refused = refused.expect("an answer");
    assert_eq!(refused, Err(ExceptionCode::IllegalDataValue));
    let after = client.read_holding_registers(0, 4).expect("an answer");
    assert_eq!(after, before);
    assert_eq!(served.activity().len(), activity);

    let written = client.write_multiple_registers(0, &[0, 200, 505]);
    assert_eq!(written.expect("an answer"), Ok(()));
    let after = client.read_holding_registers(0, 3).expect("an answer");
    assert_eq!(after, Ok(vec![0, 200, 505]));
    let new = served.activity().split_off(activity);
    assert_eq!(new.len(), 3);
    assert!(new.iter().all(|it| it.at == new[0].at), "{new:?}");
}

#[test]
fn impossible_requests_get_the_right_exception() {
    let served = Served::paused();
    let activity = served.activity().len();
    let mut client = client(served.unit);
    let inputs = u16::try_from(UNIT_INPUT.len()).expect("a few");
    let holdings = u16::try_from(UNIT_HOLDING.len()).expect("a few");

    // A wrong address, also when only the last register is missing.
    let wrong_address = Err(ExceptionCode::IllegalDataAddress);
    for (first, count) in [(inputs, 1), (inputs - 1, 2), (u16::MAX, 1), (u16::MAX, 125)] {
        let read = client.read_input_registers(first, count);
        assert_eq!(read.expect("an answer"), wrong_address, "{first}");
    }
    let read = client.read_holding_registers(holdings, 1);
    assert_eq!(read.expect("an answer"), wrong_address);
    let written = client.write_single_register(1000, 0);
    let wrong_address = Err(ExceptionCode::IllegalDataAddress);
    assert_eq!(written.expect("an answer"), wrong_address);

    // A point that can only be read is not among the registers to write.
    for address in holdings..inputs {
        let written = client.write_single_register(address, 0);
        assert_eq!(written.expect("an answer"), wrong_address, "{address}");
        let written = client.write_multiple_registers(address, &[0]);
        assert_eq!(written.expect("an answer"), wrong_address, "{address}");
    }

    // A wrong value: outside 10 to 40 °C and 0 to 100%, and a switch that is
    // neither on nor off.
    let wrong_value = Err(ExceptionCode::IllegalDataValue);
    let minus_one = (-1_i16).cast_unsigned();
    for (address, value) in [(1, 99), (1, 401), (2, 1001), (2, minus_one), (0, 2)] {
        let written = client.write_single_register(address, value);
        assert_eq!(written.expect("an answer"), wrong_value, "{value}");
    }
    // A wrong number of registers.
    for count in [0, 126] {
        let read = client.read_input_registers(0, count).expect("an answer");
        assert_eq!(read, Err(ExceptionCode::IllegalDataValue), "{count}");
    }

    // There are no coils.
    let read = client.read_coils(0, 1).expect("an answer");
    assert_eq!(read, Err(ExceptionCode::IllegalFunction));

    // Nothing was written, and the client is still welcome.
    assert_eq!(served.activity().len(), activity);
    let read = client.read_holding_registers(SUPPLY_AIR_SETPOINT, 1);
    assert_eq!(read.expect("an answer"), Ok(vec![240]));
}

#[test]
fn a_client_gets_what_is_measured_and_never_what_is_true() {
    // Every sensor shows so much too little that it cannot be mistaken for the truth.
    const OFFSET: f64 = -5.0;
    let mut library = library();
    for equipment in library.values_mut() {
        let equipment = Arc::make_mut(equipment);
        for sensor in &mut equipment.sensors {
            // More than the last digit that it shows.
            sensor.accuracy.offset = OFFSET.min(-2.0 * sensor.accuracy.rounding);
        }
        for actuator in &mut equipment.actuators {
            use bsim_core::equipment::description::MovedBy;
            if let MovedBy::Motor(motor) = &mut actuator.by
                && let Some(sensor) = &mut motor.position_sensor
            {
                sensor.offset = OFFSET;
            }
        }
    }
    // By then every actuator has moved, so that 5% less is not below 0%.
    let served = Served::after(20 * MINUTE, Mode::Paused, &library);

    for (address, device, table) in [
        (served.unit, "ahu-1", &UNIT_INPUT[..]),
        (served.room_unit, "room-unit-1", &ROOM_INPUT[..]),
    ] {
        let count = u16::try_from(table.len()).expect("a few");
        let read = client(address).read_input_registers(0, count);
        let read = read.expect("an answer").expect("the registers");
        let mut with_a_true_value = 0;
        for (&(name, steps), read) in table.iter().zip(read) {
            let id = point(device, name);
            let values = served.look(move |points| points.values(&id));
            let values = values.expect(name);
            let measured = values.measured.expect(name);
            assert_eq!(read, register(measured, steps), "{name}");
            if let Some(true_value) = values.true_value {
                assert_ne!(read, register(true_value, steps), "{name}");
                with_a_true_value += 1;
            }
        }
        // All but the four that the unit reports itself.
        let expected = if device == "ahu-1" { 15 } else { 3 };
        assert_eq!(with_a_true_value, expected);
    }
}

#[test]
fn three_clients_at_once_get_correct_answers() {
    three_clients_for(Duration::from_secs(5));
}

/// The same for as long as the first slice asks for.
#[test]
#[ignore = "takes a minute"]
fn three_clients_at_once_get_correct_answers_for_60_s() {
    three_clients_for(MINUTE);
}

/// Three clients read as fast as a program would, while the building runs at 60x
/// and one of them writes.
///
/// The same building always runs the same way, so a second one tells what every
/// step should look like. All registers of an answer must be from one step, and
/// an answer may never be older than the one before.
fn three_clients_for(time: Duration) {
    const SPEED: f64 = 60.0;
    // More than are taken, also when the clients need a while to stop.
    let steps = steps_in(time.mul_f64(SPEED) + 10 * MINUTE);
    let mut twin = start(&library());
    twin.control().set_mode(Mode::Batch);
    let mut unit = Vec::new();
    let mut room = Vec::new();
    for step in 0..=steps {
        twin.run_until(step);
        let points = twin.simulated().points();
        unit.push(registers(points, "ahu-1", &UNIT_INPUT, |it| it.measured));
        // Only the temperature. What the room unit asks of radiators follows the
        // setpoint, which one of the clients writes.
        room.push(registers(points, "room-unit-1", &ROOM_INPUT[..1], |it| {
            it.measured
        }));
    }

    let speed = Mode::Fast(Speed::new(SPEED).expect("a speed"));
    let served = Served::after(Duration::ZERO, speed, &library());
    #[expect(clippy::disallowed_methods, reason = "the clients run in real time")]
    let end = Instant::now() + time;
    let follow = |writes: bool| {
        let (mut unit_client, mut room_client) = (client(served.unit), client(served.room_unit));
        let find = |steps: &[Vec<u16>], from: usize, read: &[u16]| {
            let found = steps[from..].iter().position(|it| it == read);
            found.map(|it| from + it)
        };
        let mut at = 0;
        let mut answers = 0;
        while end.elapsed().is_zero() {
            let read = unit_client.read_input_registers(0, 19).expect("an answer");
            let read = read.expect("the registers");
            at = find(&unit, at, &read)
                .unwrap_or_else(|| panic!("{read:?} is not from one step after {at}"));

            let read = unit_client.read_holding_registers(0, 4);
            assert_eq!(read.expect("an answer"), Ok(vec![1, 240, 1000, 0]));

            let read = room_client.read_input_registers(0, 1).expect("an answer");
            let read = read.expect("the register");
            assert!(find(&room, at, &read).is_some(), "{read:?} after {at}");

            // There is no radiator that follows this setpoint, so the twin stays right.
            if writes {
                let setpoint = 200 + answers % 50;
                let written = room_client.write_single_register(0, setpoint);
                assert_eq!(written.expect("an answer"), Ok(()));
                let read = room_client.read_holding_registers(0, 1);
                assert_eq!(read.expect("an answer"), Ok(vec![setpoint]));
            } else {
                let read = room_client.read_holding_registers(0, 1);
                let read = read.expect("an answer").expect("the register");
                assert!((200..250).contains(&read[0]), "{read:?}");
            }
            answers = (answers + 1) % 50_000;
            thread::sleep(Duration::from_millis(5));
        }
        // The building has moved on all the time, and so has the client.
        assert!(answers > 50, "only {answers} rounds");
        assert!(at > unit.len() / 100, "only came to step {at}");
    };
    thread::scope(|scope| {
        for writes in [true, false, false] {
            scope.spawn(move || follow(writes));
        }
    });
}

/// `bsim-core serve`, as the app starts it.
struct Serve(Child);

impl Serve {
    fn start(modbus_port: u16) -> Self {
        let mut child = process::Command::new(env!("CARGO_BIN_EXE_bsim-core"))
            .arg("serve")
            .arg(one_room())
            .args([
                "--modbus-port",
                &modbus_port.to_string(),
                "--bacnet-port",
                "0",
                "--opcua-port",
                "0",
            ])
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

#[test]
fn no_server_listens_on_any_address_other_than_127_0_0_1() {
    let mut serve = Serve::start(0);
    let stdout = serve.0.stdout.as_mut().expect("standard output");
    let lines = BufReader::new(stdout).lines().take(3);
    let lines: Vec<_> = lines.map(|it| it.expect("a line")).collect();
    let device = |line: &str, start: &str| -> u16 {
        let port = line.strip_prefix(start).expect(line);
        port.parse().expect("a port")
    };
    let ports = [
        lines[0].parse().expect("the port of the local API"),
        device(&lines[1], "ahu-1 modbus-tcp 127.0.0.1:"),
        device(&lines[2], "room-unit-1 modbus-tcp 127.0.0.1:"),
    ];

    let others = other_addresses();
    assert!(!others.is_empty(), "this computer has only 127.0.0.1");
    let answers = |address: IpAddr, port| {
        let address = SocketAddr::from((address, port));
        TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_ok()
    };
    for port in ports {
        assert!(answers(Ipv4Addr::LOCALHOST.into(), port), "{port}");
        for &other in &others {
            assert!(!answers(other, port), "{port} is open on {other}");
        }
    }
}

/// Addresses of this computer where a server on all addresses would be reached.
fn other_addresses() -> Vec<IpAddr> {
    let mut others: Vec<IpAddr> = Vec::new();
    for other in [
        IpAddr::from(Ipv4Addr::new(127, 0, 0, 2)),
        IpAddr::from(Ipv6Addr::LOCALHOST),
    ] {
        // macOS has only one of the 127 addresses, and IPv6 can be turned off.
        if TcpListener::bind((other, 0)).is_ok() {
            others.push(other);
        }
    }
    // The address on the local network, if there is one. This sends nothing: it
    // only asks which address would be used to reach the other one.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("a socket");
    if socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).is_ok() {
        others.push(socket.local_addr().expect("an address").ip());
    }
    others
}

/// A port with free ones after it. It is below those that the system gives to anyone who
/// asks, so that no other test gets them.
fn free_ports(count: u16) -> u16 {
    (0..100)
        .map(|i| 30_000 + (process::id() % 100) as u16 * 20 + i * 20)
        .find(|&first| {
            let mut ports = first..first + count;
            ports.all(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok())
        })
        .expect("free ports")
}

#[test]
#[expect(clippy::disallowed_methods, reason = "the servers run in real time")]
fn a_device_that_is_added_gets_the_next_free_port_and_keeps_it() {
    let first = free_ports(6);
    let mut clock = start(&library());
    let control = clock.control();
    control.set_mode(Mode::Paused);
    let servers = Servers::start(&[&Modbus::new(first)], clock.simulated(), control.clone());
    let servers = servers.expect("the servers should start");
    let book = servers.address_book();
    // Another program has the one after the two devices.
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, first + 2)).expect("a free port");
    let running = thread::spawn(move || clock.run());

    let change = |command: Command| {
        let (answer, answered) = mpsc::channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("a listener"));
        control.send(Request::Change(command, answer));
        assert_eq!(answered.recv_timeout(PATIENCE), Ok(Ok(())));
    };
    let heater = |id: &str, x: f64| {
        let equipment = json!({
            "id": id,
            "name": "Heater",
            "type": "electric-heater",
            "room": "room-1",
            "position": { "x_m": x, "y_m": 4, "z_m": 0 },
        });
        Command::Edit(Edit::Add {
            equipment: serde_json::from_value(equipment).expect("equipment"),
            connections: vec![],
        })
    };
    let remove = |id: &str| {
        let equipment = id.to_owned().try_into().expect("an id");
        Command::Edit(Edit::Remove { equipment })
    };
    // It takes a moment, because the clock does not wait for it.
    let assert_ports = |expected: &[(&str, u16)]| {
        let end = Instant::now() + PATIENCE;
        loop {
            let lists = book.now();
            let ports: Vec<_> = lists
                .iter()
                .map(|it| (it.device.as_str(), it.port))
                .collect();
            if ports == expected {
                return;
            }
            assert!(Instant::now() < end, "{ports:?}, not {expected:?}");
            thread::sleep(Duration::from_millis(5));
        }
    };
    let (unit, room_unit) = (("ahu-1", first), ("room-unit-1", first + 1));
    let (one, two) = (("heater-1", first + 3), ("heater-2", first + 4));
    let address = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    assert_ports(&[unit, room_unit]);

    change(heater("heater-1", 6.0));
    assert_ports(&[unit, room_unit, one]);
    let mut connected = client(address(first + 3));
    // Its power, and its switch and setpoint.
    let power = connected.read_input_registers(0, 1);
    assert!(matches!(power, Ok(Ok(_))), "{power:?}");
    let asked = connected.read_holding_registers(0, 2);
    assert_eq!(asked.expect("an answer"), Ok(vec![1, 210]));

    // Nobody answers for one that is gone, and nobody else gets its port.
    change(remove("heater-1"));
    assert_ports(&[unit, room_unit]);
    assert!(connected.read_input_registers(0, 1).is_err());
    let asked = client(address(first + 3)).read_input_registers(0, 1);
    assert!(asked.is_err(), "{asked:?}");
    change(heater("heater-2", 3.0));
    assert_ports(&[unit, room_unit, two]);

    // Back again, first without the other one.
    change(Command::Undo);
    change(Command::Undo);
    assert_ports(&[unit, room_unit, one]);
    let asked = client(address(first + 3)).read_holding_registers(0, 2);
    assert_eq!(asked.expect("an answer"), Ok(vec![1, 210]));

    drop(other);
    control.stop();
    running.join().expect("the clock should end");
}

#[test]
fn a_busy_port_gives_a_clear_message() {
    let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
    let port = busy.local_addr().expect("an address").port();
    let mut serve = Serve::start(port);
    let mut message = String::new();
    let stderr = serve.0.stderr.as_mut().expect("standard error");
    // To the end, which comes when the program has ended.
    stderr.read_to_string(&mut message).expect("a message");
    assert!(!serve.0.wait().expect("a status").success());
    let expected = format!("cannot serve ahu-1: another program already uses 127.0.0.1:{port}");
    assert!(message.starts_with(&expected), "{message}");
    assert!(message.contains("--modbus-port"), "{message}");
}

fn addresses(arguments: &[&str]) -> Output {
    let output = process::Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("addresses")
        .arg(one_room())
        .args(["--protocol", "modbus-tcp"])
        .args(arguments)
        .output()
        .expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");
    output
}

#[test]
fn addresses_lists_every_point_as_csv_and_json() {
    let csv = String::from_utf8(addresses(&[]).stdout).expect("UTF-8");
    let mut lines = csv.lines();
    let header = lines.next().expect("a header");
    assert!(header.starts_with("device,name,protocol,host,port,point,"));
    let first = "ahu-1,Air handling unit,modbus-tcp,127.0.0.1,5021,outdoor-air,read,\
                 input,30001,0,int16,number,0.1,°C,-50,100,,,,,,,";
    assert_eq!(lines.next(), Some(first));
    let last = "room-unit-1,Room unit,modbus-tcp,127.0.0.1,5022,cold-water-temperature,read-write,\
                holding,40003,2,int16,number,0.1,°C,5,30,,,,,,,";
    assert_eq!(lines.next_back(), Some(last));
    assert_eq!(csv.lines().count(), 1 + 35);

    let lists: Json = serde_json::from_slice(&addresses(&["--format", "json"]).stdout)
        .expect("the output should be JSON");
    assert_eq!(lists[1]["port"], 5022);
    let auto = json!({
        "point": "auto", "access": "read-write", "table": "holding", "register": 40001,
        "address": 0, "data_type": "int16", "kind": "switch", "scale": 1.0, "unit": null,
        "min": 0.0, "max": 1.0,
    });
    assert_eq!(lists[0]["points"][19], auto);

    // The same order and steps as the registers have in the tests above.
    for (list, table, expected) in [
        (0, Table::Input, &UNIT_INPUT[..]),
        (0, Table::Holding, &UNIT_HOLDING),
        (1, Table::Input, &ROOM_INPUT),
        (1, Table::Holding, &ROOM_HOLDING),
    ] {
        let points = lists[list]["points"].as_array().expect("points").iter();
        let points = points.filter(|it| it["table"] == table.to_string());
        let points: Vec<_> = points
            .map(|it| (it["point"].as_str(), it["scale"].as_f64()))
            .collect();
        let expected = expected.iter();
        let expected: Vec<_> = expected
            .map(|&(name, steps)| (Some(name), Some(1.0 / steps)))
            .collect();
        assert_eq!(points, expected);
    }
}

#[test]
fn addresses_writes_a_csv_and_a_json_file_for_each_device() {
    let folder = tempfile::tempdir().expect("a folder");
    let out = folder.path().join("addresses");
    let output = addresses(&["--out", out.to_str().expect("a path")]);
    assert!(output.stdout.is_empty(), "{output:?}");

    let all: Json = serde_json::from_slice(&addresses(&["--format", "json"]).stdout)
        .expect("the output should be JSON");
    for (i, device, rows) in [(0, "ahu-1", 25), (1, "room-unit-1", 10)] {
        let read = |ending| fs::read_to_string(out.join(format!("{device}.{ending}")));
        let csv = read("csv").expect("a CSV file");
        assert_eq!(csv.lines().count(), 1 + rows);
        let json: Json = serde_json::from_str(&read("json").expect("a JSON file")).expect("JSON");
        assert_eq!(json, all[i]);
    }
}

/// The BMS reads a copy of the address lists. It cannot be made from here in a
/// test of the BMS, which may not know the core.
#[test]
fn the_bms_project_has_the_address_list_of_every_device() {
    let lists: Json = serde_json::from_slice(&addresses(&["--format", "json"]).stdout)
        .expect("the output should be JSON");
    let lists = lists.as_array().expect("a list");
    let folder = one_room().join("bms/devices");
    for list in lists {
        let file = folder.join(format!("{}.json", list["device"].as_str().expect("an id")));
        let copy = fs::read_to_string(&file).unwrap_or_default();
        let copy: Json = serde_json::from_str(&copy).unwrap_or_default();
        assert_eq!(
            &copy,
            list,
            "{} is old. Write it again with: cargo run -p bsim-core -- \
             addresses buildings/one-room --protocol modbus-tcp --out buildings/one-room/bms/devices",
            file.display()
        );
    }
    let files = fs::read_dir(folder).expect("a folder");
    let files = files.map(|it| it.expect("a file").path());
    let files = files.filter(|it| it.extension().is_some_and(|it| it == "json"));
    assert_eq!(files.count(), lists.len(), "a device is gone");
}
