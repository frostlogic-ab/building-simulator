//! The local API of the BMS: who may connect, what a client is told, and what it
//! can do.

mod common;

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use bsim_bms::api::protocol::{Project as Told, TimeZone};
use bsim_bms::api::{self, Key, SUBPROTOCOL, typescript};
use bsim_bms::config::Project;
use bsim_bms::run::Bms;
use common::{Behaviour, Client, KEY, Program, TRIES, TestDevice};
use common::{alarms, number, project, switch, write};
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::http::StatusCode;

/// 2026-01-12, a Monday, at 08:00.
const START_MS: i64 = 1_768_204_800_000;

const ROOM: u16 = 0;
const FROST: u16 = 1;
const AUTO: u16 = 0;
const SUPPLY_AIR: u16 = 1;
const ACKNOWLEDGE: u16 = 3;
const ROOM_SETPOINT: u16 = 0;

/// A room and a unit, and a BMS that reads them only when the test says so.
struct Station {
    room: TestDevice,
    unit: TestDevice,
    folder: TempDir,
    port: u16,
    /// It ends when this is closed.
    polls: Option<mpsc::UnboundedSender<oneshot::Sender<()>>>,
    bms: Option<JoinHandle<()>>,
}

fn folder(room: &TestDevice, unit: &TestDevice) -> TempDir {
    let room_points = vec![
        number("temperature", "input", ROOM, 0.1, "°C"),
        number("setpoint", "holding", ROOM_SETPOINT, 0.1, "°C"),
    ];
    let unit_points = vec![
        switch("running", "input", 0),
        switch("frost-alarm", "input", FROST),
        switch("auto", "holding", AUTO),
        number("supply-air-setpoint", "holding", SUPPLY_AIR, 0.1, "°C"),
        switch("acknowledge", "holding", ACKNOWLEDGE),
    ];
    let devices = [
        ("room", room.address, room_points),
        ("unit", unit.address, unit_points),
    ];
    let folder = project(0.7, &devices);
    let hours = json!({ "unit_start": "04:00", "start": "07:00", "end": "19:00" });
    let control = json!({
        "format_version": 1,
        "schedule": { "monday": hours },
        "supply_air": {
            "room_temperature": "room/temperature",
            "room_setpoint": "room/setpoint",
            "unit_on": "unit/auto",
            "unit_running": "unit/running",
            "supply_air_setpoint": "unit/supply-air-setpoint",
            "min_c": 16, "max_c": 35, "gain": 2, "integral_time_s": 3600, "interval_s": 60,
        },
    });
    write(folder.path(), "control.json", &control);
    let frost = json!({
        "id": "frost", "text": "Frost", "priority": "high",
        "point": "unit/frost-alarm", "acknowledge": "unit/acknowledge",
    });
    write(folder.path(), "alarms.json", &alarms(&[], &[frost]));
    let trends = json!({
        "format_version": 1, "interval_s": 10, "keep_days": 30, "points": ["room/temperature"],
    });
    write(folder.path(), "trends.json", &trends);
    folder
}

fn devices() -> (TestDevice, TestDevice) {
    let room = TestDevice::start(&[(ROOM, 210)], &[(ROOM_SETPOINT, 210)]);
    let holding = [(AUTO, 1), (SUPPLY_AIR, 240), (ACKNOWLEDGE, 0)];
    let unit = TestDevice::start(&[(0, 1), (FROST, 0)], &holding);
    (room, unit)
}

impl Station {
    /// It has not read anything yet.
    fn start() -> Self {
        let (room, unit) = devices();
        let folder = folder(&room, &unit);
        let project = Project::load(folder.path()).expect("a project");
        let path = folder.path().to_owned();
        let (polls, orders) = mpsc::unbounded_channel();
        let (tell, port) = std::sync::mpsc::channel();
        let bms = thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread();
            let runtime = { runtime }.enable_all().build().expect("a runtime");
            runtime.block_on(serve(&path, project, orders, &tell));
        });
        Self {
            room,
            unit,
            folder,
            port: port.recv().expect("a port"),
            polls: Some(polls),
            bms: Some(bms),
        }
    }

    fn client(&self) -> Client {
        Client::connect(self.port)
    }

    /// Returns when the devices are read.
    fn poll(&self) {
        let (done, is_done) = oneshot::channel();
        let polls = self.polls.as_ref().expect("a BMS");
        polls.send(done).expect("a BMS");
        is_done.blocking_recv().expect("a reading");
    }

    fn control(&self) -> Json {
        let text = fs::read_to_string(self.folder.path().join("control.json"));
        serde_json::from_str(&text.expect("a file")).expect("JSON")
    }
}

