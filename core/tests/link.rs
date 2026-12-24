//! The equipment link: with programs that are played here, and with
//! `programs/own_heater.rs`, which runs as a program of its own.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command as Program, Stdio};
use std::sync::LazyLock;
use std::sync::mpsc::channel;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bsim_core::api::{Key, SUBPROTOCOL, Server};
use bsim_core::clock::{Clock, Control, Mode, STEP, Speed, steps_in};
use bsim_core::equipment::{Library, library, load};
use bsim_core::link::{Links, TIME_TO_END};
use bsim_core::model::commands::Edit;
use bsim_core::model::values::Value as PointValue;
use bsim_core::model::{Building, Id, Problem, file};
use bsim_core::points::{PointId, Values};
use bsim_core::recorder::{Channel, Interval, Recorder};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Message, WebSocket, client};

const KEY: &str = "a-key-for-tests-with-40-characters-in-it";
const HEATER: &str = "heater-1/heater";
const ROOM: &str = "heater-1/room-temperature";
const HOLDER: &str = "the program of heater-1";
const MINUTE: Duration = Duration::from_secs(60);

/// The steps from one round of the heater to the next.
const ROUND: u64 = 2;

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(30);

#[expect(clippy::disallowed_methods, reason = "the test measures real time")]
fn real_time() -> Instant {
    Instant::now()
}

