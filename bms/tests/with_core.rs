//! The BMS with a real building: both programs run, and the test looks at the
//! truth over the local API of the core, which the BMS cannot see. What the BMS
//! itself knows comes from its own API.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use common::Client;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Message, WebSocket, client};

const APP_KEY: &str = "a-key-for-tests-with-40-characters-in-it";
const BMS_KEY: &str = "another-key-for-the-bms-with-many-characters";

const ROOM: &str = "room-unit-1/room-temperature";
const ROOM_SETPOINT: &str = "room-unit-1/setpoint";
const SETPOINT: &str = "ahu-1/supply-air-setpoint";
const AUTO: &str = "ahu-1/auto";
const RUNNING: &str = "ahu-1/running";
const FROST_ALARM: &str = "ahu-1/frost-alarm";

/// How the clock of the building moves.
static LIVE: LazyLock<Value> = LazyLock::new(|| json!({ "type": "live" }));
static AT_600X: LazyLock<Value> = LazyLock::new(|| json!({ "type": "fast", "speed": 600 }));
/// The BMS gets the same time in every mode, so a short test can be quicker still.
static BATCH: LazyLock<Value> = LazyLock::new(|| json!({ "type": "batch" }));

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(30);

/// Longer than the longest test, so that one that waits in vain ends.
const LONGEST: Duration = Duration::from_secs(20 * 60);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The core, which is built first if needed. This package may not depend on it, or
/// Cargo would do that.
static CORE: LazyLock<PathBuf> = LazyLock::new(|| {
    let folder = Path::new(env!("CARGO_BIN_EXE_bsim-bms"));
    let folder = folder.parent().expect("a folder");
    let mut build = Command::new(env!("CARGO"));
    // With --package, Cargo would build most crates a second time, with fewer features.
    build.args(["build", "--workspace", "--bin", "bsim-core"]);
    // The program of a heater, for the test of one that fails.
    build.args(["--example", "own-heater"]);
    build
        .arg("--manifest-path")
        .arg(repository().join("Cargo.toml"));
    let target = folder.parent().expect("the folder of all builds");
    build.arg("--target-dir").arg(target);
    if folder.ends_with("release") {
        build.arg("--release");
    }
    let output = build.output().expect("cargo should start");
    assert!(output.status.success(), "{output:?}");
    folder.join(format!("bsim-core{}", std::env::consts::EXE_SUFFIX))
});

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

fn write_json(path: &Path, content: &Value) {
    fs::write(path, content.to_string()).unwrap_or_else(|error| panic!("{path:?}: {error}"));
}

/// The JSON files in `from`, which has no folders that matter.
fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("a folder");
    for file in fs::read_dir(from).expect("a folder") {
        let path = file.expect("a file").path();
        if path.extension().is_some_and(|it| it == "json") {
            let name = path.file_name().expect("a name");
            fs::copy(&path, to.join(name)).expect("a copy");
        }
    }
}

/// Ends the program when it is dropped.
struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A building with its BMS, each as a program of its own. It is `buildings/one-room`,
/// unless the test says something else.
struct Building {
    /// `None` until it is started.
    bms: Option<Program>,
    /// The port of the local API of the BMS.
    bms_port: u16,
    _core: Program,
    /// The core ends when this is closed.
    _core_stdin: ChildStdin,
    app: WebSocket<TcpStream>,
    /// Every point with all its values.
    points: BTreeMap<String, Value>,
    /// All that anyone has changed, the oldest first.
    activity: Vec<Value>,
    /// The simulated date and time.
    time: String,
    folder: TempDir,
}