async fn serve(
    folder: &Path,
    project: Project,
    mut polls: mpsc::UnboundedReceiver<oneshot::Sender<()>>,
    port: &std::sync::mpsc::Sender<u16>,
) {
    let start = Duration::from_millis(START_MS.unsigned_abs());
    let told = Told::new(&project, TimeZone::Utc);
    let bms = Bms::new(folder, project, SystemTime::UNIX_EPOCH + start);
    let mut bms = bms.expect("a good project");
    let (handle, mut requests) = api::channel();
    let key = Key::new(KEY).expect("a good key");
    let listens = api::listen(told, handle, key).await;
    port.send(listens.expect("a port")).expect("the test");
    loop {
        tokio::select! {
            Some(order) = requests.next() => {
                if bms.answer(order) {
                    requests.tell_change();
                }
            }
            poll = polls.recv() => {
                let Some(done) = poll else { return };
                let now = bms.next();
                bms.poll(now, now).await;
                requests.tell_change();
                done.send(()).expect("the test");
            }
        }
    }
}

impl Drop for Station {
    fn drop(&mut self) {
        self.polls = None;
        if let Some(bms) = self.bms.take() {
            let ended = bms.join();
            assert!(ended.is_ok() || thread::panicking(), "the BMS panicked");
        }
    }
}

fn set_setpoint(point: &str, value: f64) -> Json {
    json!({ "type": "set-setpoint", "point": point, "value": value })
}

#[track_caller]
fn assert_refused(client: &mut Client, command: &Json, reason: &str) {
    let refused = client.command(command).expect_err("should be refused");
    assert!(refused.contains(reason), "{refused}");
}

// Who may connect.