/// Waits until it is so. Fails after a generous time.
#[track_caller]
fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = real_time();
    while !is_so() {
        assert!(begun.elapsed() < PATIENCE, "this never happened: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

// The equipment and the building.

/// The test program, which is built first if needed. Cargo does not do that for
/// the test of a single file.
static OWN_HEATER: LazyLock<PathBuf> = LazyLock::new(|| {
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
struct Folders(TempDir);

impl Folders {
    /// With a program that has to connect by itself.
    fn new() -> Self {
        Self::with(|_| {})
    }

    /// With a program that the simulator starts from the equipment folder.
    fn with_program(arguments: &[&str]) -> Self {
        let folders = Self::with(|equipment| {
            // Without the ending that it has on Windows.
            let mut command = vec!["controller"];
            command.extend(arguments);
            equipment["controller"]["program"]["command"] = json!(command);
        });
        let name = format!("controller{}", std::env::consts::EXE_SUFFIX);
        fs::copy(&*OWN_HEATER, folders.equipment().join(name)).expect("a copy");
        folders
    }

    fn with(change: impl FnOnce(&mut Value)) -> Self {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR"));
        let folders = Self(TempDir::new().expect("a temporary folder"));
        for folder in [folders.equipment(), folders.building()] {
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

    fn equipment(&self) -> PathBuf {
        self.0.path().join("own-heater")
    }

    fn building(&self) -> PathBuf {
        self.0.path().join("building")
    }

    fn load(&self) -> Result<Building, Vec<Problem>> {
        let mut library: Library = library();
        let (id, own_heater) = load(&self.equipment())?;
        library.insert(id, own_heater);
        file::load(&self.building(), &library)
    }

    fn start(&self) -> Clock<Simulation> {
        let building = self.load();
        Simulation::start(building.unwrap_or_else(|wrong| panic!("{wrong:#?}")))
    }

    /// What the program heard, if it wrote that to `log`.
    fn log(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.equipment().join("log")).expect("a log");
        let lines = text.lines();
        lines
            .map(|it| serde_json::from_str(it).expect("JSON"))
            .collect()
    }
}

/// The building at work. It ends when this is dropped.
struct Core {
    control: Control<Request>,
    port: u16,
    api: u16,
    start_ms: i64,
    clock: Option<JoinHandle<()>>,
}

impl Core {
    /// Its program connects by itself.
    fn start(mode: Mode) -> Self {
        Self::start_in(&Folders::new(), mode)
    }

    fn start_in(folders: &Folders, mode: Mode) -> Self {
        let mut clock = folders.start();
        let control = clock.control();
        control.set_mode(mode);
        let start = clock.simulated().building().start();
        let links = Links::start(clock.simulated(), control.clone(), 0);
        let links = links.unwrap_or_else(|error| panic!("{error}"));
        let port = links.awaited().first().map_or(0, |it| it.1);
        let key = Key::new(KEY).expect("a good key");
        let server = Server::start(control.clone(), key).expect("the server should start");
        let api = server.port();
        let clock = thread::spawn(move || {
            clock.run();
            drop((links, server));
        });
        Self {
            control,
            port,
            api,
            start_ms: start.and_utc().timestamp_millis(),
            clock: Some(clock),
        }
    }

    fn step(&self) -> u64 {
        self.control.status().now.step()
    }

    fn time_ms(&self, step: u64) -> i64 {
        self.start_ms + step as i64 * STEP.as_millis() as i64
    }

    fn is_held(&self) -> bool {
        self.control.status().held_by == [HOLDER]
    }

    fn values(&self, id: &str) -> Values {
        let id = point(id);
        let (show, shown) = channel();
        let look = move |_, simulation: &Simulation| {
            let values = simulation.points().values(&id);
            show.send(values.expect("a point")).expect("a listener");
        };
        self.control.send(Request::Look(Box::new(look)));
        shown.recv_timeout(PATIENCE).expect("values")
    }

    fn change(&self, command: Command) {
        let (answer, answered) = channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("a listener"));
        self.control.send(Request::Change(command, answer));
        let outcome = answered.recv_timeout(PATIENCE).expect("an answer");
        outcome.expect("it should be accepted");
    }

    /// A program that is ready for the first step.
    fn program(&self) -> Played {
        let mut program = Played::connect(self.port);
        assert_eq!(program.hear().expect("a message")["type"], "hello");
        program.say(&json!({ "type": "ready", "version": 1 }));
        program
    }

    #[track_caller]
    fn assert_runs_on(&self) {
        let step = self.step();
        wait_for("the building runs on", || self.step() > step + 100);
    }

    fn end(&mut self) {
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
struct Played(BufReader<TcpStream>);

impl Played {
    fn connect(port: u16) -> Self {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("a connection");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        stream.set_nodelay(true).expect("a quick connection");
        Self(BufReader::new(stream))
    }

    fn say(&mut self, message: &Value) {
        self.say_line(&message.to_string());
    }

    fn say_line(&mut self, line: &str) {
        let sent = self.0.get_mut().write_all(format!("{line}\n").as_bytes());
        sent.expect("a connection");
    }

    fn ask_heater(&mut self, percent: f64) {
        self.say(&json!({ "type": "commands", "actuators": { "heater": percent } }));
    }

    /// `None` when the simulator has closed the connection.
    fn hear(&mut self) -> Option<Value> {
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
    fn hear_step(&mut self) -> i64 {
        let message = self.hear().expect("a message");
        assert_eq!(message["type"], "step", "{message}");
        message["time_ms"].as_i64().expect("a time")
    }
}

/// Reads the local API, as the app does.
struct App(WebSocket<TcpStream>);

impl App {
    fn connect(port: u16) -> Self {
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

    /// The programs in the first state for which `is_it` holds.
    #[track_caller]
    fn program_where(&mut self, is_it: impl Fn(&Value) -> bool) -> Value {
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

    #[track_caller]
    fn wait_for_state(&mut self, state: &str) -> Value {
        self.program_where(|it| it["state"] == state)
    }
}

// Starting and ending.

#[test]
fn the_building_waits_for_a_program_that_is_started_by_hand() {
    let mut core = Core::start(Mode::Batch);
    let mut app = App::connect(core.api);
    let waiting = app.wait_for_state("waiting-to-connect");
    assert_eq!(waiting["equipment"], "heater-1");
    assert_eq!(waiting["port"], core.port);
    thread::sleep(Duration::from_millis(100));
    assert!(core.is_held() && core.step() == 0);

    let mut program = Played::connect(core.port);
    let hello = json!({
        "type": "hello",
        "version": 1,
        "equipment": "heater-1",
        "step_s": 1.0,
        "sensors": [
            { "id": "power", "unit": "kW", "min": 0.0, "max": 10.0 },
            { "id": "room-temperature", "unit": "°C", "min": 0.0, "max": 50.0 },
        ],
        "actuators": [{ "id": "heater", "unit": "%", "min": 0.0, "max": 100.0 }],
    });
    assert_eq!(program.hear(), Some(hello));
    program.say(&json!({ "type": "ready", "version": 1 }));
    for round in 0..100 {
        assert_eq!(program.hear_step(), core.time_ms(round * ROUND));
        assert!(core.is_held() && core.step() == round * ROUND);
        program.ask_heater(0.0);
    }
    app.wait_for_state("in-step");

    // A program at a breakpoint.
    program.hear_step();
    app.wait_for_state("waiting-for-answer");
    program.ask_heater(0.0);
    program.hear_step();
    app.wait_for_state("in-step");

    let ending = thread::spawn(move || {
        assert_eq!(program.hear(), Some(json!({ "type": "stop" })));
        program.say(&json!({ "type": "done" }));
        assert_eq!(program.hear(), None);
    });
    core.end();
    ending.join().expect("the program was told to stop");
}

#[test]
fn only_this_computer_can_reach_the_link() {
    let core = Core::start(Mode::Paused);
    // Another address of this computer, which a server for everyone would have.
    let other = (Ipv4Addr::new(127, 0, 0, 2), core.port).into();
    assert!(TcpStream::connect_timeout(&other, Duration::from_secs(1)).is_err());
    core.program();
}

#[test]
fn the_simulator_starts_the_program_in_the_equipment_folder_and_ends_it() {
    let folders = Folders::with_program(&["--log", "log"]);
    let mut core = Core::start_in(&folders, Mode::Batch);
    let end = steps_in(10 * MINUTE);
    wait_for("ten minutes", || core.step() >= end);
    core.end();
    let log = folders.log();
    assert_eq!(log[0]["type"], "hello");
    assert_eq!(log[1]["time_ms"], core.start_ms);
    assert_eq!(log.last(), Some(&json!({ "type": "stop" })));
    // A program that runs cannot be removed on Windows.
    folders.0.close().expect("nothing uses the folder any more");
}

#[test]
fn a_program_that_does_not_stop_is_ended() {
    let folders = Folders::with_program(&["--pause", "3", "60"]);
    let mut core = Core::start_in(&folders, Mode::Batch);
    App::connect(core.api).wait_for_state("waiting-for-answer");
    let begun = real_time();
    core.end();
    let time = begun.elapsed();
    assert!(time < 2 * TIME_TO_END + Duration::from_secs(5), "{time:?}");
    folders.0.close().expect("nothing uses the folder any more");
}

#[test]
fn a_program_that_is_not_there_is_named() {
    let folders = Folders::with(|equipment| {
        equipment["controller"]["program"]["command"] = json!(["no-such-program"]);
    });
    let clock = folders.start();
    let links = Links::start(clock.simulated(), clock.control(), 0);
    let error = links.err().expect("it cannot start").to_string();
    let expected = "cannot start \"no-such-program\", the program of heater-1: ";
    assert!(error.starts_with(expected), "{error}");
}

#[test]
fn when_a_program_leaves_the_building_goes_on_and_another_can_come() {
    let core = Core::start(Mode::Batch);
    let mut app = App::connect(core.api);
    let mut first = core.program();
    first.hear_step();
    first.ask_heater(30.0);
    first.hear_step();
    drop(first);
    app.wait_for_state("gone");
    core.assert_runs_on();
    assert_eq!(core.control.status().held_by, [""; 0]);
    assert_eq!(
        core.values(HEATER).commanded,
        Some(PointValue::Number(30.0))
    );

    let mut second = core.program();
    let time = second.hear_step();
    assert!(core.is_held());
    assert_eq!(time, core.time_ms(core.step()));
    assert_eq!(
        core.step() % ROUND,
        0,
        "rounds are always at the same times"
    );
    app.wait_for_state("in-step");
}

#[test]
fn a_program_starts_anew_when_its_equipment_comes_back() {
    let core = Core::start(Mode::Batch);
    let mut program = core.program();
    let last = program.hear_step();
    core.change(Command::Edit(Edit::Remove {
        equipment: id("heater-1"),
    }));
    // Its answer comes too late.
    program.ask_heater(80.0);
    core.assert_runs_on();
    core.change(Command::Undo);
    assert_eq!(program.hear(), Some(json!({ "type": "reset" })));
    program.say(&json!({ "type": "done" }));
    assert!(program.hear_step() > last);
    assert_eq!(core.values(HEATER).commanded, Some(PointValue::Number(0.0)));
    App::connect(core.api).wait_for_state("in-step");
}

// In step.

/// Runs the building with the test program, and returns every value of every point
/// after each step.
fn record(
    folders: &Folders,
    mode: Mode,
    time: Duration,
    watch: impl FnOnce(&Control<Request>) + Send,
) -> String {
    let mut clock = folders.start();
    let control = clock.control();
    let links = Links::start(clock.simulated(), control.clone(), 0).expect("a program");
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
        scope.spawn(|| watch(&control));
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

#[test]
fn time_stands_still_while_the_program_pauses_for_10_seconds() {
    const PAUSE: Duration = Duration::from_secs(10);
    const PAUSED_AT: u64 = 20;
    let time = 2 * MINUTE;
    let fast = Mode::Fast(Speed::new(60.0).expect("a speed"));

    let paused = Folders::with_program(&["--log", "log", "--pause", "20", "10"]);
    let with_pause = record(&paused, fast, time, |control| {
        let step = PAUSED_AT * ROUND;
        wait_for("the pause", || control.status().now.step() == step);
        let begun = real_time();
        while control.status().now.step() == step {
            assert!(begun.elapsed() < PATIENCE, "it never went on");
            thread::sleep(Duration::from_millis(1));
        }
        let stood_still = begun.elapsed();
        assert!(stood_still >= PAUSE.mul_f64(0.99), "{stood_still:?}");
        assert!(
            stood_still < PAUSE + Duration::from_secs(5),
            "{stood_still:?}"
        );
    });

    // The program was told every round, also right after the pause.
    let log = paused.log();
    let steps = log.iter().filter(|it| it["type"] == "step");
    let times: Vec<_> = steps
        .map(|it| it["time_ms"].as_i64().expect("a time"))
        .collect();
    assert!(times.len() as u64 >= time.as_secs(), "{}", times.len());
    assert!(
        times.windows(2).all(|it| it[1] == it[0] + 1_000),
        "{times:?}"
    );

    // Nothing in the building noticed.
    let without = Folders::with_program(&[]);
    assert!(record(&without, Mode::Batch, time, |_| {}) == with_pause);
}

#[test]
fn two_runs_with_the_same_program_give_identical_data() {
    let run = || {
        let folders = Folders::with_program(&["--log", "log"]);
        let data = record(&folders, Mode::Batch, 60 * MINUTE, |_| {});
        (data, folders.log())
    };
    let (first, second) = (run(), run());
    assert!(first == second, "the runs differ");

    // The program really did something, with all of its own numbers.
    let steps = first.1.iter().filter(|it| it["type"] == "step");
    let positions = steps.map(|it| it["positions"]["heater"].as_f64().expect("a position"));
    let mut positions: Vec<_> = positions.map(|it| it as i64).collect();
    positions.sort_unstable();
    positions.dedup();
    assert!(positions.len() > 20, "{positions:?}");
}

#[test]
fn the_program_gets_only_measured_values_and_its_actuator_takes_its_travel_time() {
    const ROUNDS: u64 = 90;
    let core = Core::start(Mode::Batch);
    let mut program = core.program();
    let number = |value: Option<PointValue>| match value {
        Some(PointValue::Number(number)) => number,
        other => panic!("not a number: {other:?}"),
    };
    let mut different = BTreeMap::from([(ROOM, 0), ("heater-1/power", 0), (HEATER, 0)]);
    for round in 0..ROUNDS {
        let message = program.hear().expect("a message");
        let values = different.keys().map(|it| (*it, core.values(it)));
        let values: BTreeMap<_, _> = values.collect();
        // Every field of the message, so nothing else can be in it.
        let expected = json!({
            "type": "step",
            "time_ms": core.time_ms(round * ROUND),
            "sensors": {
                "power": number(values["heater-1/power"].measured),
                "room-temperature": number(values[ROOM].measured),
            },
            "positions": { "heater": number(values[HEATER].measured) },
        });
        assert_eq!(message, expected);
        for (id, count) in &mut different {
            *count += u32::from(values[id].measured != values[id].true_value);
        }

        // 100% takes 60 s, however soon it is asked for.
        let position = number(values[HEATER].true_value);
        let seconds = (round * ROUND) as f64 * STEP.as_secs_f64();
        let on_its_way = (seconds / 60.0 * 100.0).min(100.0);
        assert!(
            (position - on_its_way).abs() < 1e-6,
            "{position} at {seconds} s"
        );
        program.ask_heater(100.0);
    }
    // The sensors are not exact, so the true values would have looked different.
    assert!(different.values().all(|it| *it > 20), "{different:?}");
}

// Mistakes.

#[test]
fn a_wrong_message_names_the_field_and_does_not_stop_the_building() {
    let core = Core::start(Mode::Batch);
    let mut app = App::connect(core.api);
    let mut program = core.program();
    program.hear_step();
    program.ask_heater(40.0);
    let commands = |actuators: Value| json!({ "type": "commands", "actuators": actuators });
    for (wrong, field, message) in [
        (
            commands(json!({ "heater": 101 })),
            "actuators.heater",
            "101 % is outside the range 0 to 100 %",
        ),
        (
            commands(json!({ "heater": "hot" })),
            "actuators.heater",
            "must be a number in %",
        ),
        (
            commands(json!({ "heater": true })),
            "actuators.heater",
            "must be a number, not true",
        ),
        (
            commands(json!({ "haeter": 50 })),
            "actuators.haeter",
            "there is no such actuator. Known: heater",
        ),
        // Nothing of a wrong message is used.
        (
            commands(json!({ "heater": 90, "valve": 1 })),
            "actuators.valve",
            "there is no such actuator. Known: heater",
        ),
        (
            commands(json!([50])),
            "actuators",
            "must be an object with a number for each actuator",
        ),
        (json!({ "type": "commands" }), "actuators", "is missing"),
        (
            json!({ "type": "commands", "actuators": {}, "time": 1 }),
            "time",
            "is not known here",
        ),
        (
            json!({ "type": "done" }),
            "type",
            "must be \"commands\" here",
        ),
        (
            json!({ "actuators": { "heater": 90 } }),
            "type",
            "is missing",
        ),
    ] {
        let time = program.hear_step();
        program.say(&wrong);
        let error = json!({ "type": "error", "field": field, "message": message });
        assert_eq!(program.hear(), Some(error), "{wrong}");
        // The next round comes as always, with the last good command.
        assert_eq!(program.hear_step(), time + 1_000);
        assert_eq!(
            core.values(HEATER).commanded,
            Some(PointValue::Number(40.0))
        );
        let shown = json!({ "field": field, "message": message });
        app.program_where(|it| it["problem"] == shown);
        program.ask_heater(40.0);
    }

    for wrong in ["heater=50", "{\"type\": \"commands\"", "", "[]"] {
        program.hear_step();
        program.say_line(wrong);
        let error = program.hear().expect("a message");
        assert_eq!(
            (&error["type"], error.get("field")),
            (&json!("error"), None)
        );
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|it| it.contains("JSON")),
            "{error}"
        );
    }

    // Nobody can tell where the next message would start.
    program.hear_step();
    program.say_line(&"x".repeat(100_000));
    let error = program.hear().expect("a message");
    assert_eq!(error["message"], "a line can have 65536 bytes at most");
    core.assert_runs_on();
}

#[test]
fn a_program_with_another_version_is_told_so_and_one_that_fits_is_waited_for() {
    let core = Core::start(Mode::Batch);
    for (wrong, field) in [
        (json!({ "type": "ready", "version": 2 }), "version"),
        (json!({ "type": "ready" }), "version"),
        (json!({ "type": "hello", "version": 1 }), "type"),
    ] {
        let mut program = Played::connect(core.port);
        program.hear();
        program.say(&wrong);
        let error = program.hear().expect("a message");
        assert_eq!(
            (&error["type"], &error["field"]),
            (&json!("error"), &json!(field))
        );
        assert_eq!(program.hear(), None);
    }
    assert_eq!(core.step(), 0);
    core.program().hear_step();
}

#[test]
fn mistakes_in_the_description_are_named() {
    #[track_caller]
    fn assert_problem(change: impl FnOnce(&mut Value), field: &str, message: &str) {
        let problems = Folders::with(change).load().expect_err("it has a mistake");
        let found = problems
            .iter()
            .any(|it| it.field == field && it.message.contains(message));
        assert!(found, "{problems:#?}");
    }
    let function = json!({
        "id": "follow", "type": "follow", "reads": {}, "writes": {},
    });
    assert_problem(
        |it| it["controller"]["functions"] = json!([function]),
        "controller.functions",
        "the program takes their place",
    );
    assert_problem(
        |it| it["controller"] = json!({ "interval_s": 1 }),
        "controller",
        "\"functions\" or a \"program\"",
    );
    for command in [json!([]), json!([""])] {
        assert_problem(
            |it| it["controller"]["program"]["command"] = command,
            "controller.program.command",
            "must name a program",
        );
    }
    assert_problem(
        |it| it["controller"]["program"]["comand"] = json!(["controller"]),
        "controller.program.comand",
        "unknown field",
    );
    let setpoint =
        json!({ "setpoint": { "id": "on", "kind": "switch", "start": { "value": true } } });
    let status = json!({ "status": { "id": "on", "kind": "switch" } });
    for (point, field, message) in [
        (
            setpoint,
            "points[2].setpoint.id",
            "cannot hear of a setpoint",
        ),
        (status, "points[2].status.id", "cannot report a status"),
    ] {
        assert_problem(
            |it| it["points"].as_array_mut().expect("a list").push(point),
            field,
            message,
        );
    }
}

// The program.

#[test]
fn serve_says_where_a_program_must_connect() {
    let folders = Folders::new();
    let mut serve = Program::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("serve")
        .arg(folders.building())
        .arg("--equipment")
        .arg(folders.equipment())
        // Another building may run on this computer.
        .args(["--modbus-port", "0", "--link-port", "0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("bsim-core should start");
    let mut stdin = serve.stdin.take().expect("standard input");
    writeln!(stdin, "{KEY}").expect("the key should be taken");
    let stdout = BufReader::new(serve.stdout.take().expect("standard output"));
    let mut lines = stdout.lines().map(|it| it.expect("a line"));
    let start = "heater-1 equipment-link 127.0.0.1:";
    let port = lines.find_map(|it| it.strip_prefix(start)?.parse().ok());
    let mut program = Played::connect(port.expect("a port"));
    program.hear();
    program.say(&json!({ "type": "ready", "version": 1 }));
    program.hear_step();

    // The app is gone.
    drop(stdin);
    assert_eq!(program.hear(), Some(json!({ "type": "stop" })));
    program.say(&json!({ "type": "done" }));
    assert!(serve.wait().expect("a status").success());
}
