//! Equipment whose own program answers on the network, in place of the simulator: how it is
//! described, where others find it, and whether it is there.

mod own_heater;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command as Program, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bsim_core::clock::Mode;
use bsim_core::equipment::OwnEquipment;
use bsim_core::link::FOLDER_VARIABLE;
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{AddressList, Servers};
use bsim_core::recorder::Interval;
use bsim_core::recorder::run_file::{RunFile, RunWriter};
use serde_json::{Value, json};

use own_heater::{App, Core, Folders, PATIENCE, id, read_json, real_time, wait_for};

/// Makes the program of the heater answer at this port, with two points.
fn answers_itself(equipment: &mut Value, port: u16) {
    equipment["points"] = json!([]);
    equipment["network"] = json!({ "own": { "modbus-tcp": {
        "address": format!("127.0.0.1:{port}"),
        "points": [
            {
                "id": "room-temperature",
                "table": "input",
                "address": 7,
                "kind": { "number": { "unit": "°C", "min": 0, "max": 50 } },
                "scale": 0.1,
            },
            {
                "id": "setpoint",
                "table": "holding",
                "address": 0,
                "kind": { "number": { "unit": "°C", "min": 5, "max": 30 } },
                "scale": 0.5,
                "writable": true,
            },
        ],
    } } });
}

fn folders_at(port: u16) -> Folders {
    Folders::with(|equipment| answers_itself(equipment, port))
}

/// A port that nobody listens at.
fn free_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    listener.local_addr().expect("an address").port()
}

/// The first of three free ports in a row, below those that the system gives to anyone.
fn three_free_ports() -> u16 {
    let is_free = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok();
    // Tests of other files that run at the same time begin elsewhere.
    let first = 21_000 + (std::process::id() % 5000) as u16;
    let mut ports = (first..).step_by(3);
    let found = ports.find(|&port| (port..port + 3).all(is_free));
    found.expect("three free ports")
}

