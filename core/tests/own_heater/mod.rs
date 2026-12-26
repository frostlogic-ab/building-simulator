//! Buildings with an own heater, and programs that run it or are played: what the
//! tests of the equipment link share.

#![allow(dead_code, reason = "each test uses a part of it")]

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command as Program;
use std::sync::LazyLock;
use std::sync::mpsc::channel;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bsim_core::api::{Key, SUBPROTOCOL, Server};
use bsim_core::clock::{Clock, Control, Mode, STEP, steps_in};
use bsim_core::equipment::{Library, library, load};
use bsim_core::link::{self, Allower, Links, Permissions};
use bsim_core::model::{Building, Id, Problem, file};
use bsim_core::points::{PointId, Values};
use bsim_core::protocols::Servers;
use bsim_core::protocols::modbus::Modbus;
use bsim_core::recorder::{Channel, Interval, Recorder};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Message, WebSocket, client};

pub const KEY: &str = "a-key-for-tests-with-40-characters-in-it";
pub const HEATER: &str = "heater-1/heater";
pub const ROOM: &str = "heater-1/room-temperature";
pub const HOLDER: &str = "the program of heater-1";
pub const MINUTE: Duration = Duration::from_secs(60);

/// The steps from one round of the heater to the next.
pub const ROUND: u64 = 2;

/// Longer than anything here takes, also on a busy computer.
pub const PATIENCE: Duration = Duration::from_secs(30);

#[expect(clippy::disallowed_methods, reason = "the test measures real time")]
pub fn real_time() -> Instant {
    Instant::now()
}