impl Building {
    /// Starts at the simulated time `start`, and stands still when the BMS follows it. The room is at 21 °C, and it is −10 °C outdoors.
    fn start(start: &str) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        Self::start_in(folder, start, None)
    }

    /// `templates/office` with the real weather that begins on the day `from`.
    fn start_office(start: &str, from: &str) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        Self::start_copy(folder, "templates/office", start, None, |building| {
            building["weather"]["from"] = json!(from);
        })
    }

    /// The same with an electric heater, whose controller is a program that fails
    /// after `rounds` simulated seconds.
    fn start_with_own_heater(start: &str, rounds: u32) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let equipment = folder.path().join("own-heater");
        fs::create_dir(&equipment).expect("a folder");
        let fixture = repository().join("core/tests/fixtures/own-heater/equipment.json");
        let mut heater = read_json(&fixture);
        let command = json!(["controller", "--crash", rounds.to_string()]);
        heater["controller"]["program"]["command"] = command;
        write_json(&equipment.join("equipment.json"), &heater);
        let program = |name| format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let built = CORE.with_file_name("examples").join(program("own-heater"));
        fs::copy(built, equipment.join(program("controller"))).expect("a copy");
        Self::start_in(folder, start, Some(&equipment))
    }

    /// The same with the heater from the examples that is a Modbus server by itself.
    /// Gives the port where that is, too.
    fn start_with_modbus_heater(start: &str) -> (Self, u16) {
        const NAME: &str = "smart-heater-modbus";
        let folder = tempfile::tempdir().expect("a folder");
        let example = repository().join("examples/python/smart_heater_modbus");
        let equipment = folder.path().join(NAME);
        fs::create_dir(&equipment).expect("a folder");
        // Another building with the example may run on this computer.
        let port = free_port();
        for file in fs::read_dir(example.join(NAME)).expect("the example") {
            let path = file.expect("a file").path();
            if path.is_dir() {
                // What Python has kept of an earlier run.
                continue;
            }
            let mut text = fs::read_to_string(&path).expect("text");
            text = text.replace("5101", &port.to_string());
            if cfg!(not(windows)) {
                // As the README says for macOS.
                text = text.replace("\"python\"", "\"python3\"");
            }
            let to = equipment.join(path.file_name().expect("a name"));
            fs::write(to, text).expect("a copy");
        }
        (Self::start_in(folder, start, Some(&equipment)), port)
    }

    /// The same, but every device only speaks OPC UA.
    fn start_over_opc_ua(start: &str) -> Self {
        let one_room = repository().join("buildings/one-room");
        // The changes come before the copy that runs.
        let changed = tempfile::tempdir().expect("a folder");
        let project = changed.path().join("bms");
        copy_folder(&one_room, changed.path());
        copy_folder(&one_room.join("bms"), &project);
        let file = changed.path().join("equipment.json");
        let mut list = read_json(&file);
        for equipment in list["equipment"].as_array_mut().expect("a list") {
            if ["ahu-1", "room-unit-1"]
                .map(Value::from)
                .contains(&equipment["id"])
            {
                equipment["protocols"] = json!(["opc-ua"]);
            }
        }
        write_json(&file, &list);
        let output = Command::new(&*CORE)
            .env("BSIM_USER_FOLDER", changed.path().join("user"))
            .arg("addresses")
            .arg(changed.path())
            .arg("--for-bms")
            .arg(project.join("devices"))
            .output()
            .expect("bsim-core should start");
        assert!(output.status.success(), "{output:?}");
        let folder = tempfile::tempdir().expect("a folder");
        let original = changed.path().to_str().expect("text");
        Self::start_copy(folder, original, start, None, |_| {})
    }

    /// With one heater of the type in the folder `heater`, if there is one.
    fn start_in(folder: TempDir, start: &str, heater: Option<&Path>) -> Self {
        Self::start_copy(folder, "buildings/one-room", start, heater, |building| {
            let outdoors = &building["settings"]["outdoor-temperature"]["value"];
            assert_eq!(outdoors, -10);
        })
    }

    /// Runs a copy of the building in `original`, after `change` of its
    /// `building.json`.
    fn start_copy(
        folder: TempDir,
        original: &str,
        start: &str,
        heater: Option<&Path>,
        change: impl FnOnce(&mut Value),
    ) -> Self {
        let original = repository().join(original);
        copy_folder(&original, folder.path());
        let file = folder.path().join("building.json");
        let mut building = read_json(&file);
        building["start"] = json!(start);
        change(&mut building);
        write_json(&file, &building);
        let project = folder.path().join("bms");
        copy_folder(&original.join("bms"), &project);
        copy_folder(&original.join("bms/devices"), &project.join("devices"));
        let core = || {
            let mut core = Command::new(&*CORE);
            if let Some(heater) = heater {
                core.arg("--equipment").arg(heater);
            }
            // Not the permissions of the person who runs the test.
            core.env("BSIM_USER_FOLDER", folder.path().join("user"));
            core
        };
        if let Some(heater) = heater {
            let type_id = heater.file_name().expect("a name");
            add_own_heater(folder.path(), &type_id.to_string_lossy());
            let run = |command: &str, options: &[&str]| {
                let output = core()
                    .arg(command)
                    .arg(folder.path())
                    .args(options)
                    .output();
                let output = output.expect("bsim-core should start");
                assert!(output.status.success(), "{output:?}");
            };
            run("allow", &["--yes"]);
            let devices = project.join("devices").display().to_string();
            run("addresses", &["--out", &devices]);
        }

        let mut core = core()
            .arg("serve")
            .arg(folder.path())
            // Another building may run on this computer.
            .args([
                "--followers",
                "--modbus-port",
                "0",
                "--bacnet-port",
                "0",
                "--opcua-port",
                "0",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map(Program)
            .expect("bsim-core should start");
        let mut core_stdin = core.0.stdin.take().expect("standard input");
        writeln!(core_stdin, "{APP_KEY}\n{BMS_KEY}").expect("the keys should be taken");
        let stdout = core.0.stdout.take().expect("standard output");
        let mut lines = BufReader::new(stdout).lines();
        let mut line = || lines.next().expect("a line").expect("text");
        let app = connect(line().parse().expect("the port of the local API"));
        let followers = line();

        let devices = fs::read_dir(project.join("devices")).expect("a folder");
        let files = devices.map(|it| it.expect("a file").path());
        let files = files.filter(|it| it.extension().is_some_and(|it| it == "json"));
        let lists = files.map(|file| {
            let list = read_json(&file);
            let of = |key: &str| list[key].as_str().expect("text").to_owned();
            // For example `ahu-1 modbus-tcp 127.0.0.1:5021`, and with BACnet the number of
            // the device after that.
            let start = format!("{} {} 127.0.0.1:", of("device"), of("protocol"));
            (start, (file, list))
        });
        let mut lists: BTreeMap<_, _> = lists.collect();
        while !lists.is_empty() {
            let line = line();
            let (host, rest) = line.split_once(':').expect("an address");
            // The BMS uses one protocol of each device, and it may have more.
            let Some((file, mut list)) = lists.remove(&format!("{host}:")) else {
                continue;
            };
            let port = rest.split(' ').next().expect("a port");
            list["port"] = json!(port.parse::<u16>().expect("a port"));
            write_json(&file, &list);
        }

        let mut building = Self {
            bms: None,
            bms_port: 0,
            _core: core,
            _core_stdin: core_stdin,
            app,
            points: BTreeMap::new(),
            activity: Vec::new(),
            time: String::new(),
            folder,
        };
        // It runs in real time from its start.
        building.set_mode(&json!({ "type": "paused" }));
        building.look_until("the building stands still", |_, state| {
            state["mode"]["type"] == "paused"
        });
        let (bms, port) = start_bms(&project, &followers);
        building.bms = Some(bms);
        building.bms_port = port;
        building
    }

    fn set_mode(&mut self, mode: &Value) {
        self.command(&json!({ "type": "set-mode", "mode": mode }));
    }

    /// Writes to a point as the person who uses the app.
    fn write(&mut self, point: &str, value: f64) {
        self.command(&json!({ "type": "write", "point": point, "value": value }));
    }

    fn command(&mut self, command: &Value) {
        let message = json!({ "id": 1, "command": command }).to_string();
        self.app.send(Message::text(message)).expect("a connection");
    }

    /// Changes the setting at `place` in the `control.json` of the running BMS.
    fn change_control(&self, place: &str, value: Value) {
        let file = self.folder.path().join("bms/control.json");
        let mut control = read_json(&file);
        *control.pointer_mut(place).expect("a setting") = value;
        write_json(&file, &control);
    }

    /// Looks at the building about 20 times a second, until `is_it`.
    fn look_until(&mut self, what: &str, mut is_it: impl FnMut(&Self, &Value) -> bool) {
        let begun = Instant::now();
        loop {
            assert!(begun.elapsed() < LONGEST, "this never happened: {what}");
            let message = self.app.read();
            let message = message.unwrap_or_else(|error| panic!("before {what}: {error}"));
            let message = message.into_text().expect("text");
            let message: Value = serde_json::from_str(&message).expect("JSON");
            if message["type"] == "refused" {
                panic!("before {what}: {message}");
            }
            if message["type"] != "state" {
                continue;
            }
            for (point, values) in message["points"].as_object().expect("points") {
                self.points.insert(point.clone(), values.clone());
            }
            let activity = message["activity"].as_array().expect("a list");
            self.activity.extend(activity.iter().cloned());
            self.time = message["time"].as_str().expect("a time").to_owned();
            if is_it(self, &message) {
                return;
            }
        }
    }

    fn run_until(&mut self, time: &str) {
        self.look_until(time, |it, _| it.time.as_str() >= time);
    }

    /// The lowest true temperature of the room that is seen before `time`. In
    /// [`BATCH`], many minutes pass from one look to the next, so a test cannot look
    /// at one chosen moment.
    fn coldest_until(&mut self, time: &str) -> f64 {
        let mut coldest = f64::INFINITY;
        self.look_until(time, |it, _| {
            coldest = coldest.min(it.number(ROOM, "true_value"));
            it.time.as_str() >= time
        });
        coldest
    }

    fn is_on(&self, point: &str) -> bool {
        self.points[point]["commanded"] == json!(true)
    }

    fn number(&self, point: &str, version: &str) -> f64 {
        let value = &self.points[point][version];
        value
            .as_f64()
            .unwrap_or_else(|| panic!("{point} has no {version}"))
    }
}

/// A port that nobody listens at.
fn free_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    listener.local_addr().expect("an address").port()
}