fn try_connect(port: u16, headers: &[(&'static str, &str)]) -> Option<StatusCode> {
    Client::connect_with(port, headers).err()
}

#[test]
fn a_client_without_the_right_key_is_refused() {
    let it = Station::start();
    let with = |offers: &str| try_connect(it.port, &[("Sec-WebSocket-Protocol", offers)]);
    assert_eq!(try_connect(it.port, &[]), Some(StatusCode::UNAUTHORIZED));
    assert_eq!(with(SUBPROTOCOL), Some(StatusCode::UNAUTHORIZED));
    let mut wrong = KEY.to_owned();
    wrong.replace_range(KEY.len() - 1.., "x");
    for wrong in [&*wrong, &KEY[1..], &format!("{KEY}x")] {
        let offers = format!("{SUBPROTOCOL}, {wrong}");
        assert_eq!(with(&offers), Some(StatusCode::UNAUTHORIZED), "{wrong}");
    }
    assert_eq!(with(&format!("{SUBPROTOCOL}, {KEY}")), None);
}

#[test]
fn a_browser_is_refused_even_with_the_right_key() {
    let it = Station::start();
    let offers = format!("{SUBPROTOCOL}, {KEY}");
    // A page in a sandbox says "null", and a server on this computer is a web page too.
    let local = format!("http://127.0.0.1:{}", it.port);
    for origin in ["https://example.com", "null", "file://", &*local] {
        let headers = [("Sec-WebSocket-Protocol", &*offers), ("Origin", origin)];
        let refused = try_connect(it.port, &headers);
        assert_eq!(refused, Some(StatusCode::FORBIDDEN), "{origin}");
    }
}

#[test]
fn a_message_that_cannot_be_answered_ends_the_connection() {
    let it = Station::start();
    for text in ["hello", "{}", r#"{"id":1}"#] {
        let mut client = it.client();
        client.send(text.to_owned());
        let why = client.end().expect("a reason");
        assert_eq!(why, "send JSON with an id and a command");
    }
    let mut client = it.client();
    let command = json!({ "type": "stop-the-building" });
    assert_refused(&mut client, &command, "unknown variant");
}

// What a client is told.

#[test]
fn a_client_gets_the_project_once_and_then_only_what_changes() {
    let it = Station::start();
    let mut client = it.client();
    let told = client.next();
    assert_eq!(told["type"], "project");
    assert_eq!(told["name"], "Test");
    assert_eq!(told["time_zone"], "utc");
    let register = |table: &str, address: u16| json!({ "type": "register", "table": table, "address": address });
    let expected = json!({
        "id": "room",
        "name": "Device room",
        "protocol": "modbus-tcp",
        "address": it.room.address.to_string(),
        "points": [
            {
                "id": "room/temperature", "writable": false, "place": register("input", ROOM),
                "range": { "unit": "°C", "min": -50.0, "max": 100.0, "step": 0.1 },
            },
            {
                "id": "room/setpoint", "writable": true, "place": register("holding", ROOM_SETPOINT),
                "range": { "unit": "°C", "min": -50.0, "max": 100.0, "step": 0.1 },
            },
        ],
    });
    assert_eq!(told["devices"][0], expected);
    let running = &told["devices"][1]["points"][0];
    let switch = json!({
        "id": "unit/running", "writable": false, "place": register("input", 0),
    });
    assert_eq!(*running, switch);
    let expected = json!({
        "points": ["room/temperature"], "interval_s": 10.0, "keep_days": 30.0,
    });
    assert_eq!(told["trends"], expected);

    let first = client.next();
    assert_eq!(first["type"], "state");
    assert_eq!(first["time_ms"], Json::Null);
    assert_eq!(first["devices"]["room"], json!({ "contact": "never-read" }));
    assert_eq!(first["alarms"], json!([]));

    it.poll();
    let read = client.next();
    assert_eq!(read["time_ms"], START_MS);
    assert_eq!(read["devices"]["room"], json!({ "contact": "online" }));
    let room = json!({ "contact": "online", "value": 21.0, "read_at_ms": START_MS });
    assert_eq!(read["points"]["room/temperature"], room);
    let auto = json!({
        "contact": "online", "value": true, "read_at_ms": START_MS, "asked_for": true,
    });
    assert_eq!(read["points"]["unit/auto"], auto);
    assert_eq!(read["control"]["period"], "open");
    assert_eq!(read["control"]["schedule"], it.control()["schedule"]);
    assert_eq!(read["control"]["room_setpoint"], "room/setpoint");
    assert!(read.get("alarms").is_none(), "{read}");

    it.poll();
    let next = client.next();
    assert_eq!(next["type"], "state");
    assert_eq!(next["devices"], json!({}));
    assert!(next.get("control").is_none(), "{next}");

    // One that comes later is told everything too.
    let mut late = it.client();
    assert_eq!(late.next(), told);
    let first = late.next();
    assert_eq!(first["points"].as_object().map(|it| it.len()), Some(7));
    assert_eq!(first["control"]["period"], "open");
}

#[test]
fn a_silent_device_is_silent_here_whatever_it_is_really_like() {
    let it = Station::start();
    it.poll();
    it.room.behave(Behaviour::Closes);
    it.room.set_input(ROOM, 150);
    for _ in 0..TRIES {
        it.poll();
    }
    let mut client = it.client();
    client.wait_until("silent", |state| {
        state["devices"]["room"]["contact"] == "silent"
    });
    let room = json!({ "contact": "silent", "value": 21.0, "read_at_ms": START_MS });
    assert_eq!(client.state["points"]["room/temperature"], room);
    assert_eq!(client.state["devices"]["unit"]["contact"], "online");
    let alarm = Client::alarm(&client.state, "contact/room");
    assert_eq!(alarm["state"], "active");
    assert_eq!(alarm["device"], "room");
}

#[test]
fn a_client_sees_the_last_requests_on_the_network() {
    let it = Station::start();
    it.poll();
    let mut client = it.client();
    client.wait_until("a request", |state| state["requests"][0].is_object());
    let requests = client.state["requests"].as_array().expect("a list");
    // Two for the room, and for the unit one of each table and one behind a gap.
    assert_eq!(requests.len(), 5);
    // The device knows the BMS by this address, and so does whoever looks at the device.
    let from = it.room.state().client.expect("a connection").to_string();
    let message = json!({
        "protocol": "modbus-tcp", "action": "read", "table": "input", "address": ROOM, "count": 1,
        "registers": [210],
    });
    let expected = json!({
        "number": 1, "time_ms": START_MS, "device": "room", "from": from, "message": message,
        "answered": true,
    });
    assert_eq!(requests[0], expected);

    client
        .command(&set_setpoint("room/setpoint", 22.0))
        .expect("accepted");
    it.poll();
    let writes = |state: &Json| {
        let requests = state["requests"].as_array().cloned().unwrap_or_default();
        let writes = requests
            .into_iter()
            .filter(|it| it["message"]["action"] == "write");
        writes
            .filter(|it| it["device"] == "room")
            .collect::<Vec<_>>()
    };
    client.wait_until("a write", |state| !writes(state).is_empty());
    let write = writes(&client.state).remove(0)["message"].clone();
    assert_eq!(write["table"], "holding");
    assert_eq!(write["registers"], json!([220]));

    // The numbers go on without a gap, and nothing is told twice.
    let numbers = client.state["requests"].as_array().expect("a list").iter();
    let numbers: Vec<_> = numbers.filter_map(|it| it["number"].as_u64()).collect();
    let count = numbers.len() as u64;
    assert_eq!(numbers, (1..=count).collect::<Vec<_>>());

    it.room.behave(Behaviour::Closes);
    it.poll();
    client.wait_until("a problem", |state| {
        let requests = state["requests"].as_array();
        let mut requests = requests.into_iter().flatten();
        requests.any(|it| {
            let has_values = it["message"].get("registers").is_some();
            it["problem"].is_string() && !has_values && it["answered"] == false
        })
    });
}

// What a client can do.

#[test]
fn a_setpoint_is_written_at_the_next_reading() {
    let it = Station::start();
    it.poll();
    let mut client = it.client();
    let command = set_setpoint("room/setpoint", 22.5);
    client.command(&command).expect("accepted");
    client.wait_until("asked for", |state| {
        state["points"]["room/setpoint"]["asked_for"] == 22.5
    });
    assert_eq!(client.state["points"]["room/setpoint"]["value"], 21.0);
    assert_eq!(it.room.writes(), []);
    it.poll();
    assert_eq!(it.room.writes(), [(ROOM_SETPOINT, 225)]);
    client.wait_until("written", |state| {
        state["points"]["room/setpoint"]["value"] == 22.5
    });

    // Someone else changes it, and a person asks for the same as before.
    it.room.set(ROOM_SETPOINT, 180);
    it.poll();
    it.poll();
    assert_eq!(it.room.writes(), []);
    client.command(&command).expect("accepted");
    it.poll();
    it.poll();
    assert_eq!(it.room.writes(), [(ROOM_SETPOINT, 225)]);
}

#[test]
fn a_setpoint_that_makes_no_sense_is_refused() {
    let it = Station::start();
    it.poll();
    let mut client = it.client();
    for (point, value, reason) in [
        ("room/setpoint", 101.0, "out of range"),
        ("room/temperature", 21.0, "can only be read"),
        ("room/other", 21.0, "no such point"),
        ("unit/auto", 1.0, "a number was given for a switch"),
        ("unit/supply-air-setpoint", 20.0, "the BMS adjusts this one"),
        ("room", 21.0, "is not a device and a point"),
    ] {
        assert_refused(&mut client, &set_setpoint(point, value), reason);
    }
    it.unit.asked();
    it.poll();
    // The first decisions of the BMS itself, and nothing else.
    let writes = it.unit.writes();
    assert_eq!(writes, [(AUTO, 1), (SUPPLY_AIR, 240)]);
    assert_eq!(it.room.writes(), []);
}

#[test]
fn a_new_schedule_counts_and_is_stored() {
    let it = Station::start();
    it.poll();
    let before = it.control();
    let mut client = it.client();
    let day = json!({ "unit_start": "05:30", "start": "09:00", "end": "24:00" });
    let schedule = json!({ "monday": day, "sunday": day });
    let command = json!({ "type": "set-schedule", "schedule": schedule });
    client.command(&command).expect("accepted");
    client.wait_until("a new schedule", |state| {
        state["control"]["schedule"] == schedule
    });
    it.poll();
    // It is 08:00.
    client.wait_until("another period", |state| {
        state["control"]["period"] == "warm-up"
    });

    let after = it.control();
    assert_eq!(after["schedule"], schedule);
    assert_eq!(after["supply_air"], before["supply_air"]);
    assert_eq!(after["format_version"], before["format_version"]);

    let day = json!({ "unit_start": "05:30", "start": "09:00", "end": "08:00" });
    let command = json!({ "type": "set-schedule", "schedule": { "monday": day } });
    assert_refused(&mut client, &command, "end must be later than start");
    assert_eq!(it.control(), after);

    // A person has made a mistake in the rest of the file.
    let mut wrong = after;
    wrong["supply_air"]["gain"] = json!(0);
    write(it.folder.path(), "control.json", &wrong);
    let command = json!({ "type": "set-schedule", "schedule": {} });
    assert_refused(&mut client, &command, "a mistake in another place");
    it.poll();
    assert_eq!(client.state["control"]["schedule"], schedule);
}

#[test]
fn an_acknowledge_is_written_to_the_device() {
    let it = Station::start();
    it.unit.set_input(FROST, 1);
    it.poll();
    let mut client = it.client();
    client.wait_until("an alarm", |state| {
        Client::alarm(state, "frost")["state"] == "active"
    });
    let expected = json!({
        "id": "frost", "text": "Frost", "priority": "high", "device": "unit",
        "point": "unit/frost-alarm", "state": "active", "since_ms": START_MS,
    });
    assert_eq!(Client::alarm(&client.state, "frost"), expected);

    let command = json!({ "type": "acknowledge", "alarm": "frost" });
    client.command(&command).expect("accepted");
    client.wait_until("acknowledged", |state| {
        Client::alarm(state, "frost")["state"] == "acknowledged"
    });
    it.unit.asked();
    it.poll();
    assert!(it.unit.writes().contains(&(ACKNOWLEDGE, 1)));
    it.unit.set_input(FROST, 0);
    it.poll();
    client.wait_until("over", |state| state["alarms"] == json!([]));
    assert_refused(&mut client, &command, "there is no alarm");
}

#[test]
fn a_client_can_ask_for_a_trend() {
    let it = Station::start();
    for room in [210, 211, 212] {
        it.room.set_input(ROOM, room);
        it.poll();
    }
    let mut client = it.client();
    let trend =
        |from: Json| json!({ "type": "get-trend", "point": "room/temperature", "from_ms": from });
    let all = client.command(&trend(Json::Null)).expect("a trend");
    assert_eq!(all["type"], "trend");
    let times = [START_MS, START_MS + 10_000, START_MS + 20_000];
    assert_eq!(all["times_ms"], json!(times));
    assert_eq!(all["values"], json!([21.0, 21.1, 21.2]));
    let last = client.command(&trend(json!(times[2])));
    assert_eq!(last.expect("a trend")["values"], json!([21.2]));

    let other = json!({ "type": "get-trend", "point": "room/setpoint" });
    assert_refused(&mut client, &other, "this point is not stored");
}

// The program.

#[test]
fn the_program_serves_the_app_until_it_is_gone() {
    let (room, unit) = devices();
    let folder = folder(&room, &unit);
    let mut bms = Program::start(folder.path());
    let mut client = Client::connect(bms.port);
    assert_eq!(client.next()["time_zone"], "computer");
    client.wait_until("a reading", |state| {
        state["points"]["room/temperature"]["value"] == 21.0
    });
    // An answer comes also while it waits for the time of the next reading.
    let trend = json!({ "type": "get-trend", "point": "room/temperature" });
    let trend = client.command(&trend).expect("a trend");
    assert_eq!(trend["values"], json!([21.0]));

    drop(bms.child.stdin.take());
    let ended = bms.child.wait().expect("an end");
    assert!(ended.success(), "{ended}");
}

#[test]
fn the_program_refuses_a_bad_key() {
    let (room, unit) = devices();
    let folder = folder(&room, &unit);
    let mut bms = Command::new(env!("CARGO_BIN_EXE_bsim-bms"))
        .arg("run")
        .arg(folder.path())
        .arg("--api")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bsim-bms should start");
    let mut stdin = bms.stdin.take().expect("standard input");
    writeln!(stdin, "too-short").expect("a line");
    let output = bms.wait_with_output().expect("an end");
    assert_eq!(output.status.code(), Some(1));
    let problem = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(problem.contains("at least 32 characters"), "{problem}");
    assert_eq!(output.stdout, b"");
}

// The types of the app.

#[test]
fn the_types_of_the_app_are_up_to_date() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/shared/bms-api.ts");
    let text = fs::read_to_string(path).unwrap_or_default();
    assert!(
        text == typescript(),
        "app/src/shared/bms-api.ts is out of date. Write it again with \
         `cargo run -p bsim-bms --example write_bms_api_types`"
    );
}