/// Waits until it is so. Fails after a generous time.
#[track_caller]
pub fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = real_time();
    while !is_so() {
        assert!(begun.elapsed() < PATIENCE, "this never happened: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

pub fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

pub fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

pub fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

// The equipment and the building.

/// The test program, which is built first if needed. Cargo does not do that for
/// the test of a single file.
pub static OWN_HEATER: LazyLock<PathBuf> = LazyLock::new(|| {
    let folder = Path::new(env!("CARGO_BIN_EXE_bsim-core"));
    let folder = folder.parent().expect("a folder");
    let mut build = Program::new(env!("CARGO"));
    build.args(["build", "--example", "own-heater", "--manifest-path"]);
    build.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    let target = folder.parent().expect("the folder of all builds");
    build.arg("--target-dir").arg(target);
    if folder.ends_with("release") {
        build.arg("--release");
    }
    let output = build.output().expect("cargo should start");
    assert!(output.status.success(), "{output:?}");
    let name = format!("own-heater{}", std::env::consts::EXE_SUFFIX);
    folder.join("examples").join(name)
});

/// A folder with the type `own-heater`, and `one-room` with one in it.
pub struct Folders(pub TempDir);

impl Folders {
    /// With a program that has to connect by itself.
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// With a program that the simulator starts from the equipment folder.
    pub fn with_program(arguments: &[&str]) -> Self {
        Self::with_program_and(arguments, |_| {})
    }

    /// The same, in equipment with this `change`.
    pub fn with_program_and(arguments: &[&str], change: impl FnOnce(&mut Value)) -> Self {
        let folders = Self::with(|equipment| {
            change(equipment);
            // Without the ending that it has on Windows.
            let mut command = vec!["controller"];
            command.extend(arguments);
            equipment["controller"]["program"]["command"] = json!(command);
        });
        let name = format!("controller{}", std::env::consts::EXE_SUFFIX);
        fs::copy(&*OWN_HEATER, folders.equipment().join(name)).expect("a copy");
        folders
    }

    pub fn with(change: impl FnOnce(&mut Value)) -> Self {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR"));
        let folders = Self(TempDir::new().expect("a temporary folder"));
        for folder in [folders.equipment(), folders.data(), folders.building()] {
            fs::create_dir(folder).expect("a folder");
        }
        let mut equipment = read_json(&tests.join("tests/fixtures/own-heater/equipment.json"));
        change(&mut equipment);
        let to = folders.equipment().join("equipment.json");
        fs::write(to, equipment.to_string()).expect("a file");

        let one_room = tests.join("../buildings/one-room");
        for name in ["building", "constructions", "rooms", "connections"] {
            let name = format!("{name}.json");
            fs::copy(one_room.join(&name), folders.building().join(&name)).expect("a copy");
        }
        let mut list = read_json(&one_room.join("equipment.json"));
        let heater = json!({
            "id": "heater-1",
            "name": "Own heater",
            "type": "own-heater",
            "room": "room-1",
            "position": { "x_m": 6, "y_m": 1, "z_m": 0 },
            "sizes": { "power": { "value": 2, "unit": "kW" } },
        });
        list["equipment"]
            .as_array_mut()
            .expect("a list")
            .push(heater);
        let to = folders.building().join("equipment.json");
        fs::write(to, list.to_string()).expect("a file");
        folders
    }

    pub fn equipment(&self) -> PathBuf {
        self.0.path().join("own-heater")
    }

    /// Where the program may write without becoming another one.
    pub fn data(&self) -> PathBuf {
        self.equipment().join("data")
    }

    pub fn building(&self) -> PathBuf {
        self.0.path().join("building")
    }

    /// The user's own folder. It is not there at first.
    pub fn user(&self) -> PathBuf {
        self.0.path().join("user")
    }

    /// As they are stored now.
    pub fn permissions(&self) -> Permissions {
        Permissions::in_folder(&self.user())
    }

    /// Lets every program of the building start.
    pub fn allow(&self) {
        let building = self.load().expect("a building without mistakes");
        let permissions = self.permissions();
        let programs = link::not_allowed(&building, &permissions).expect("programs");
        for (_, program) in programs {
            permissions.allow(&program).expect("it can be stored");
        }
    }

    pub fn load(&self) -> Result<Building, Vec<Problem>> {
        let mut library: Library = library();
        let (id, own_heater) = load(&self.equipment())?;
        library.insert(id, own_heater);
        file::load(&self.building(), &library)
    }

    pub fn start(&self) -> Clock<Simulation> {
        let building = self.load();
        Simulation::start(building.unwrap_or_else(|wrong| panic!("{wrong:#?}")))
    }

    /// What the program heard, if it wrote that to `log`.
    pub fn log(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.data().join("log")).expect("a log");
        let lines = text.lines();
        lines
            .map(|it| serde_json::from_str(it).expect("JSON"))
            .collect()
    }
}

/// The building at work. It ends when this is dropped.
pub struct Core {
    pub control: Control<Request>,
    pub port: u16,
    pub api: u16,
    /// Where each device answers to Modbus.
    pub addresses: Vec<(Id, SocketAddr)>,
    /// What the app has to allow programs with.
    pub allower: Allower,
    pub start_ms: i64,
    clock: Option<JoinHandle<()>>,
}

impl Core {
    /// Its program connects by itself.
    pub fn start(mode: Mode) -> Self {
        Self::start_in(&Folders::new(), mode)
    }

    pub fn start_in(folders: &Folders, mode: Mode) -> Self {
        folders.allow();
        Self::start_with_permissions(folders, mode)
    }

    /// Only with the permissions that are there.
    pub fn start_with_permissions(folders: &Folders, mode: Mode) -> Self {
        let mut clock = folders.start();
        let control = clock.control();
        control.set_mode(mode);
        let start = clock.simulated().building().start();
        let modbus = Servers::start(&[&Modbus::new(0)], clock.simulated(), control.clone());
        let modbus = modbus.expect("the servers should start");
        let book = modbus.address_book();
        let addresses = modbus.address_lists().iter();
        let addresses = addresses.map(|it| (it.device.clone(), (it.host, it.port).into()));
        let addresses = addresses.collect();
        let permissions = folders.permissions();
        let links = Links::start(clock.simulated(), control.clone(), 0, &permissions);
        let links = links.unwrap_or_else(|error| panic!("{error}"));
        let allower = links.allower();
        let port = links.awaited().first().map_or(0, |it| it.1);
        let key = Key::new(KEY).expect("a good key");
        let server = Server::start(control.clone(), key, book).expect("the server should start");
        let api = server.port();
        let clock = thread::spawn(move || {
            clock.run();
            drop((links, server, modbus));
        });
        Self {
            control,
            port,
            api,
            addresses,
            allower,
            start_ms: start.and_utc().timestamp_millis(),
            clock: Some(clock),
        }
    }

    pub fn step(&self) -> u64 {
        self.control.status().now.step()
    }

    pub fn time_ms(&self, step: u64) -> i64 {
        self.start_ms + step as i64 * STEP.as_millis() as i64
    }

    pub fn is_held(&self) -> bool {
        self.control.status().held_by == [HOLDER]
    }

    pub fn values(&self, id: &str) -> Values {
        let id = point(id);
        let (show, shown) = channel();
        let look = move |_, simulation: &Simulation| {
            let values = simulation.points().values(&id);
            show.send(values.expect("a point")).expect("a listener");
        };
        self.control.send(Request::Look(Box::new(look)));
        shown.recv_timeout(PATIENCE).expect("values")
    }

    pub fn change(&self, command: Command) {
        let (answer, answered) = channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("a listener"));
        self.control.send(Request::Change(command, answer));
        let outcome = answered.recv_timeout(PATIENCE).expect("an answer");
        outcome.expect("it should be accepted");
    }

    /// A program that is ready for the first step.
    pub fn program(&self) -> Played {
        let mut program = Played::connect(self.port);
        assert_eq!(program.hear().expect("a message")["type"], "hello");
        program.say(&json!({ "type": "ready", "version": 1 }));
        program
    }

    #[track_caller]
    pub fn assert_runs_on(&self) {
        let step = self.step();
        wait_for("the building runs on", || self.step() > step + 100);
    }

    /// The same in real time.
    #[track_caller]
    pub fn assert_runs_on_live(&self) {
        let step = self.step();
        wait_for("the building runs on", || self.step() > step + 2);
    }

    pub fn end(&mut self) {
        self.control.stop();
        if let Some(clock) = self.clock.take() {
            let ended = clock.join();
            assert!(ended.is_ok() || thread::panicking(), "the clock panicked");
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.end();
    }
}

/// A program that says what the test wants.
pub struct Played(BufReader<TcpStream>);

impl Played {
    pub fn connect(port: u16) -> Self {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("a connection");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        stream.set_nodelay(true).expect("a quick connection");
        Self(BufReader::new(stream))
    }

    pub fn say(&mut self, message: &Value) {
        self.say_line(&message.to_string());
    }

    pub fn say_line(&mut self, line: &str) {
        let sent = self.0.get_mut().write_all(format!("{line}\n").as_bytes());
        sent.expect("a connection");
    }

    pub fn ask_heater(&mut self, percent: f64) {
        self.say(&json!({ "type": "commands", "actuators": { "heater": percent } }));
    }

    /// `None` when the simulator has closed the connection.
    pub fn hear(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.0.read_line(&mut line) {
            Ok(0) => None,
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => None,
            Err(error) => panic!("nothing was said: {error}"),
            Ok(_) => Some(serde_json::from_str(&line).expect("JSON")),
        }
    }

    /// The time of the next step.
    #[track_caller]
    pub fn hear_step(&mut self) -> i64 {
        let message = self.hear().expect("a message");
        assert_eq!(message["type"], "step", "{message}");
        message["time_ms"].as_i64().expect("a time")
    }
}

/// Reads the local API, as the app does.
pub struct App(WebSocket<TcpStream>);

impl App {
    pub fn connect(port: u16) -> Self {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("a connection");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        let mut request = format!("ws://127.0.0.1:{port}")
            .into_client_request()
            .expect("a request");
        let offers = HeaderValue::from_str(&format!("{SUBPROTOCOL}, {KEY}")).expect("a header");
        let headers = request.headers_mut();
        headers.insert("Sec-WebSocket-Protocol", offers);
        Self(client(request, stream).expect("it may connect").0)
    }

    /// Sends a command. The error says why it was refused.
    pub fn ask(&mut self, command: &Value) -> Result<(), String> {
        let message = json!({ "id": 1, "command": command }).to_string();
        self.0.send(Message::text(message)).expect("a connection");
        loop {
            let Message::Text(text) = self.0.read().expect("a message") else {
                continue;
            };
            let message: Value = serde_json::from_str(&text).expect("JSON");
            match message["type"].as_str() {
                Some("accepted") => return Ok(()),
                Some("refused") => {
                    return Err(message["reason"].as_str().expect("a reason").to_owned());
                }
                _ => {}
            }
        }
    }

    /// The programs in the first state for which `is_it` holds.
    #[track_caller]
    pub fn program_where(&mut self, is_it: impl Fn(&Value) -> bool) -> Value {
        let begun = real_time();
        while begun.elapsed() < PATIENCE {
            let Message::Text(text) = self.0.read().expect("a message") else {
                continue;
            };
            let message: Value = serde_json::from_str(&text).expect("JSON");
            let program = &message["programs"][0];
            if message["type"] == "state" && is_it(program) {
                return program.clone();
            }
        }
        panic!("this never happened");
    }

    /// Where the program of this equipment must connect, as soon as there is one.
    #[track_caller]
    pub fn port_of(&mut self, equipment: &str) -> u16 {
        let begun = real_time();
        while begun.elapsed() < PATIENCE {
            let Message::Text(text) = self.0.read().expect("a message") else {
                continue;
            };
            let message: Value = serde_json::from_str(&text).expect("JSON");
            let mut programs = message["programs"].as_array().into_iter().flatten();
            if let Some(program) = programs.find(|it| it["equipment"] == equipment) {
                let port = program["port"].as_u64().expect("a port");
                return port.try_into().expect("a port");
            }
        }
        panic!("{equipment} never got a program");
    }

    /// The devices that do not answer, in the next state.
    pub fn silent(&mut self) -> Value {
        loop {
            let Message::Text(text) = self.0.read().expect("a message") else {
                continue;
            };
            let mut message: Value = serde_json::from_str(&text).expect("JSON");
            if message["type"] == "state" {
                return message["silent"].take();
            }
        }
    }

    #[track_caller]
    pub fn wait_for_state(&mut self, state: &str) -> Value {
        self.program_where(|it| it["state"] == state)
    }
}

/// Runs the building with the test program, and returns every value of every point
/// after each step. `watch` runs at the same time, and is given the port where the
/// simulator waits for a program.
pub fn record(
    folders: &Folders,
    mode: Mode,
    time: Duration,
    watch: impl FnOnce(&Control<Request>, u16) + Send,
) -> String {
    folders.allow();
    let mut clock = folders.start();
    let control = clock.control();
    let links = Links::start(
        clock.simulated(),
        control.clone(),
        0,
        &folders.permissions(),
    );
    let links = links.expect("a program");
    let port = links.awaited().first().map_or(0, |it| it.1);
    let points = clock.simulated().points();
    let channels = points.iter().flat_map(|(device, spec, values)| {
        let id = PointId::new(device.clone(), spec.value.id.clone());
        let versions = [
            values.commanded.map(|_| "commanded"),
            values.true_value.map(|_| "true"),
            values.measured.map(|_| "measured"),
        ];
        let versions = versions.into_iter().flatten();
        versions.map(move |it| format!("{id}:{it}").parse::<Channel>().expect("a channel"))
    });
    let interval = Interval::from_seconds(STEP.as_secs_f64()).expect("an interval");
    let mut recorder = Recorder::new(points, channels, interval).expect("a recorder");
    control.set_mode(mode);
    thread::scope(|scope| {
        scope.spawn(|| watch(&control, port));
        for step in 0..=steps_in(time) {
            clock.run_until(step);
            recorder.record(control.status().now, clock.simulated().points());
        }
        drop(links);
    });
    let mut data = Vec::new();
    recorder.write_csv(&mut data).expect("it fits in memory");
    String::from_utf8(data).expect("text")
}