/// Puts a heater of this type in the room of the building in `folder`.
fn add_own_heater(folder: &Path, type_id: &str) {
    let file = folder.join("equipment.json");
    let mut list = read_json(&file);
    let equipment = list["equipment"].as_array_mut().expect("a list");
    equipment.push(json!({
        "id": "heater-1",
        "name": "Own heater",
        "type": type_id,
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 1, "z_m": 0 },
        "sizes": { "power": { "value": 2, "unit": "kW" } },
    }));
    write_json(&file, &list);
}

/// Returns when the BMS follows the time of the building, with the port of its API.
fn start_bms(project: &Path, followers: &str) -> (Program, u16) {
    // Not the certificates of the person who runs the test. The BMS trusts the core, as when the
    // app has started both.
    let user = project.with_file_name("user");
    let mut bms = Command::new(env!("CARGO_BIN_EXE_bsim-bms"))
        .env("BSIM_USER_FOLDER", &user)
        .arg("run")
        .arg(project)
        .arg("--trust")
        .arg(user.join("opcua/server/certificate.der"))
        .args(["--follow", followers, "--api"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map(Program)
        .expect("bsim-bms should start");
    let stdin = bms.0.stdin.as_mut().expect("standard input");
    writeln!(stdin, "{BMS_KEY}\n{}", common::KEY).expect("the keys should be taken");
    let stdout = bms.0.stdout.take().expect("standard output");
    let mut lines = BufReader::new(stdout).lines().map_while(Result::ok);
    let port = lines.next().expect("a line").parse().expect("a port");
    let follows = lines.any(|it| it.starts_with("time: from the building"));
    assert!(follows, "the BMS has ended");
    // It must always be able to print.
    thread::spawn(move || lines.for_each(drop));
    (bms, port)
}

fn connect(port: u16) -> WebSocket<TcpStream> {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("a connection");
    stream.set_read_timeout(Some(PATIENCE)).expect("a time");
    let address = format!("ws://127.0.0.1:{port}");
    let mut request = address.into_client_request().expect("a request");
    let offers = format!("building-simulator, {APP_KEY}");
    let offers = offers.parse().expect("a header");
    request
        .headers_mut()
        .insert("Sec-WebSocket-Protocol", offers);
    let (socket, _) = client(request, stream).expect("the core should let the test in");
    socket
}

/// The true temperature of the room must be 21 ± 0.5 °C in the working hours of
/// `days`, until the building has reached the last `19:00`.
#[track_caller]
fn assert_warm_in_working_hours(building: &mut Building, days: &[&str]) {
    for day in days {
        let (from, to) = (format!("{day}T07:00:00"), format!("{day}T19:00:00"));
        let (mut coldest, mut warmest) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut hours = [0; 12];
        building.look_until(&to, |it, _| {
            // The first look after the end can be from any time in the evening.
            if it.time < from || it.time > to {
                return it.time > to;
            }
            let room = it.number(ROOM, "true_value");
            assert!((room - 21.0).abs() <= 0.5, "{room:.2} °C at {}", it.time);
            (coldest, warmest) = (coldest.min(room), warmest.max(room));
            let hour: usize = it.time[11..13].parse().expect("an hour");
            if let Some(looks) = hours.get_mut(hour - 7) {
                *looks += 1;
            }
            it.time >= to
        });
        // It has not only looked at the start and the end.
        assert!(hours.iter().all(|&it| it >= 1), "{day}: {hours:?}");
        println!("measured: room {coldest:.2} to {warmest:.2} °C on {day}, 07:00 to 19:00");
        println!("looks each hour: {hours:?}");
    }
}

#[test]
#[ignore = "takes five minutes"]
fn at_600x_the_room_is_warm_from_sunday_evening_to_tuesday_evening() {
    let mut building = Building::start("2026-01-11T18:00:00");
    building.set_mode(&AT_600X);
    assert_warm_in_working_hours(&mut building, &["2026-01-12", "2026-01-13"]);
    // The unit was stopped in both nights, so it had to warm the room up again.
    for evening in ["2026-01-11T18:00", "2026-01-12T19:00"] {
        let is_stop = |it: &Value| {
            let time = it["time"].as_str().expect("a time");
            time.starts_with(evening) && it["point"] == AUTO && it["new"] == false
        };
        assert!(building.activity.iter().any(is_stop), "it ran on {evening}");
    }
}

/// The rooms of the office where people work. Each has a radiator.
const OFFICE_ROOMS: [&str; 3] = ["room-unit-1", "room-unit-2", "room-unit-3"];

/// Tuesday and Wednesday have the weather of 21 and 22 January 2019 in Stockholm: from
/// −9 to 1 °C, and mostly clouds. In sunshine the rooms get warmer than this even with
/// the radiators shut, until the office gets its cooling.
///
/// It starts on Monday, because the supply air goes on from what held the rooms on the
/// day before.
#[test]
#[ignore = "takes some minutes"]
fn every_occupied_room_of_the_office_is_warm_on_two_winter_workdays() {
    let mut building = Building::start_office("2026-01-12T00:00:00", "2019-01-20");
    building.set_mode(&BATCH);
    building.run_until("2026-01-12T19:00:00");
    for day in ["2026-01-13", "2026-01-14"] {
        let (from, to) = (format!("{day}T07:00:00"), format!("{day}T19:00:00"));
        // At night the rooms may cool, or the heating before seven shows nothing.
        let mut coldest = f64::INFINITY;
        building.look_until(&from, |it, _| {
            let room = it.number("room-unit-1/room-temperature", "true_value");
            coldest = coldest.min(room);
            it.time >= from
        });
        assert!(coldest < 20.0, "{coldest:.2} °C in the night before {day}");

        let mut range = [(f64::INFINITY, f64::NEG_INFINITY); OFFICE_ROOMS.len()];
        let mut looks = 0;
        building.look_until(&to, |it, _| {
            if it.time > to {
                return true;
            }
            looks += 1;
            for (room, (low, high)) in OFFICE_ROOMS.iter().zip(&mut range) {
                let point = format!("{room}/room-temperature");
                let now = it.number(&point, "true_value");
                (*low, *high) = (low.min(now), high.max(now));
                // Heated to 21 °C and cooled to 23 °C, half a degree more or less. In between, a
                // room gets no more air than its people need.
                assert!(
                    (20.5..=23.5).contains(&now),
                    "{room}: {now:.2} °C at {}",
                    it.time
                );
            }
            it.time >= to
        });
        println!("{day}: {range:.2?} °C in {looks} looks");
        // It has not only looked at the start and the end.
        assert!(looks > 100, "{looks} looks");
    }
}

/// The longest that the unit is stopped in a normal week. As fast as possible, so
/// that it takes less than a minute.
#[test]
#[ignore = "takes a minute"]
fn the_room_is_warm_on_monday_after_a_closed_weekend() {
    let mut building = Building::start("2026-01-09T18:55:00");
    building.set_mode(&BATCH);
    let coldest = building.coldest_until("2026-01-12T04:00:00");
    assert!(coldest < 18.0, "{coldest:.2} °C in a weekend");
    assert_warm_in_working_hours(&mut building, &["2026-01-12"]);
}

#[test]
fn the_room_is_warm_after_a_night() {
    let mut building = Building::start("2026-01-11T18:00:00");
    building.set_mode(&BATCH);
    let coldest = building.coldest_until("2026-01-12T04:00:00");
    assert!(coldest < 19.5, "{coldest:.2} °C in a night");
    building.run_until("2026-01-12T07:00:00");
    let room = building.number(ROOM, "true_value");
    assert!((room - 21.0).abs() <= 0.5, "{room:.2} °C at 07:00");
}

/// The setpoint of the supply air for ten minutes, with the exact time of each
/// change in seconds.
fn ten_minutes(mode: &Value) -> Vec<(f64, f64)> {
    let mut building = Building::start("2026-01-12T08:00:00");
    // Something has to happen.
    building.write(ROOM_SETPOINT, 22.0);
    building.set_mode(mode);
    building.run_until("2026-01-12T08:10:00");

    let changes = building
        .activity
        .iter()
        .filter(|it| it["point"] == SETPOINT);
    let changes = changes.map(|it| {
        let time = it["time"].as_str().expect("a time");
        let number = |at: &str| at.parse::<f64>().expect("a number");
        let seconds = number(&time[14..16]) * 60.0 + number(&time[17..]);
        (seconds, it["new"].as_f64().expect("a setpoint"))
    });
    let changes = changes.filter(|(time, _)| *time < 600.0);
    [(0.0, 24.0)].into_iter().chain(changes).collect()
}

fn setpoint_at(changes: &[(f64, f64)], time: f64) -> f64 {
    let before = changes.iter().take_while(|(at, _)| *at <= time);
    before.last().expect("one from the start").1
}

/// How far apart two setpoints may be, in K. The BMS cannot join both runs at the
/// same half second, so it reads the room at other moments, with other noise. That
/// gives a reading that is one step of the sensor (0.1 K) higher or lower, and with
/// the gain of 2 a setpoint that is 0.2 K away. The other 0.1 K is for rounding.
const TOLERANCE: f64 = 0.3 + 1e-9;

/// For the same reason one run may be a poll later than the other, in seconds.
const POLL: f64 = 5.0;

#[test]
#[ignore = "takes ten minutes"]
fn ten_minutes_at_1x_give_the_same_setpoints_as_at_600x() {
    let live = thread::spawn(|| ten_minutes(&LIVE));
    let fast = ten_minutes(&AT_600X);
    let live = live.join().expect("ten minutes at 1x");
    println!("1x:   {live:?}\n600x: {fast:?}");
    for changes in [&live, &fast] {
        let highest = changes.iter().map(|it| it.1).fold(0.0, f64::max);
        assert!(highest > 25.0 && changes.len() > 5, "too little happened");
    }
    let mut largest: f64 = 0.0;
    for second in 0..600 {
        let time = f64::from(second);
        let setpoint = setpoint_at(&live, time);
        let near = [time - POLL, time, time + POLL].map(|it| setpoint_at(&fast, it.max(0.0)));
        let difference = near.iter().map(|it| (it - setpoint).abs());
        let difference = difference.fold(f64::INFINITY, f64::min);
        assert!(
            difference <= TOLERANCE,
            "after {second} s: {setpoint} at 1x, {near:?} at 600x"
        );
        largest = largest.max(difference);
    }
    println!("measured: setpoints of the BMS at most {largest:.1} °C from those at 600x");
}

#[test]
fn without_the_bms_the_unit_carries_on_with_its_last_setpoint() {
    let mut building = Building::start("2026-01-12T08:00:00");
    building.write(ROOM_SETPOINT, 22.0);
    building.set_mode(&AT_600X);
    building.run_until("2026-01-12T08:10:00");
    drop(building.bms.take().expect("the BMS should run"));
    building.look_until("the BMS is gone", |_, state| state["held_by"] == json!([]));
    let last = building.number(SETPOINT, "commanded");
    assert!(last > 24.5, "the BMS has not changed the setpoint: {last}");

    // The BMS would have adjusted it, and stopped the unit at 19:00.
    let changes = building.activity.len();
    building.set_mode(&BATCH);
    building.run_until("2026-01-12T19:30:00");
    assert_eq!(
        building.activity.len(),
        changes,
        "someone changed something"
    );
    assert_eq!(building.number(SETPOINT, "commanded"), last);
    assert!(building.is_on(AUTO));
    assert_eq!(building.number("ahu-1/supply-fan", "true_value"), 100.0);
    let supply_air = building.number("ahu-1/supply-air", "true_value");
    assert!((supply_air - last).abs() < 0.5, "{supply_air}, not {last}");
    println!(
        "measured: setpoint {last:.1} °C still there after 11 h, and supply air {supply_air:.2} °C"
    );
}

#[test]
fn a_new_schedule_counts_while_the_bms_runs() {
    let mut building = Building::start("2026-01-12T08:00:00");
    building.set_mode(&AT_600X);
    building.run_until("2026-01-12T08:10:00");
    assert!(building.is_on(AUTO));
    building.change_control("/schedule/monday/end", json!("08:00"));
    building.look_until("the unit is stopped", |it, _| !it.is_on(AUTO));
    building.change_control("/schedule/monday/end", json!("24:00"));
    building.look_until("the unit runs again", |it, _| it.is_on(AUTO));
    assert!(building.time.as_str() < "2026-01-12T19:00:00");
}

/// Seconds since midnight of a time such as `2026-01-12T08:05:00.500`.
fn seconds(time: &str) -> f64 {
    let number = |at: &str| at.parse::<f64>().expect("a number");
    (number(&time[11..13]) * 60.0 + number(&time[14..16])) * 60.0 + number(&time[17..])
}

/// At 600x a minute goes by in 0.1 s. That is less than an OPC UA device takes to send a notice, so
/// a BMS that only takes in notices knows what was true some minutes ago.
#[test]
fn at_600x_the_clock_waits_until_the_bms_has_read_what_is_true_over_opc_ua() {
    /// 08:00 on that day, in milliseconds since 1970.
    const EIGHT: i64 = 1_768_204_800_000;
    const HOURS: i64 = 2;
    let mut building = Building::start_over_opc_ua("2026-01-12T08:00:00");
    let mut bms = Client::connect(building.bms_port);
    let mut notices = 0;
    building.set_mode(&AT_600X);

    // Someone changes the setpoint again and again.
    let mut tenths = 0;
    building.look_until("the end", |it, _| it.time.as_str() >= "2026-01-12T08:00:01");
    while building.time.as_str() < "2026-01-12T10:00:10" {
        tenths = (tenths + 7) % 60;
        building.write(ROOM_SETPOINT, 18.0 + f64::from(tenths) / 10.0);
        let mut looks = 0;
        building.look_until("a little later", |_, _| {
            looks += 1;
            looks == 3
        });
        bms.next();
    }
    let is_change = |it: &&Value| it["point"] == ROOM_SETPOINT && it["change"] == "write";
    let changes = building.activity.iter().filter(is_change);
    let changes = changes.map(|it| {
        let at = seconds(it["time"].as_str().expect("a time")) - 8.0 * 3600.0;
        (at, it["new"].as_f64().expect("a number"))
    });
    let changes: Vec<_> = [(f64::NEG_INFINITY, 21.0)]
        .into_iter()
        .chain(changes)
        .collect();
    assert!(changes.len() > 50, "{changes:?}");

    let until = EIGHT + HOURS * 3_600_000;
    bms.wait_until("this late", |state| state["time_ms"].as_i64() > Some(until));
    for request in bms.state["requests"].as_array().expect("a list") {
        notices += usize::from(request["message"]["service"] == "publish");
    }
    let ask = json!({ "type": "get-trend", "point": ROOM_SETPOINT, "to_ms": until });
    let trend = bms.command(&ask).expect("a trend");
    let list = |of: &str| trend[of].as_array().expect("a list").clone();
    let times: Vec<_> = list("times_ms").iter().filter_map(Value::as_i64).collect();
    let values: Vec<_> = list("values").iter().filter_map(Value::as_f64).collect();
    // The BMS stores one each minute, and the clock has waited for all of them.
    let minutes = usize::try_from(HOURS * 60).expect("a number");
    assert!(times.len() >= minutes, "{} of {minutes}", times.len());
    let mut stale = Vec::new();
    for (time, value) in times.iter().zip(&values) {
        let at = (time - EIGHT) as f64 / 1000.0;
        // One that comes at the same moment can be just before or just after the reading.
        let true_before = |until: f64| {
            let before = changes.iter().take_while(|(at, _)| *at <= until);
            before.last().expect("one from the start").1
        };
        let is_true = [at - 0.5, at].map(true_before);
        if !is_true.iter().any(|it| (it - value).abs() < 0.01) {
            stale.push((at, *value, is_true));
        }
    }
    println!(
        "{} changes, {} readings, {notices} notices",
        changes.len(),
        times.len()
    );
    assert!(
        stale.is_empty(),
        "{} are not of their time: {stale:?}",
        stale.len()
    );
    assert!(notices > 10, "only {notices} notices were on their way");
    let contact = |device: &str| bms.state["devices"][device]["contact"].clone();
    assert_eq!(
        [contact("ahu-1"), contact("room-unit-1")],
        ["online", "online"]
    );
}

#[test]
fn a_frost_alarm_reaches_the_bms_and_its_acknowledge_starts_the_unit_again() {
    const VALVE: &str = "ahu-1/heating-valve";
    const WHEEL: &str = "ahu-1/wheel";
    const ALARM: &str = "ahu-1-frost";
    /// 08:59 on that day, in milliseconds since 1970.
    const NEARLY_NINE: i64 = 1_768_208_340_000;

    let mut building = Building::start("2026-01-12T08:00:00");
    let mut bms = Client::connect(building.bms_port);
    let set_hand = |point: &str| json!({ "type": "set-hand", "point": point, "value": 0 });
    let set_auto = |point: &str| json!({ "type": "set-auto", "point": point });
    let is_true = |it: &Building, point: &str| it.points[point]["measured"] == json!(true);

    // The heating is closed and the wheel stands still, at -10 °C.
    building.command(&set_hand(VALVE));
    building.command(&set_hand(WHEEL));
    building.set_mode(&AT_600X);
    building.look_until("frost protection trips", |it, _| is_true(it, FROST_ALARM));
    let trip = building
        .activity
        .iter()
        .find(|it| it["change"] == "protection");
    let trip = trip.expect("the unit has stopped itself")["time"].clone();
    let trip = seconds(trip.as_str().expect("a time"));

    bms.wait_until("an alarm", |state| !Client::alarm(state, ALARM).is_null());
    let alarm = Client::alarm(&bms.state, ALARM);
    assert_eq!(alarm["state"], "active");
    let since = alarm["since_ms"].as_f64().expect("a time") / 1000.0 % (24.0 * 3600.0);
    // The next reading comes within 5 s, and a step of the building takes 0.5 s.
    let late = since - trip;
    assert!(
        (0.0..=POLL + 0.5).contains(&late),
        "{late} s after the trip"
    );

    // The heating is back, but nobody has seen the alarm.
    building.command(&set_auto(VALVE));
    building.command(&set_auto(WHEEL));
    building.run_until("2026-01-12T09:00:00");
    assert!(is_true(&building, FROST_ALARM) && !is_true(&building, RUNNING));
    assert!(building.number("ahu-1/coil-return-water", "true_value") > 15.0);
    bms.wait_until("this late", |state| {
        state["time_ms"].as_i64() > Some(NEARLY_NINE)
    });
    assert_eq!(Client::alarm(&bms.state, ALARM)["state"], "active");

    let command = json!({ "type": "acknowledge", "alarm": ALARM });
    bms.command(&command).expect("accepted");
    building.look_until("the unit runs", |it, _| is_true(it, RUNNING));
    assert!(!is_true(&building, FROST_ALARM));
    bms.wait_until("over", |state| Client::alarm(state, ALARM).is_null());
    bms.wait_until("running", |state| state["points"][RUNNING]["value"] == true);
}

#[test]
fn a_device_whose_program_ends_is_silent_and_the_others_carry_on() {
    const HEATER: &str = "heater-1/heater";
    let mut building = Building::start_with_own_heater("2026-01-12T08:00:00", 1200);
    let mut bms = Client::connect(building.bms_port);
    building.set_mode(&AT_600X);
    bms.wait_until("online", |state| {
        state["devices"]["heater-1"]["contact"] == "online"
    });
    let mut hottest: f64 = 0.0;
    building.look_until("the program has ended", |it, state| {
        hottest = hottest.max(it.number(HEATER, "true_value"));
        state["programs"][0]["state"] == "gone"
    });
    // 1200 rounds of 1 s. The first look after that comes a little later.
    assert!(building.time.as_str() >= "2026-01-12T08:20:00");
    assert!(hottest > 10.0, "the heater never did anything: {hottest}");

    bms.wait_until("silent", |state| {
        state["devices"]["heater-1"]["contact"] == "silent"
    });
    let alarm = Client::alarm(&bms.state, "contact/heater-1");
    assert_eq!(alarm["state"], "active");
    building.run_until("2026-01-12T08:40:00");
    assert_eq!(building.number(HEATER, "true_value"), 0.0);

    // The building waits for the BMS as before, and its other devices answer.
    bms.wait_until("later", |state| {
        state["points"][RUNNING]["read_at_ms"].as_i64() > Some(NEARLY_TWENTY_TO_NINE)
    });
    for device in ["ahu-1", "room-unit-1"] {
        assert_eq!(bms.state["devices"][device]["contact"], "online");
    }
    assert!(building.is_on(AUTO));

    building.command(&json!({ "type": "start-program", "equipment": "heater-1" }));
    bms.wait_until("online again", |state| {
        state["devices"]["heater-1"]["contact"] == "online"
    });
}

/// The BMS talks to the program itself: the simulator opens no port for the heater, and
/// knows nothing of its setpoint.
#[test]
fn the_bms_reads_and_writes_a_program_that_is_a_modbus_server_by_itself() {
    const HEATER: &str = "heater-1/heater";
    const HEATER_SETPOINT: &str = "heater-1/setpoint";
    const MEASURED: &str = "heater-1/room-temperature";
    let (mut building, port) = Building::start_with_modbus_heater("2026-01-12T08:00:00");
    let mut bms = Client::connect(building.bms_port);
    let contact = |state: &Value| state["devices"]["heater-1"]["contact"].clone();
    building.set_mode(&AT_600X);

    // It reads what only the program knows.
    bms.wait_until("online", |state| {
        contact(state) == "online" && state["points"][HEATER_SETPOINT]["value"] == 21.0
    });
    let device = bms.state["devices"]["heater-1"].clone();
    assert!(!building.points.contains_key(HEATER_SETPOINT));
    building.run_until("2026-01-12T08:10:00");
    let before = building.number(ROOM, "true_value");
    assert!((before - 21.0).abs() < 0.5, "{before:.2} °C, {device}");

    // It writes there, and the building reacts.
    let warmer = json!({ "type": "set-setpoint", "point": HEATER_SETPOINT, "value": 26.0 });
    bms.command(&warmer).expect("accepted");
    bms.wait_until("written", |state| {
        state["points"][HEATER_SETPOINT]["value"] == 26.0
    });
    building.look_until("the heater is on", |it, _| {
        it.number(HEATER, "true_value") == 100.0
    });
    let written_at = building.time.clone();
    assert!(written_at.as_str() < "2026-01-12T12:00:00", "{written_at}");
    building.look_until("the room is warmer", |it, _| {
        it.number(ROOM, "true_value") > before + 1.0
    });
    println!("{before:.2} °C, and 1 °C more at {}", building.time);
    // The BMS sees that too, in the registers of the program.
    bms.wait_until("warmer", |state| {
        state["points"][MEASURED]["value"].as_f64() > Some(before + 0.8)
    });
    // The simulator never saw the write.
    let is_seen = |it: &Value| it["point"] == HEATER_SETPOINT;
    assert!(!building.activity.iter().any(is_seen));

    // Without the program, nobody answers for the heater.
    building.command(&json!({ "type": "stop-program", "equipment": "heater-1" }));
    bms.wait_until("silent", |state| contact(state) == "silent");
    let alarm = Client::alarm(&bms.state, "contact/heater-1");
    assert_eq!(alarm["state"], "active");
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("the port is free");
    building.look_until("the app knows it too", |_, state| {
        state["silent"] == json!(["heater-1"])
    });
    building.look_until("the heater is off", |it, _| {
        it.number(HEATER, "true_value") == 0.0
    });
    for device in ["ahu-1", "room-unit-1"] {
        assert_eq!(bms.state["devices"][device]["contact"], "online");
    }

    building.command(&json!({ "type": "start-program", "equipment": "heater-1" }));
    bms.wait_until("online again", |state| contact(state) == "online");
}

/// `buildings/modbus-gateway` has 40 room units behind one gateway, whose serial line takes 30 ms
/// for each request. The BMS needs two for each of them, so all of them take half of the 5 s from
/// one poll to the next. Asked all at once, most of them would run out of time.
#[test]
fn the_bms_reads_forty_devices_behind_a_gateway_in_each_interval() {
    const INTERVAL_MS: i64 = 5000;
    let folder = tempfile::tempdir().expect("a folder");
    let start = "2026-01-12T08:00:00";
    let mut building =
        Building::start_copy(folder, "buildings/modbus-gateway", start, None, |_| {});
    let mut bms = Client::connect(building.bms_port);
    let units: Vec<_> = (1..=40).map(|it| format!("room-unit-{it}")).collect();

    for (mode, polls) in [(&*LIVE, 2), (&*AT_600X, 100)] {
        building.set_mode(mode);
        building.look_until("the mode counts", |_, state| {
            state["mode"]["type"] == mode["type"]
        });
        // When each of them was read. The first polls may still be from the time before.
        let begun = Instant::now();
        let mut read: BTreeMap<&str, Vec<i64>> = BTreeMap::new();
        let mut now = 0;
        while units
            .iter()
            .any(|it| read.get(it.as_str()).map_or(0, Vec::len) <= polls)
        {
            assert!(begun.elapsed() < 2 * PATIENCE, "{mode}: {read:?}");
            bms.next();
            now = bms.state["time_ms"].as_i64().unwrap_or(now);
            for unit in &units {
                for point in ["room-temperature", "setpoint"] {
                    let point = &bms.state["points"][format!("{unit}/{point}")];
                    let Some(at) = point["read_at_ms"].as_i64() else {
                        continue;
                    };
                    // It may be just about to be read again.
                    let age = now - at;
                    assert!(age <= INTERVAL_MS + 1000, "{mode}: {unit} is {age} ms old");
                    let times = read.entry(unit).or_default();
                    if times.last() != Some(&at) {
                        times.push(at);
                    }
                }
            }
        }
        for (unit, times) in &read {
            assert_eq!(bms.state["devices"][*unit]["contact"], "online");
            let steps = times.windows(2).map(|it| it[1] - it[0]);
            let longest = steps.max().expect("several polls");
            // The app is told less often than the BMS polls when that is fast.
            if mode["type"] == "live" {
                assert_eq!(longest, INTERVAL_MS, "{unit}: {times:?}");
            }
        }
        let taken = begun.elapsed().as_secs_f64();
        println!(
            "measured: {} polls of 40 devices in {taken:.1} s, {mode}",
            polls
        );
    }
}

/// Someone shuts the district heating of the building by hand. The BMS cannot see the valve, only
/// that the hot water comes back colder and colder.
#[test]
fn without_district_heating_the_hot_water_cools_and_the_bms_raises_an_alarm() {
    const VALVE: &str = "substation-1/district-valve";
    const LEAVING: &str = "hot-water-station-1/hot-water";
    const BACK: &str = "hot-water-station-1/circulation";
    const ALARM: &str = "hot-water-station-1-circulation-cold";
    let mut building = Building::start_office("2026-01-12T20:00:00", "2019-01-14");
    let mut bms = Client::connect(building.bms_port);
    let turn = |open: bool| json!({ "type": "change-physically", "point": VALVE, "value": open });
    building.set_mode(&AT_600X);
    building.look_until("the hot water is warm", |it, _| {
        it.number(BACK, "true_value") > 55.0
    });
    bms.wait_until("the BMS sees that", |state| {
        state["points"][BACK]["value"].as_f64() > Some(54.0)
            && Client::alarm(state, ALARM).is_null()
    });

    building.command(&turn(false));
    building.look_until("the hot water has cooled", |it, _| {
        it.number(LEAVING, "true_value") < 50.0 && it.number(BACK, "true_value") < 50.0
    });
    println!("below 50 °C at {}", building.time);
    bms.wait_until("an alarm", |state| !Client::alarm(state, ALARM).is_null());
    let alarm = Client::alarm(&bms.state, ALARM);
    assert_eq!(alarm["state"], "active");
    assert_eq!(alarm["priority"], "high");

    building.command(&turn(true));
    building.look_until("the hot water is warm again", |it, _| {
        it.number(BACK, "true_value") > 55.0
    });
    bms.wait_until("back to normal", |state| {
        Client::alarm(state, ALARM)["state"] == "back-to-normal"
    });
}

/// Someone stops the cooler of the server room. Its sensors go on, so the BMS sees the servers warm
/// the room.
#[test]
fn without_its_cooler_the_server_room_warms_and_the_bms_raises_an_alarm() {
    const AIR: &str = "room-cooler-1/air-in";
    const ON: &str = "room-cooler-1/on";
    const COOLING: &str = "room-cooler-1/cooling";
    const ALARM: &str = "server-room-warm";
    let mut building = Building::start_office("2026-07-20T10:00:00", "2019-07-22");
    let mut bms = Client::connect(building.bms_port);
    let turn = |on: bool| json!({ "type": "write", "point": ON, "value": on });
    building.write("server-rack-1/load", 6.0);
    building.set_mode(&AT_600X);
    building.look_until("the cooler holds the room", |it, _| {
        it.time.as_str() >= "2026-07-20T11:00:00" && it.number(AIR, "true_value") < 23.0
    });
    bms.wait_until("the BMS sees that", |state| {
        state["points"][COOLING]["value"].as_f64() > Some(5.0)
            && Client::alarm(state, ALARM).is_null()
    });

    let stopped = seconds(&building.time);
    building.command(&turn(false));
    building.look_until("the room is too warm", |it, _| {
        it.number(AIR, "true_value") >= 28.0
    });
    let minutes = (seconds(&building.time) - stopped) / 60.0;
    println!("28 °C after {minutes:.0} minutes");
    assert!(minutes < 60.0, "{minutes} minutes");
    bms.wait_until("an alarm", |state| !Client::alarm(state, ALARM).is_null());
    let alarm = Client::alarm(&bms.state, ALARM);
    assert_eq!(alarm["state"], "active");
    assert_eq!(alarm["priority"], "high");

    building.command(&turn(true));
    building.look_until("the room is cool again", |it, _| {
        it.number(AIR, "true_value") < 26.0
    });
    bms.wait_until("back to normal", |state| {
        Client::alarm(state, ALARM)["state"] == "back-to-normal"
    });
}

/// 08:39 on that day, in milliseconds since 1970.
const NEARLY_TWENTY_TO_NINE: i64 = 1_768_207_140_000;

/// A person opens breakers in the app, which nobody on the network can see. The BMS only finds
/// that devices do not answer.
#[test]
fn a_device_without_power_is_silent_and_starts_again_with_what_the_bms_asked_for() {
    const FAN: &str = "ahu-1/supply-fan";
    const ALARM: &str = "contact/ahu-1";
    // It turns only as fast as the pressure in the ducts asks for.
    const RUNS: f64 = 40.0;
    let mut building = Building::start_office("2026-01-12T16:00:00", "2019-01-14");
    let mut bms = Client::connect(building.bms_port);
    let switch = |breaker: &str, on: bool| json!({ "type": "change-physically", "point": breaker, "value": on });
    let contact = |state: &Value, device: &str| state["devices"][device]["contact"].clone();
    building.set_mode(&AT_600X);
    building.look_until("the unit runs", |it, _| it.number(FAN, "true_value") > RUNS);
    bms.wait_until("online", |state| contact(state, "ahu-1") == "online");

    building.command(&switch("main-board-1/breaker-2", false));
    building.look_until("the fans stand still", |it, state| {
        it.number(FAN, "true_value") == 0.0 && state["silent"] == json!(["ahu-1"])
    });
    bms.wait_until("silent", |state| contact(state, "ahu-1") == "silent");
    let alarm = Client::alarm(&bms.state, ALARM);
    assert_eq!(alarm["state"], "active");
    assert_eq!(alarm["priority"], "high");
    for device in ["substation-1", "room-unit-1", "main-board-1"] {
        assert_eq!(contact(&bms.state, device), "online", "{device}");
    }
    let setpoint = building.number(SETPOINT, "commanded");

    building.command(&switch("main-board-1/breaker-2", true));
    building.look_until("the unit runs again", |it, _| {
        it.number(FAN, "true_value") > RUNS
    });
    assert!(building.is_on(AUTO));
    let after = building.number(SETPOINT, "commanded");
    println!("the setpoint was {setpoint} °C, and is {after} °C");
    assert!((after - setpoint).abs() < 3.0, "{setpoint} °C, {after} °C");
    bms.wait_until("online again", |state| contact(state, "ahu-1") == "online");
    bms.wait_until("back to normal", |state| {
        Client::alarm(state, ALARM)["state"] == "back-to-normal"
    });

    // Now everything but the BMS and the core.
    building.command(&switch("main-board-1/main-breaker", false));
    let devices: Vec<_> = bms.state["devices"]
        .as_object()
        .expect("devices")
        .keys()
        .cloned()
        .collect();
    // The BMS knows every device of its list, which `core/tests/office.rs` compares with the core.
    let list = repository().join("templates/office/bms/devices");
    let files = fs::read_dir(list).expect("a folder");
    let files = files.map(|it| it.expect("a file").path());
    let listed = files.filter(|it| it.extension().is_some_and(|it| it == "json"));
    assert_eq!(devices.len(), listed.count());
    bms.wait_until("all of them silent", |state| {
        devices.iter().all(|it| contact(state, it) == "silent")
    });
    // The clock waits for the BMS, which waits for each device that says nothing over BACnet. So
    // this is a short time. `core/tests/power_loss.rs` shows how the building cools.
    let time = |state: &Value| state["time_ms"].as_i64().expect("a time");
    let (begun, fans) = (time(&bms.state), building.number(FAN, "true_value"));
    bms.wait_until("a minute later", |state| time(state) >= begun + 60_000);
    building.look_until("the building has gone on too", |it, _| {
        it.number(FAN, "true_value") == 0.0
    });
    println!("the fans were at {fans:.0}%, and stand still now");
    // The BMS has gone on all the time, and has an alarm for each device.
    for device in &devices {
        let alarm = Client::alarm(&bms.state, &format!("contact/{device}"));
        assert_eq!(alarm["state"], "active", "{device}");
    }

    building.command(&switch("main-board-1/main-breaker", true));
    building.set_mode(&AT_600X);
    bms.wait_until("all of them online", |state| {
        devices.iter().all(|it| contact(state, it) == "online")
    });
}