/// The server in the program, which answers each request with the same bytes.
struct TestServer {
    is_over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestServer {
    /// `answer` begins with the number of the function.
    fn start(port: u16, answer: &'static [u8]) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("a free port");
        listener.set_nonblocking(true).expect("no waiting");
        let is_over = Arc::new(AtomicBool::new(false));
        let ends = Arc::clone(&is_over);
        let thread = thread::spawn(move || {
            while !ends.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((client, _)) => answer_once(client, answer),
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Self {
            is_over,
            thread: Some(thread),
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
        let ended = self.thread.take().expect("one thread").join();
        assert!(ended.is_ok() || thread::panicking(), "the server panicked");
    }
}

fn answer_once(mut client: TcpStream, answer: &[u8]) {
    client.set_nonblocking(false).expect("a connection");
    client.set_read_timeout(Some(PATIENCE)).expect("a time");
    let mut request = [0; 12];
    if client.read_exact(&mut request).is_ok() {
        // The first register that the type names, and nothing else: function 04, address 7.
        assert_eq!(request[7..], [4, 0, 7, 0, 1]);
        // The number of the request, the protocol, the length, and the unit that was asked.
        let length = answer.len() as u8 + 1;
        let head = [request[0], request[1], 0, 0, 0, length, request[6]];
        let _ = client.write_all(&[&head, answer].concat());
    }
}

/// One input register, which holds 213.
const ANSWER: &[u8] = &[4, 2, 0, 213];

/// Exception 6: the device is busy.
const REFUSAL: &[u8] = &[0x84, 6];

fn problems_with(change: impl FnOnce(&mut Value)) -> Vec<String> {
    let folders = Folders::with(|equipment| {
        answers_itself(equipment, 5101);
        change(equipment);
    });
    let problems = folders.load().expect_err("it must be refused");
    problems.iter().map(ToString::to_string).collect()
}

/// Exactly one problem, about this field and with these words.
#[track_caller]
fn assert_refused(change: impl FnOnce(&mut Value), field: &str, words: &str) {
    let problems = problems_with(change);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains(field), "{problems:?}");
    assert!(problems[0].contains(words), "{problems:?}");
}

#[test]
fn the_simulator_answers_when_nothing_else_is_said() {
    let said = Folders::with(|equipment| equipment["network"] = json!("simulator"));
    let left_out = Folders::new();
    let type_in = |folders: &Folders| {
        let building = folders.load().expect("no mistakes");
        let equipment = building.equipment().last().expect("the heater");
        building.type_of(equipment).network.clone()
    };
    assert_eq!(type_in(&said), type_in(&left_out));
    assert_eq!(type_in(&said).own(), None);
}

#[test]
fn a_mistake_in_the_description_is_told_with_its_field() {
    const SERVER: &str = "/network/own/modbus-tcp";
    let set = |place: &str, value: Value| {
        let place = format!("{SERVER}{place}");
        move |equipment: &mut Value| *equipment.pointer_mut(&place).expect("a field") = value
    };
    for address in ["192.168.1.20:502", "0.0.0.0:5101", "127.0.0.1:0"] {
        let field = "network.own.modbus-tcp.address";
        let words = "must be a port on this computer";
        assert_refused(set("/address", json!(address)), field, words);
    }
    assert_refused(
        set("/points", json!([])),
        "network.own.modbus-tcp.points",
        "at least one point",
    );
    let points = "network.own.modbus-tcp.points";
    let twice = set("/points/1/id", json!("room-temperature"));
    assert_refused(twice, &format!("{points}[1].id"), "already used");
    let scale = format!("{points}[0].scale");
    assert_refused(set("/points/0/scale", json!(0)), &scale, "more than 0");
    let fine = set("/points/0/scale", json!(0.001));
    assert_refused(fine, &scale, "does not fit in 16 bits");

    let written_input = |equipment: &mut Value| {
        equipment["network"]["own"]["modbus-tcp"]["points"][0]["writable"] = json!(true);
    };
    assert_refused(written_input, "points[0].writable", "can only be read");
    let same_register = |equipment: &mut Value| {
        let points = &mut equipment["network"]["own"]["modbus-tcp"]["points"];
        points[1]["table"] = json!("input");
        points[1]["address"] = json!(7);
        points[1]["writable"] = json!(false);
    };
    assert_refused(same_register, "points[1].address", "input register 7");
    let both = |equipment: &mut Value| {
        equipment["points"] = json!([{ "actuator": { "id": "heater" } }]);
    };
    assert_refused(both, "points", "the program answers on the network");
    let nobody = |equipment: &mut Value| {
        equipment
            .as_object_mut()
            .expect("fields")
            .remove("controller");
    };
    assert_refused(nobody, "network.own", "must have a \"program\"");
    // A protocol that there is not yet.
    let bacnet = |equipment: &mut Value| {
        equipment["network"] = json!({ "own": { "bacnet-ip": {} } });
    };
    assert_refused(bacnet, "network.own", "modbus-tcp");
}

#[test]
fn two_programs_cannot_have_the_same_address() {
    let folders = folders_at(5101);
    let file = folders.building().join("equipment.json");
    let mut list = read_json(&file);
    let equipment = list["equipment"].as_array_mut().expect("a list");
    let mut second = equipment.last().expect("the heater").clone();
    second["id"] = json!("heater-2");
    equipment.push(second);
    fs::write(&file, list.to_string()).expect("a file");
    let problems = folders.load().expect_err("it must be refused");
    assert_eq!(problems.len(), 1, "{problems:?}");
    let problem = problems[0].to_string();
    assert!(problem.contains("127.0.0.1:5101"), "{problem}");
    assert!(problem.contains("\"heater-1\""), "{problem}");
}

fn ports_of(lists: &[AddressList]) -> BTreeMap<&str, u16> {
    lists
        .iter()
        .map(|it| (it.device.as_str(), it.port))
        .collect()
}

#[test]
fn the_simulator_opens_no_port_for_it_and_leaves_its_port_alone() {
    let first = three_free_ports();
    // The room unit would have had this one.
    let own = first + 1;
    let folders = folders_at(own);
    let clock = folders.start();
    let modbus = Modbus::new(first);
    let servers = Servers::start(&[&modbus], clock.simulated(), clock.control());
    let servers = servers.expect("the servers should start");
    let expected = [
        ("ahu-1", first),
        ("heater-1", own),
        ("room-unit-1", first + 2),
    ];
    assert_eq!(ports_of(servers.address_lists()), expected.into());
    TcpListener::bind((Ipv4Addr::LOCALHOST, own)).expect("nobody listens there");
    for (device, port) in expected {
        let is_open = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err();
        assert_eq!(is_open, device != "heater-1", "{device}");
    }
}

fn bsim_core(folders: &Folders, arguments: &[&str]) -> Output {
    let output = Program::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("addresses")
        .arg(folders.building())
        .arg("--equipment")
        .arg(folders.equipment())
        .args(arguments)
        .env(FOLDER_VARIABLE, folders.user())
        .output()
        .expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");
    output
}

#[test]
fn others_find_it_in_the_address_list_as_they_find_every_device() {
    let folders = folders_at(5022);
    let csv = bsim_core(&folders, &[]).stdout;
    let csv = String::from_utf8(csv).expect("text");
    let of_heater: Vec<_> = csv
        .lines()
        .filter(|it| it.starts_with("heater-1,"))
        .collect();
    assert_eq!(
        of_heater,
        [
            "heater-1,Own heater,modbus-tcp,127.0.0.1,5022,room-temperature,read,input,30008,7,int16,number,0.1,°C,0,50,,,,,,,",
            "heater-1,Own heater,modbus-tcp,127.0.0.1,5022,setpoint,read-write,holding,40001,0,int16,number,0.5,°C,5,30,,,,,,,",
        ]
    );

    let lists = bsim_core(&folders, &["--format", "json"]).stdout;
    let lists: Value = serde_json::from_slice(&lists).expect("JSON");
    let lists = lists.as_array().expect("a list");
    let ports: Vec<_> = lists.iter().map(|it| it["port"].clone()).collect();
    // The last is the room unit again, over BACnet.
    assert_eq!(ports, [5021, 5023, 5022, 47808]);
    let fields = |it: &Value| -> Vec<String> {
        let fields = it.as_object().expect("fields").keys();
        fields.cloned().collect()
    };
    // Only this says that it is not the simulator that answers.
    let of_heater = &lists[2];
    assert_eq!(of_heater["own_server"], true);
    let mut same = of_heater.clone();
    same.as_object_mut()
        .expect("fields")
        .shift_remove("own_server");
    assert_eq!(fields(&same), fields(&lists[1]));
    assert_eq!(
        fields(&of_heater["points"][0]),
        fields(&lists[1]["points"][0])
    );
}

/// Waits until the app is told that the heater is silent, or that it is not.
#[track_caller]
fn wait_for_silent(app: &mut App, expected: bool) {
    let begun = real_time();
    loop {
        let silent = app.silent();
        let silent = silent.as_array().expect("a list");
        // The simulator answers for the others all the time.
        assert!(silent.iter().all(|it| it == "heater-1"), "{silent:?}");
        if silent.is_empty() != expected {
            return;
        }
        assert!(begun.elapsed() < PATIENCE, "it is never {expected}");
    }
}

#[test]
fn it_is_silent_until_its_program_answers_at_the_port() {
    let port = free_port();
    let core = Core::start_in(&folders_at(port), Mode::Paused);
    let mut app = App::connect(core.api);
    // The program works over the equipment link, but that is not enough.
    let _program = core.program();
    wait_for_silent(&mut app, true);

    let server = TestServer::start(port, ANSWER);
    wait_for_silent(&mut app, false);
    drop(server);
    wait_for_silent(&mut app, true);
    // One that says no is there.
    let server = TestServer::start(port, REFUSAL);
    wait_for_silent(&mut app, false);
    drop(server);
    wait_for_silent(&mut app, true);
}

#[test]
fn a_recording_says_the_same_about_it() {
    let port = free_port();
    let folders = folders_at(port);
    let clock = folders.start();
    let servers = Servers::start(&[&Modbus::new(0)], clock.simulated(), clock.control());
    let servers = servers.expect("the servers should start");
    let network = servers.address_book();
    let path = folders.0.path().join("run.bsimrun");
    let interval = Interval::from_seconds(1.0).expect("a multiple of a step");
    let mut writer = RunWriter::new(File::create_new(&path).expect("a file"), interval);
    let mut record = || {
        let now = clock.control().status().now;
        let written = writer.record(now, clock.simulated(), &network);
        written.expect("it should be written");
    };

    record();
    // Nothing is said over the equipment link, but its program answers at the port.
    let _server = TestServer::start(port, ANSWER);
    wait_for("it answers", || network.answers(&id("heater-1")));
    record();
    drop(writer);

    let run = RunFile::open(&path).expect("a recording");
    let samples = run.read(0).expect("it can be read").expect("a part");
    let silent = samples.iter().map(|it| {
        let sample: Value = serde_json::from_str(it.text()).expect("JSON");
        sample["silent"].clone()
    });
    let silent: Vec<_> = silent.collect();
    assert_eq!(silent, [json!(["heater-1"]), json!([])]);
}

#[test]
fn a_program_that_holds_the_port_without_an_answer_is_silent() {
    let port = free_port();
    // Clients can connect, but nobody reads what they send.
    let _listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("a free port");
    let core = Core::start_in(&folders_at(port), Mode::Paused);
    let mut app = App::connect(core.api);
    let begun = real_time();
    while begun.elapsed() < Duration::from_secs(3) {
        assert_eq!(app.silent(), json!(["heater-1"]));
    }
}

#[test]
fn a_change_of_the_type_moves_the_device_to_its_program() {
    let port = free_port();
    let folders = Folders::new();
    let core = Core::start_in(&folders, Mode::Paused);
    let mut app = App::connect(core.api);
    let (_, before) = core.addresses.last().expect("the heater");
    let before: SocketAddr = *before;
    assert_eq!(core.addresses.last().expect("one").0, id("heater-1"));
    TcpStream::connect(before).expect("the simulator listens");

    let own = OwnEquipment {
        types: vec![folders.equipment()],
        all: None,
    };
    own.follow(core.control.clone()).expect("a thread");
    let file = folders.equipment().join("equipment.json");
    change_file(&file, |equipment| answers_itself(equipment, port));
    let _server = TestServer::start(port, ANSWER);
    wait_for("the port of the simulator is closed", || {
        TcpListener::bind(before).is_ok()
    });
    wait_for_silent(&mut app, false);
}

fn change_file(file: &Path, change: impl FnOnce(&mut Value)) {
    let mut content = read_json(file);
    change(&mut content);
    fs::write(file, content.to_string()).expect("a file");
}
