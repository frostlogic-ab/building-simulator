//! The local API: who may connect, what a client is told, and what it can do.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bsim_core::api::{Folders, Key, SUBPROTOCOL, Server, typescript};
use bsim_core::clock::{Clock, Control, Mode, Speed, steps_in};
use bsim_core::equipment::{library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::values::{Value as PointValue, ValueSpec};
use bsim_core::model::{Building, Id, file};
use bsim_core::points::{Access, Actuator, Kind, PointId, PointSpec, Points, SafePosition, Sensor};
use bsim_core::protocols::bacnet::Bacnet;
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{Device, Protocol, Servers};
use bsim_core::simulation::{self, Request, Simulation};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::{Error, HandshakeError, Message, WebSocket, client};

const KEY: &str = "a-key-for-tests-with-40-characters-in-it";
const VALVE: &str = "ahu-1/heating-valve";
const SETPOINT: &str = "ahu-1/supply-air-setpoint";
const SUPPLY_AIR: &str = "ahu-1/supply-air";
const ROOM_SETPOINT: &str = "room-unit-1/setpoint";

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);

fn one_room() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room")
}

fn building() -> Building {
    file::load(&one_room(), &library()).expect("one-room should be valid")
}

fn run(clock: &mut Clock<Simulation>, time: Duration) {
    clock.control().set_mode(Mode::Batch);
    clock.run_until(clock.control().status().now.step() + steps_in(time));
}

/// A unit with a slow valve, a setpoint and a sensor.
fn unit() -> Points {
    let mut points = Points::default();
    let device = Id::try_from("ahu-1".to_owned()).expect("a valid id");
    let mut add = |value: ValueSpec, kind: Kind, first: f64| {
        points.add(
            device.clone(),
            PointSpec::new(value, kind),
            PointValue::Number(first),
        );
    };
    let valve = Actuator {
        travel_time: Duration::from_secs(120),
        safe_position: SafePosition::Stay,
        position_sensor: None,
        access: Access::ReadWrite,
    };
    add(
        ValueSpec::number("heating-valve", "%", 0.0, 100.0),
        Kind::Actuator(valve),
        0.0,
    );
    add(
        ValueSpec::number("supply-air-setpoint", "°C", 10.0, 40.0),
        Kind::Setpoint,
        18.0,
    );
    add(
        ValueSpec::number("supply-air", "°C", -40.0, 100.0),
        Kind::Sensor(Sensor::default()),
        17.0,
    );
    points
}

/// A running simulation with the API. It ends when this is dropped.
struct Core {
    control: Control<Request>,
    port: u16,
    clock: Option<JoinHandle<()>>,
}

impl Core {
    fn start(points: Points, mode: Mode) -> Self {
        Self::serve(Simulation::start_with(building(), points), mode)
    }

    fn serve(clock: Clock<Simulation>, mode: Mode) -> Self {
        Self::serve_in(Folders::default(), clock, mode)
    }

    fn serve_in(folders: Folders, mut clock: Clock<Simulation>, mode: Mode) -> Self {
        let control = clock.control();
        control.set_mode(mode);
        let key = Key::new(KEY).expect("a good key");
        // Nothing listens there, but the addresses are those of `bsim-core addresses`.
        let devices = Device::all(clock.simulated());
        let mut network = Modbus::default().address_lists(&devices);
        network.extend(Bacnet::default().address_lists(&devices));
        let server = Server::start_in(folders, control.clone(), key, network);
        let server = server.expect("the server should start");
        let port = server.port();
        let clock = thread::spawn(move || {
            clock.run();
            drop(server);
        });
        Self {
            control,
            port,
            clock: Some(clock),
        }
    }

    fn client(&self) -> Client {
        Client::connect(self.port)
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.control.stop();
        if let Some(clock) = self.clock.take() {
            let ended = clock.join();
            assert!(ended.is_ok() || thread::panicking(), "the clock panicked");
        }
    }
}

struct Client {
    socket: WebSocket<TcpStream>,
    requests: u32,
}

impl Client {
    fn connect(port: u16) -> Self {
        let offers = format!("{SUBPROTOCOL}, {KEY}");
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("a connection");
        Self::connect_over(stream, &[("Sec-WebSocket-Protocol", &offers)])
            .unwrap_or_else(|status| panic!("refused with {status}"))
    }

    /// Fails with the status when the server refuses.
    fn connect_over(
        stream: TcpStream,
        headers: &[(&'static str, &str)],
    ) -> Result<Self, StatusCode> {
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        let port = stream.peer_addr().expect("an address").port();
        let address = format!("ws://127.0.0.1:{port}");
        let mut request = address.into_client_request().expect("a request");
        for (name, value) in headers {
            let value = HeaderValue::from_str(value).expect("a header");
            request.headers_mut().insert(*name, value);
        }
        match client(request, stream) {
            Ok((socket, _)) => Ok(Self {
                socket,
                requests: 0,
            }),
            Err(HandshakeError::Failure(Error::Http(response))) => Err(response.status()),
            Err(error) => panic!("no answer to the handshake: {error}"),
        }
    }

    fn next(&mut self) -> Value {
        match self.socket.read().expect("a message") {
            Message::Text(text) => serde_json::from_str(&text).expect("JSON"),
            other => panic!("expected text, got {other:?}"),
        }
    }

    fn next_of(&mut self, kinds: &[&str]) -> Value {
        loop {
            let message = self.next();
            if kinds.iter().any(|kind| message["type"] == *kind) {
                return message;
            }
        }
    }

    fn state(&mut self) -> Value {
        self.next_of(&["state"])
    }

    /// The first state for which `is_it` holds.
    fn state_where(&mut self, is_it: impl Fn(&Value) -> bool) -> Value {
        loop {
            let state = self.state();
            if is_it(&state) {
                return state;
            }
        }
    }

    fn send(&mut self, text: String) {
        self.socket.send(Message::text(text)).expect("a connection");
    }

    /// Sends a command, and returns why it was refused, if it was.
    fn command(&mut self, command: Value) -> Result<(), String> {
        self.requests += 1;
        let id = self.requests;
        self.send(json!({ "id": id, "command": command }).to_string());
        let answer = self.next_of(&["accepted", "refused"]);
        assert_eq!(answer["id"], id, "{answer}");
        match answer["reason"].as_str() {
            None => Ok(()),
            Some(reason) => Err(reason.to_owned()),
        }
    }

    #[track_caller]
    fn assert_refused(&mut self, command: Value, reason: &str) {
        let refused = self.command(command).expect_err("should be refused");
        assert!(refused.contains(reason), "{refused}");
    }
}

fn write(point: &str, value: impl Into<Value>) -> Value {
    json!({ "type": "write", "point": point, "value": value.into() })
}

// Saving.

#[test]
fn a_client_can_save_the_building_and_is_told_when_it_must() {
    let folder = TempDir::new().expect("a temporary folder");
    let home = folder.path().join("home");
    file::save(&building(), &home).expect("the building can be saved");
    let clock = Simulation::start(building());
    let folders = Folders {
        building: Some(home.clone()),
        ..Folders::default()
    };
    let core = Core::serve_in(folders, clock, Mode::Paused);
    let mut client = core.client();
    let is_unsaved = |state: &Value| state["has_unsaved_changes"] == json!(true);
    assert_eq!(client.next()["differences"], Value::Null);
    assert!(!is_unsaved(&client.state()));

    let resize = |pressure: f64| {
        let sizes = json!({ "supply-fan-pressure": pressure });
        json!({ "type": "resize", "equipment": "ahu-1", "sizes": sizes })
    };
    let load = |folder: &Path| file::load(folder, &library()).expect("a building");
    assert_eq!(client.command(resize(400.0)), Ok(()));
    client.state_where(is_unsaved);
    assert_eq!(load(&home), building());
    assert_eq!(client.command(json!({ "type": "save" })), Ok(()));
    client.state_where(|it| !is_unsaved(it));
    assert_ne!(load(&home), building());

    // What is undone is not in the files any more.
    assert_eq!(client.command(json!({ "type": "undo" })), Ok(()));
    client.state_where(is_unsaved);

    let save_as = |folder: &Path| json!({ "type": "save-as", "folder": folder });
    client.assert_refused(save_as(Path::new("copy")), "is not a complete path");
    client.assert_refused(save_as(folder.path()), "Choose a new folder");
    let copy = folder.path().join("new/copy");
    assert_eq!(client.command(save_as(&copy)), Ok(()));
    client.state_where(|it| !is_unsaved(it));
    assert_eq!(load(&copy), building());

    // From now on, that is its folder.
    assert_eq!(client.command(resize(300.0)), Ok(()));
    assert_eq!(client.command(json!({ "type": "save" })), Ok(()));
    assert_ne!(load(&copy), building());
    assert_ne!(load(&copy), load(&home));
}

#[test]
fn a_building_without_a_folder_says_so_when_it_is_saved() {
    let core = Core::start(unit(), Mode::Paused);
    let mut client = core.client();
    client.assert_refused(json!({ "type": "save" }), "has no folder");
}

#[test]
fn a_client_can_save_a_moment_and_is_told_what_does_not_match_later() {
    let folder = TempDir::new().expect("a temporary folder");
    // The folder of the file is made.
    let file = folder.path().join("moments/noon.json");
    let core = Core::serve(Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    assert_eq!(client.command(write(ROOM_SETPOINT, 23.5)), Ok(()));
    let command = json!({ "type": "save-moment", "file": file });
    assert_eq!(client.command(command), Ok(()));
    client.assert_refused(
        json!({ "type": "save-moment", "file": "noon.json" }),
        "is not a complete path",
    );
    drop(core);

    let text = fs::read_to_string(&file).expect("a file");
    let renamed = text.replace("\"shut-off-valve-1\"", "\"another-valve\"");
    let moment = SavedMoment::read("noon.json", &renamed).expect("a moment");
    let clock = Simulation::start_from(building(), &moment).expect("it is of this building");
    let core = Core::serve(clock, Mode::Paused);
    let mut client = core.client();
    assert_eq!(
        client.next()["differences"],
        json!([
            "The equipment \"another-valve\" is no longer in the building",
            "The equipment \"shut-off-valve-1\" is new, and starts from normal values",
        ])
    );
    let state = client.state();
    assert_eq!(state["points"][ROOM_SETPOINT]["commanded"], 23.5);
    assert_eq!(state["has_unsaved_changes"], json!(false));
}

#[test]
fn a_client_copies_a_template_and_saves_the_building_as_one() {
    let folder = TempDir::new().expect("a temporary folder");
    let own = folder.path().join("templates");
    let folders = Folders {
        building: Some(one_room()),
        templates: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates")),
        own_templates: Some(own.clone()),
        ..Folders::default()
    };
    let core = Core::serve_in(folders, Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    let list = json!({ "type": "list-templates" });
    let answer = client.ask(list.clone());
    assert_eq!(answer["problems"], json!([]));
    let templates = answer["templates"].as_array().expect("a list");
    let mut offices = templates.iter().filter(|it| it["id"] == "office");
    let office = offices.next().expect("the office");
    assert_eq!(office["is_own"], false);
    let options = office["options"].as_array().expect("a list");
    let kind = |id: &str| {
        let mut options = options.iter();
        &options.find(|it| it["id"] == id).expect("an option")["kind"]
    };
    let hours = json!({ "start": "07:00", "end": "19:00" });
    assert_eq!(kind("opening-hours")["default"], hours);
    let years = json!([{ "id": "stockholm-2019", "name": "Stockholm, 2019" }]);
    assert_eq!(kind("weather")["choices"], years);
    assert_eq!(kind("season")["type"], "choice");

    let copy = |template: &str, to: &Path, options: Value| json!({ "type": "copy-template", "template": template, "folder": to, "options": options });
    let to = folder.path().join("office");
    let options = json!({ "season": "summer", "people": 30 });
    let copied = client.ask(copy("office", &to, options.clone()));
    assert_eq!(copied["type"], "template-copied", "{copied}");
    assert_eq!(copied["folder"], json!(to));
    let moment = PathBuf::from(copied["moment"].as_str().expect("a file"));
    let made = file::load(&to, &library()).expect("a building");
    let moment = SavedMoment::load(&moment).expect("a moment");
    assert!(Simulation::start_from(made, &moment).is_ok());

    client.assert_refused(copy("office", &to, options), "Choose a new folder");
    let new = folder.path().join("new");
    client.assert_refused(copy("office", Path::new("new"), json!({})), "complete path");
    client.assert_refused(copy("../office", &new, json!({})), "is not an id");
    client.assert_refused(
        copy("ship", &new, json!({})),
        "there is no template \"ship\"",
    );

    // With the state that it has now.
    assert_eq!(client.command(write(ROOM_SETPOINT, 23.5)), Ok(()));
    let save = |name: &str| json!({ "type": "save-as-template", "name": name });
    assert_eq!(client.command(save("One warm room")), Ok(()));
    client.assert_refused(save("One warm room"), "already a template");
    client.assert_refused(save("Office"), "already a template");
    let answer = client.ask(list);
    let last = answer["templates"].as_array().expect("a list").last();
    let last = last.expect("a template");
    assert_eq!(
        (&last["id"], &last["is_own"]),
        (&json!("one-warm-room"), &json!(true))
    );
    assert!(own.join("one-warm-room/bms/control.json").is_file());
    let copied = client.ask(copy("one-warm-room", &new, json!({})));
    let moment = PathBuf::from(copied["moment"].as_str().expect("a file"));
    let moment = SavedMoment::load(&moment).expect("a moment");
    let made = file::load(&new, &library()).expect("a building");
    let clock = Simulation::start_from(made, &moment).expect("its moment");
    let points = clock.simulated().points();
    let setpoint = points.values(&ROOM_SETPOINT.parse().expect("a point"));
    let setpoint = setpoint.and_then(|it| it.commanded);
    assert_eq!(setpoint, Some(PointValue::Number(23.5)));
}

// Who may connect.

/// As the film view does it: it shuts the heating in one shot, and leaves everything as it was.
#[test]
fn a_client_goes_back_to_a_kept_moment_and_is_told_everything_anew() {
    let folder = TempDir::new().expect("a temporary folder");
    let folders = Folders {
        building: Some(folder.path().join("home")),
        recordings: Some(folder.path().join("recordings")),
        ..Folders::default()
    };
    let core = Core::serve_in(folders, Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    let first = client.state();
    assert_eq!(first["went_back"], Value::Null);
    let back = json!({ "type": "return-to-moment", "keep": false });
    client.assert_refused(back.clone(), "no moment is kept");

    let record = json!({ "type": "start-recording", "interval": 1 });
    assert_eq!(client.command(record), Ok(()));
    let keep = json!({ "type": "keep-moment" });
    client.assert_refused(keep.clone(), "a recording cannot go back");
    assert_eq!(client.command(json!({ "type": "stop-recording" })), Ok(()));
    assert_eq!(client.command(keep), Ok(()));

    let point = |x: f64| json!({ "x_m": x, "y_m": 0.0, "z_m": 1.0 });
    let film = |duration: f64| {
        let camera =
            json!({ "position": point(9.0), "target": point(0.0), "duration_s": duration });
        json!({ "shots": [{ "name": "One", "speed": 60.0, "camera": [camera] }] })
    };
    let set = |film: Value| json!({ "type": "set-film", "film": film });
    client.assert_refused(set(film(0.0)), "a shot takes from 0.5 to 600 seconds");
    assert_eq!(client.command(set(film(4.0))), Ok(()));
    let told = client.state_where(|it| it["model"]["film"] != Value::Null);
    assert_eq!(told["model"]["film"], film(4.0));
    assert_eq!(told["has_unsaved_changes"], true);

    let shut = json!({
        "type": "change-physically", "point": "shut-off-valve-1/open", "value": false
    });
    assert_eq!(client.command(shut), Ok(()));
    client.state_where(|it| it["points"]["shut-off-valve-1/open"]["true_value"] == false);
    core.control.set_mode(Mode::Batch);
    client.state_where(|it| it["seconds"].as_f64() > Some(3600.0));
    core.control.set_mode(Mode::Paused);
    // What is saved now is the building with its shots, without what a shot has done to it.
    assert_eq!(client.command(json!({ "type": "save" })), Ok(()));
    let saved = file::load(&folder.path().join("home"), &library()).expect("a building");
    assert_eq!(saved.film().map(|it| it.shots.len()), Some(1));
    assert_eq!(saved.equipment(), building().equipment());
    let file = folder.path().join("moment.json");
    assert_eq!(
        client.command(json!({ "type": "save-moment", "file": file })),
        Ok(())
    );
    let moment: Value = serde_json::from_slice(&fs::read(file).expect("a file")).expect("JSON");
    assert_eq!(moment["step"], 0);

    assert_eq!(client.command(back), Ok(()));
    let state = client.state_where(|it| it["went_back"] == true);
    assert_eq!(state["seconds"], first["seconds"]);
    assert_eq!(state["points"], first["points"]);
    assert_eq!(state["priorities"], first["priorities"]);
    assert_eq!(state["flows"], first["flows"]);
    assert_eq!(state["room_temperatures"], first["room_temperatures"]);
    assert_eq!(state["people_in_rooms"], first["people_in_rooms"]);
    assert_eq!(state["activity"], json!([]));
    assert_eq!(state["can_undo"], false);
    assert_eq!(state["has_unsaved_changes"], false);
    assert_eq!(client.state()["went_back"], Value::Null);
}

/// Its window was closed in the middle of a shot.
#[test]
fn the_run_goes_back_when_the_client_that_kept_a_moment_leaves() {
    let core = Core::serve(Simulation::start(building()), Mode::Paused);
    let mut other = core.client();
    let first = other.state();
    let mut client = core.client();
    assert_eq!(client.command(json!({ "type": "keep-moment" })), Ok(()));
    let shut = json!({
        "type": "change-physically", "point": "shut-off-valve-1/open", "value": false
    });
    assert_eq!(client.command(shut), Ok(()));
    other.state_where(|it| it["points"]["shut-off-valve-1/open"]["true_value"] == false);

    drop(client);
    let back = other.state_where(|it| it["went_back"] == true);
    assert_eq!(back["points"]["shut-off-valve-1/open"]["true_value"], true);
    assert_eq!(back["seconds"], first["seconds"]);
    other.state_where(|it| it["mode"]["type"] == "live");
    // It has nothing left to go back to.
    let again = json!({ "type": "return-to-moment", "keep": false });
    other.assert_refused(again, "no moment is kept");
}

/// Someone else records the run in the meantime. A recording has one line of time.
#[test]
fn a_recording_ends_before_the_run_goes_back_because_a_client_has_left() {
    let folder = TempDir::new().expect("a temporary folder");
    let folders = recordings_in(folder.path());
    let core = Core::serve_in(
        folders,
        Simulation::start(building()),
        Mode::Fast(Speed::MAX),
    );
    let mut other = core.client();
    other.state_where(|it| it["seconds"].as_f64() > Some(60.0));
    let mut client = core.client();
    assert_eq!(client.command(json!({ "type": "keep-moment" })), Ok(()));
    let record = json!({ "type": "start-recording", "interval": 1 });
    assert_eq!(other.command(record), Ok(()));
    other.state_where(|it| it["recording"]["seconds"].as_f64() > Some(300.0));

    drop(client);
    let back = other.state_where(|it| it["went_back"] == true);
    assert_eq!(back["recording"], Value::Null);
    let list = other.ask(json!({ "type": "list-recordings" }));
    let made = &list["recordings"][0];
    // Its end is known, so its file is complete.
    assert!(made["length"].as_f64() > Some(300.0), "{list}");
}

fn try_connect(core: &Core, headers: &[(&'static str, &str)]) -> Option<StatusCode> {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, core.port)).expect("a connection");
    Client::connect_over(stream, headers).err()
}

#[test]
fn a_client_without_the_right_key_is_refused() {
    let core = Core::start(unit(), Mode::Paused);
    let with = |offers: &str| try_connect(&core, &[("Sec-WebSocket-Protocol", offers)]);

    assert_eq!(try_connect(&core, &[]), Some(StatusCode::UNAUTHORIZED));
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
fn a_web_page_is_refused_even_with_the_right_key() {
    let core = Core::start(unit(), Mode::Paused);
    let offers = format!("{SUBPROTOCOL}, {KEY}");
    let port = core.port;
    // A page in a sandbox says "null", and a server on this computer is a web page too.
    let local = format!("http://127.0.0.1:{port}");
    for origin in ["https://example.com", "null", "file://", &*local] {
        let headers = [("Sec-WebSocket-Protocol", &*offers), ("Origin", origin)];
        let refused = try_connect(&core, &headers);
        assert_eq!(refused, Some(StatusCode::FORBIDDEN), "{origin}");
    }
}

#[test]
fn a_key_must_be_hard_to_guess_and_fit_in_a_header() {
    assert!(Key::new(KEY).is_ok());
    for bad in [
        "",
        "too-short",
        &KEY.replace('-', " "),
        &KEY.replace('-', ","),
    ] {
        assert!(Key::new(bad).is_err(), "{bad}");
    }
}

// What a client is told.

#[test]
fn a_client_gets_the_model_once_and_then_only_what_changes() {
    let core = Core::start(unit(), Mode::Paused);
    let mut client = core.client();

    let model = client.next();
    assert_eq!(model["type"], "model");
    assert_eq!(model["name"], building().name());
    assert_eq!(model["equipment"][0]["id"], "ahu-1");
    let points = model["points"].as_array().expect("a list");
    let valve = points.iter().find(|it| it["id"] == VALVE);
    let expected = json!({
        "id": VALVE,
        "kind": "actuator",
        "writable": true,
        "range": { "unit": "%", "min": 0.0, "max": 100.0 },
    });
    assert_eq!(valve, Some(&expected));

    let first = client.next();
    assert_eq!(first["type"], "state");
    assert_eq!(first["mode"], json!({ "type": "paused" }));
    assert_eq!(first["true_speed"], 0.0);
    assert_eq!(
        first["points"][VALVE],
        json!({ "commanded": 0.0, "true_value": 0.0, "decider": "auto" })
    );
    assert_eq!(first["points"][SETPOINT], json!({ "commanded": 18.0 }));
    assert_eq!(
        first["points"][SUPPLY_AIR],
        json!({ "true_value": 17.0, "measured": 17.0 })
    );

    let second = client.next();
    assert_eq!(second["type"], "state");
    assert_eq!(second["points"], json!({}));

    assert_eq!(client.command(write(SETPOINT, 21.5)), Ok(()));
    let changed = client.state_where(|state| state["points"] != json!({}));
    assert_eq!(
        changed["points"],
        json!({ SETPOINT: { "commanded": 21.5 } }),
        "only the point that changed"
    );
    assert_eq!(client.state()["points"], json!({}));
}

#[test]
fn a_client_is_told_where_each_device_is_on_the_network() {
    let core = Core::serve(Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    let model = client.next();
    let network = model["network"].as_array().expect("a list");
    let devices: Vec<_> = network
        .iter()
        .map(|it| (&it["device"], &it["port"]))
        .collect();
    let (unit, room_unit) = (json!("ahu-1"), json!("room-unit-1"));
    let ports = [json!(5021), json!(5022), json!(47808)];
    let expected = [
        (&unit, &ports[0]),
        (&room_unit, &ports[1]),
        (&room_unit, &ports[2]),
    ];
    assert_eq!(devices, expected);
    assert_eq!(network[1]["points"][0]["register"], 30001);
    // Over BACnet too, behind the router.
    assert_eq!(network[2]["device_number"], 1002);
    assert_eq!(network[2]["points"][0]["object_type"], "analog-input");
    assert_eq!(client.state()["silent"], json!([]));
}

#[test]
fn a_client_is_told_the_address_of_a_device_that_is_added() {
    let mut clock = Simulation::start(building());
    clock.control().set_mode(Mode::Paused);
    let servers = Servers::start(&[&Modbus::new(0)], clock.simulated(), clock.control());
    let servers = servers.expect("the devices should be served");
    let key = Key::new(KEY).expect("a good key");
    let server = Server::start(clock.control(), key, servers.address_book());
    let server = server.expect("the server should start");
    let control = clock.control();
    let running = thread::spawn(move || clock.run());

    let mut client = Client::connect(server.port());
    let known = client.next()["network"].clone();
    assert_eq!(known.as_array().map(Vec::len), Some(2));
    let network = |state: &Value| state["model"]["network"].clone();

    let heater = json!({
        "id": "heater-1",
        "name": "Heater",
        "type": "electric-heater",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 4, "z_m": 0 },
    });
    let add = json!({ "type": "add", "equipment": heater, "connections": [] });
    assert_eq!(client.command(add), Ok(()));
    let added = network(&client.state_where(|it| network(it).is_array()));
    assert_eq!([&added[0], &added[1]], [&known[0], &known[1]]);
    assert_eq!(added[2]["device"], "heater-1");
    assert_eq!(added[2]["points"][0]["point"], "power");
    // Someone who connects now is told everything at once.
    assert_eq!(Client::connect(server.port()).next()["network"], added);
    client.send(
        json!({ "id": 9, "command": { "type": "export-addresses", "device": "heater-1", "format": "json" } })
            .to_string(),
    );
    let file = client.next_of(&["address-file", "refused"]);
    let file: Value = serde_json::from_str(file["text"].as_str().expect("a file")).expect("JSON");
    assert_eq!(file, added[2]);

    let moved = json!({
        "type": "move",
        "equipment": "heater-1",
        "room": "room-1",
        "position": { "x_m": 2, "y_m": 4, "z_m": 0 },
        "rotation_deg": 90,
    });
    assert_eq!(client.command(moved), Ok(()));
    let model = client.state_where(|it| it["model"].is_object())["model"].clone();
    assert_eq!(model["equipment"][5]["position"]["x_m"], 2.0);
    assert_eq!(model["network"], Value::Null, "nothing changed there");

    assert_eq!(client.command(json!({ "type": "undo" })), Ok(()));
    assert_eq!(client.command(json!({ "type": "undo" })), Ok(()));
    let removed = network(&client.state_where(|it| network(it).is_array()));
    assert_eq!(removed, known);

    control.stop();
    running.join().expect("the clock should end");
}

/// What `bsim-core addresses` prints.
fn printed_addresses(format: &str) -> String {
    let mut program = Command::new(env!("CARGO_BIN_EXE_bsim-core"));
    program.arg("addresses").arg(one_room());
    let output = program.args(["--format", format]).output();
    let output = output.expect("bsim-core should run");
    assert!(output.status.success());
    String::from_utf8(output.stdout).expect("UTF-8")
}

#[test]
fn the_exported_addresses_are_those_that_the_program_prints() {
    let core = Core::serve(Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    let mut export = |command: Value| {
        client.send(json!({ "id": 7, "command": command }).to_string());
        let answer = client.next_of(&["address-file", "refused"]);
        assert_eq!(answer["id"], 7);
        answer["text"].as_str().map(str::to_owned)
    };
    for format in ["csv", "json"] {
        let all = export(json!({ "type": "export-addresses", "format": format }));
        assert_eq!(all, Some(printed_addresses(format)));
    }

    let one = |device: &str, format: &str| json!({ "type": "export-addresses", "device": device, "format": format });
    let csv = export(one("room-unit-1", "csv")).expect("a file");
    let printed = printed_addresses("csv");
    // Only that for Modbus TCP, which is what the BMS can use.
    let of_device = printed.lines().filter(|it| {
        let is_other = it.starts_with("ahu-1,") || it.contains(",bacnet-ip,");
        !is_other
    });
    assert_eq!(
        csv.lines().collect::<Vec<_>>(),
        of_device.collect::<Vec<_>>()
    );
    let list = export(one("room-unit-1", "json")).expect("a file");
    let list: Value = serde_json::from_str(&list).expect("JSON");
    let printed: Value = serde_json::from_str(&printed_addresses("json")).expect("JSON");
    assert_eq!(list, printed[1]);
    assert_eq!(export(one("heating-valve-1", "csv")), None);
}

/// `one-room` with a closed refrigerant circuit in a box, whose compressor a hand has set
/// to 20%.
fn with_a_refrigerant_circuit() -> Building {
    let quantity = |value: f64, unit: &str| json!({ "value": value, "unit": unit });
    let path = |from: &str, to: &str| json!({ "refrigerant": { "from": from, "to": to } });
    let description = json!({
        "format_version": 1,
        "name": "Box",
        "sizes": [],
        "settings": [{ "id": "speed", "kind": { "number": { "unit": "%", "min": 0, "max": 100 } } }],
        "connections": [],
        "body": [
            {
                "id": "receiver",
                "type": "receiver",
                "paths": path("in", "out"),
                "sizes": { "volume": quantity(5.0, "l"), "charge": quantity(1.0, "kg") },
                "refrigerant": "propane",
            },
            {
                "id": "valve",
                "type": "expansion-valve",
                "paths": path("out", "low"),
                "sizes": { "kvs": quantity(0.01, "m³/h") },
            },
            {
                "id": "compressor",
                "type": "compressor",
                "paths": path("low", "in"),
                "sizes": {
                    "displacement": quantity(1.0, "m³/h"),
                    "clearance": quantity(4.0, "%"),
                    "efficiency": quantity(60.0, "%"),
                },
            },
        ],
        "sensors": [],
        "actuators": [
            { "id": "speed", "moves": ["compressor", "valve"], "by": { "hand": { "setting": "speed" } } },
        ],
        "points": [],
        "look": { "size": { "width_m": 1, "depth_m": 1, "height_m": 1 }, "shapes": [] },
    });
    let folder = TempDir::new().expect("a temporary folder");
    let box_type = folder.path().join("box");
    fs::create_dir(&box_type).expect("a folder");
    fs::write(box_type.join("equipment.json"), description.to_string()).expect("a file");
    let (id, equipment) = load(&box_type).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let mut library = library();
    library.insert(id, equipment);

    for file in fs::read_dir(one_room()).expect("the folder") {
        let file = file.expect("a file").path();
        if file.is_file() {
            let name = file.file_name().expect("a name");
            fs::copy(&file, folder.path().join(name)).expect("a copy");
        }
    }
    let path = folder.path().join("equipment.json");
    let text = fs::read_to_string(&path).expect("a file");
    let mut list: Value = serde_json::from_str(&text).expect("JSON");
    list["equipment"]
        .as_array_mut()
        .expect("a list")
        .push(json!({
            "id": "box-1",
            "name": "Box",
            "type": "box",
            "position": { "x_m": 1, "y_m": 1, "z_m": 1 },
            "settings": { "speed": quantity(20.0, "%") },
        }));
    fs::write(path, list.to_string()).expect("a file");
    file::load(folder.path(), &library).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

#[test]
fn a_client_gets_the_state_in_every_place_of_a_refrigerant_circuit() {
    let clock = Simulation::start(with_a_refrigerant_circuit());
    let core = Core::serve(clock, Mode::Paused);
    let mut client = core.client();
    let first = client.state();
    let circuits = first["refrigerant_circuits"].as_array().expect("a list");
    assert_eq!(circuits.len(), 1);
    let circuit = &circuits[0];
    assert_eq!(circuit["refrigerant"], "Propane");
    assert_eq!(circuit["designation"], "R290");
    let places = circuit["places"].as_array().expect("a list");
    let at: Vec<_> = places.iter().map(|it| it["at"].clone()).collect();
    let between = |it: &str| json!({ "type": "between", "equipment": "box-1", "place": it });
    let receiver =
        json!({ "type": "inside", "equipment": "box-1", "part": "receiver", "section": 0 });
    assert_eq!(
        at,
        [between("in"), between("low"), between("out"), receiver]
    );
    assert_eq!(places[3]["phase"], "mixture");
    // Propane boils at 20 °C at 836 kPa.
    let pressure = places[3]["pressure"].as_f64().expect("a number");
    assert!((pressure - 836.0).abs() < 2.0, "{pressure} kPa");
    let through = |part: &str| json!({ "type": "part", "equipment": "box-1", "part": part });
    let flow = json!({ "through": through("compressor"), "flow": 0.0 });
    assert_eq!(circuit["flows"][0], flow);

    // It is sent again only when something in it has changed.
    assert!(client.state().get("refrigerant_circuits").is_none());
    let step = json!({ "type": "set-mode", "mode": { "type": "step" } });
    assert_eq!(client.command(step), Ok(()));
    let next = client.state_where(|it| it.get("refrigerant_circuits").is_some());
    let flow = &next["refrigerant_circuits"][0]["flows"][0]["flow"];
    assert!(flow.as_f64().expect("a number") > 0.0, "{flow}");
}

/// A small store with a cabinet of each kind.
fn with_cabinets() -> Building {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/cabinets");
    file::load(&folder, &library()).expect("the building should be valid")
}

/// What is told of every display case and of every evaporator in `state`.
#[track_caller]
fn assert_tells_of_cabinets(state: &Value) {
    let cases = &state["cases"];
    assert!(cases["tall-freezer-1/case"]["mist"].is_number(), "{cases}");
    // The cold air of one without doors falls out all the time.
    let spill = &cases["drinks-cabinet/case"]["spill"];
    assert!(spill.as_f64() > Some(0.0), "{cases}");
    assert_eq!(cases["drinks-cabinet/case"].get("mist"), None, "{cases}");
    let coil = &state["frost"]["tall-freezer-1/coil"];
    for value in ["mass", "filled", "drains"] {
        assert!(coil[value].is_number(), "{value} in {coil}");
    }
}

#[test]
fn a_client_gets_the_mist_and_the_cold_air_of_every_display_case() {
    let core = Core::serve(Simulation::start(with_cabinets()), Mode::Paused);
    let mut client = core.client();
    let first = client.state();
    assert!(first["cases"].is_object(), "{}", first["cases"]);
    // It is sent again only when something in it has changed.
    assert!(client.state().get("cases").is_none());
    assert_eq!(client.command(json!({ "type": "keep-moment" })), Ok(()));
    core.control.set_mode(Mode::Batch);
    client.state_where(|it| it["seconds"].as_f64() > Some(60.0));
    core.control.set_mode(Mode::Paused);
    let mut other = core.client();
    let later = other.state();
    assert_tells_of_cabinets(&later);
    assert_ne!(later["cases"], first["cases"]);

    // After the run went back, all of it is told anew.
    let back = json!({ "type": "return-to-moment", "keep": false });
    assert_eq!(client.command(back), Ok(()));
    let state = client.state_where(|it| it["went_back"] == true);
    assert_eq!(state["cases"], first["cases"]);
    assert_eq!(state["frost"], first["frost"]);
}

#[test]
fn a_recording_has_the_cabinets_in_every_sample() {
    let folder = TempDir::new().expect("a temporary folder");
    let clock = Simulation::start(with_cabinets());
    let core = Core::serve_in(recordings_in(folder.path()), clock, Mode::Paused);
    let mut client = core.client();
    let start = json!({ "type": "start-recording", "interval": 10 });
    assert_eq!(client.command(start), Ok(()));
    core.control.set_mode(Mode::Batch);
    let state = client.state_where(|it| it["recording"]["seconds"].as_f64() > Some(60.0));
    core.control.set_mode(Mode::Paused);
    let stop = json!({ "type": "stop-recording" });
    assert_eq!(client.command(stop), Ok(()));
    let file = &state["recording"]["file"];
    let read = json!({ "type": "read-recording", "file": file, "part": 0 });
    let part = client.ask(read);
    let samples = part["samples"].as_array().expect("a list");
    assert!(samples.len() > 5);
    // The first is from before the air has moved.
    samples[1..].iter().for_each(assert_tells_of_cabinets);
}

#[test]
fn a_client_gets_the_air_and_the_water_in_every_duct_pipe_and_part() {
    let mut clock = Simulation::start(building());
    run(&mut clock, Duration::from_secs(3600));
    let core = Core::serve(clock, Mode::Paused);
    let mut client = core.client();
    let model = client.next_of(&["model"]);
    let first = client.state();
    let flow = |state: &Value, id: &str| {
        let flow = &state["flows"][id];
        ["flow", "start", "end"].map(|it| flow[it].as_f64().unwrap_or_else(|| panic!("{id}: {it}")))
    };
    let sensor = |id: &str| {
        let value = &first["points"][id]["true_value"];
        value.as_f64().expect("a number")
    };
    let connections = model["connections"].as_array().expect("a list").iter();
    for connection in connections.filter(|it| it["medium"] != "electricity") {
        flow(&first, connection["id"].as_str().expect("an id"));
    }

    // The supply air is as warm in all of its duct as where it leaves the unit.
    let [litres, start, end] = flow(&first, "supply-air-duct");
    assert_eq!((start, end), (sensor(SUPPLY_AIR), sensor(SUPPLY_AIR)));
    let measured = sensor("ahu-1/air-flow");
    assert!((litres - measured).abs() < 1e-6, "{litres} l/s");
    let [_, _, end] = flow(&first, "ahu-1/wheel/supply");
    assert_eq!(end, sensor("ahu-1/after-wheel"));
    // The coil takes heat from the water, and what leaves it goes back.
    let [through_coil, start, end] = flow(&first, "ahu-1/coil/water");
    assert!(through_coil > 0.0 && start > end + 5.0, "{start} to {end}");
    assert_eq!(end, sensor("ahu-1/coil-return-water"));
    let [back, ..] = flow(&first, "heating-return-pipe");
    assert!((back - through_coil).abs() < 1e-6, "{back} l/s");

    // They are sent again only when something in them has changed.
    assert!(client.state().get("flows").is_none());
    let step = json!({ "type": "set-mode", "mode": { "type": "step" } });
    assert_eq!(client.command(step), Ok(()));
    client.state_where(|it| it.get("flows").is_some());
}

#[test]
fn a_client_gets_the_true_temperature_of_a_room_that_nothing_measures() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    let office = file::load(&folder, &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let core = Core::serve(Simulation::start(office), Mode::Paused);
    let mut client = core.client();
    let model = client.next_of(&["model"]);
    assert_eq!(model["stairs"].as_array().map(Vec::len), Some(1));
    assert_eq!(model["shell"]["wall"], "brick");
    assert_eq!(model["surroundings"]["backdrop"], "city");
    let first = client.state();
    for room in model["rooms"].as_array().expect("a list") {
        let id = room["id"].as_str().expect("an id");
        let celsius = first["room_temperatures"][id].as_f64();
        let celsius = celsius.unwrap_or_else(|| panic!("{id} has no temperature"));
        assert!((-25.0..40.0).contains(&celsius), "{id}: {celsius} °C");
    }

    // They are sent again only when one of them has changed.
    assert!(client.state().get("room_temperatures").is_none());
}

#[test]
fn a_client_hears_how_many_people_are_in_each_room() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    let office = file::load(&folder, &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let core = Core::serve(Simulation::start(office), Mode::Paused);
    let mut client = core.client();
    client.next_of(&["model"]);
    // It is Monday at midnight.
    let first = client.state();
    let people = first["people_in_rooms"].as_object().expect("every room");
    assert_eq!(people.len(), 17);
    assert!(people.values().all(|it| it.as_f64() == Some(0.0)));
    // They are sent again only when one of them has changed.
    assert!(client.state().get("people_in_rooms").is_none());

    // Nobody plans to be in the fan room, so whoever is sent there is there at any hour.
    let change = json!({ "type": "change-physically", "point": "fan-room/people", "value": 2 });
    assert_eq!(client.command(change), Ok(()));
    let state = client.state_where(|it| it.get("people_in_rooms").is_some());
    assert_eq!(state["people_in_rooms"], json!({ "fan-room": 2.0 }));
    // In a room with hours, they are there only in those.
    let change = json!({ "type": "change-physically", "point": "restaurant/people", "value": 20 });
    assert_eq!(client.command(change), Ok(()));
    assert!(client.state().get("people_in_rooms").is_none());
}

fn office() -> Building {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    file::load(&folder, &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

#[test]
fn a_client_gets_the_electricity_in_every_cable_breaker_and_meter() {
    const FLOOR: &str = "main-board-1/breaker-6";
    let mut clock = Simulation::start(office());
    run(&mut clock, Duration::from_secs(60));
    let core = Core::serve(clock, Mode::Paused);
    let mut client = core.client();
    let model = client.next_of(&["model"]);
    let first = client.state();
    let numbers = |state: &Value, id: &str, field: &str| -> Vec<f64> {
        let all = state["electricity"][id][field].as_array();
        let all = all.unwrap_or_else(|| panic!("{id} has no {field}"));
        all.iter()
            .map(|it| it.as_f64().expect("a number"))
            .collect()
    };
    let power = |state: &Value, id: &str| {
        let power = state["electricity"][id]["power"].as_f64();
        power.unwrap_or_else(|| panic!("nobody tells about {id}"))
    };
    let connections = model["connections"].as_array().expect("a list").iter();
    for cable in connections.filter(|it| it["medium"] == "electricity") {
        let id = cable["id"].as_str().expect("an id");
        assert!(power(&first, id) > 0.0, "{id}");
        assert_eq!(numbers(&first, id, "voltages").len(), 3);
    }
    // What the breakers share out is what comes in. The meter uses a little itself.
    let groups: f64 = (1..=10)
        .map(|it| power(&first, &format!("main-board-1/breaker-{it}")))
        .sum();
    let all = power(&first, "main-board-1/main-breaker");
    assert!((all - groups).abs() < 0.03, "{all} kW, not {groups}");
    let current = first["points"]["main-board-1/current-l1"]["true_value"].as_f64();
    let told = numbers(&first, "main-board-1/main-breaker", "currents")[0];
    assert!((told - current.expect("a number")).abs() < 0.01, "{told} A");
    for field in ["tripped", "without_power"] {
        assert!(first.get(field).is_none(), "{first}");
    }
    assert!(client.state().get("electricity").is_none());

    // It passes until time goes on, also when the building has changed.
    let open = json!({ "type": "change-physically", "point": FLOOR, "value": false });
    assert_eq!(client.command(open), Ok(()));
    let next = client.state_where(|it| it.get("electricity").is_some());
    assert_eq!(next["electricity"], first["electricity"]);
    let step = json!({ "type": "set-mode", "mode": { "type": "step" } });
    assert_eq!(client.command(step), Ok(()));
    let next = client.state_where(|it| it.get("electricity").is_some());
    for id in [FLOOR, "floor-board-2-cable", "lighting-1-cable"] {
        assert_eq!(power(&next, id), 0.0, "{id}");
    }
    assert!(numbers(&next, FLOOR, "voltages")[0] > 200.0);
    assert_eq!(numbers(&next, "lighting-1-cable", "voltages"), [0.0; 3]);
    let dead = next["without_power"].as_array().expect("a list");
    for (id, is_dead) in [
        ("lighting-1", true),
        ("room-unit-1", true),
        ("floor-board-2", true),
        ("lighting-4", false),
        ("main-board-1", false),
        ("radiator-1", false),
    ] {
        assert_eq!(dead.contains(&json!(id)), is_dead, "{id}");
    }
    assert!(next.get("tripped").is_none());
}

#[test]
fn a_change_of_the_building_does_not_change_what_has_passed() {
    let mut clock = Simulation::start(building());
    run(&mut clock, Duration::from_secs(3600));
    let core = Core::serve(clock, Mode::Paused);
    let mut client = core.client();
    let before = client.state()["flows"].clone();
    let through = |id: &str| before[id]["flow"].as_f64().expect("a number");
    assert!(through("supply-air-duct") > 100.0);
    assert!(through("heating-return-pipe") > 0.01);

    let connection = |id: &str, medium: &str, diameter: f64, from: Value, to: Value| {
        let sizes = json!({
            "length": { "value": 3, "unit": "m", "source": "A test" },
            "diameter": { "value": diameter, "unit": "mm", "source": "A test" },
        });
        let connection =
            json!({ "id": id, "medium": medium, "from": from, "to": to, "sizes": sizes });
        json!({ "type": "connect", "connection": connection })
    };
    // Time stands still, so nothing can flow in another way yet. The last two also
    // change the shape of the networks.
    for command in [
        json!({ "type": "resize", "equipment": "ahu-1", "sizes": { "air-flow": 180 } }),
        json!({ "type": "resize", "equipment": "ahu-1", "sizes": { "coil-power": 6 } }),
        json!({ "type": "change-physically", "point": "shut-off-valve-1/open", "value": false }),
        json!({ "type": "undo" }),
        connection(
            "second-duct",
            "air",
            250.0,
            json!({ "id": "ahu-1", "port": "supply-air" }),
            json!({ "id": "room-1", "port": "air" }),
        ),
        connection(
            "second-pipe",
            "water",
            16.0,
            json!({ "id": "heat-source-1", "port": "supply" }),
            json!({ "id": "shut-off-valve-1", "port": "inlet" }),
        ),
    ] {
        assert_eq!(client.command(command.clone()), Ok(()));
        let state = client.state_where(|it| it.get("model").is_some());
        for (id, flow) in before.as_object().expect("the flows") {
            assert_eq!(
                state["flows"][id]["flow"], flow["flow"],
                "{id} after {command}"
            );
        }
    }
}

#[test]
fn water_behind_a_shut_valve_stands_still_and_is_as_warm_as_the_coil() {
    let mut clock = Simulation::start(building());
    run(&mut clock, Duration::from_secs(1800));
    let valve = PointId::new(
        Id::try_from("ahu-1".to_owned()).expect("an id"),
        Id::try_from("heating-valve".to_owned()).expect("an id"),
    );
    let hand = simulation::Command::SetHand {
        point: valve,
        value: PointValue::Number(0.0),
    };
    clock.control().send(Request::Change(
        hand,
        Box::new(|it| it.expect("it is accepted")),
    ));
    run(&mut clock, Duration::from_secs(1800));
    let core = Core::serve(clock, Mode::Paused);
    let state = core.client().state();
    let water = &state["flows"]["ahu-1/coil/water"];
    assert_eq!(water["flow"], 0.0);
    let coil = &state["points"]["ahu-1/coil-return-water"]["true_value"];
    assert_eq!((&water["start"], &water["end"]), (coil, coil));
}

#[test]
fn the_model_comes_before_the_answer_to_an_early_command() {
    let core = Core::start(unit(), Mode::Paused);
    // Several times, since the order could be right by chance.
    for id in 0..20 {
        let mut client = core.client();
        client.send(json!({ "id": id, "command": write(SETPOINT, 20) }).to_string());
        assert_eq!(client.next()["type"], "model");
        assert_eq!(client.next_of(&["accepted"])["id"], id);
    }
}

#[test]
fn a_client_gets_18_to_22_states_a_second_at_1x() {
    let core = Core::start(unit(), Mode::Live);
    let mut client = core.client();
    client.state();

    #[expect(clippy::disallowed_methods, reason = "it measures real time")]
    let now = std::time::Instant::now;
    let (seconds, begun) = (5, now());
    let mut states = Vec::new();
    while begun.elapsed() < Duration::from_secs(seconds) {
        states.push(client.state());
    }
    let rate = states.len() as f64 / begun.elapsed().as_secs_f64();
    assert!((18.0..=22.0).contains(&rate), "{rate} states a second");

    let last = &states[states.len() - 1];
    let speed = last["true_speed"].as_f64().expect("a speed");
    assert!((speed - 1.0).abs() < 0.1, "{speed}");
    let time = |state: &Value| state["seconds"].as_f64().expect("a time");
    let simulated = time(last) - time(&states[0]);
    assert!((simulated - seconds as f64).abs() <= 1.0, "{simulated} s");
}

// What a client can do.

#[test]
fn a_client_steers_the_clock() {
    let core = Core::start(unit(), Mode::Paused);
    let mut client = core.client();
    let start = client.state();
    assert_eq!(start["seconds"], 0.0);
    let set_mode = |mode: Value| json!({ "type": "set-mode", "mode": mode });

    assert_eq!(client.command(set_mode(json!({ "type": "step" }))), Ok(()));
    let after = client.state_where(|state| state["mode"]["type"] == "paused");
    assert_eq!(after["seconds"], 0.5);

    let fast = json!({ "type": "fast", "speed": 60.0 });
    assert_eq!(client.command(set_mode(fast.clone())), Ok(()));
    client.state_where(|state| state["mode"] == fast && state["seconds"].as_f64() > Some(30.0));

    let too_fast = json!({ "type": "fast", "speed": 601 });
    client.assert_refused(set_mode(too_fast), "from 1 to 600");
    assert_eq!(client.state()["mode"], fast);
}

#[test]
fn hand_and_auto_and_the_activity_list() {
    let core = Core::start(unit(), Mode::Paused);
    let mut client = core.client();
    let hand = json!({ "type": "set-hand", "point": VALVE, "value": 30 });
    let auto = json!({ "type": "set-auto", "point": VALVE });
    let valve = |state: &Value| state["points"][VALVE].clone();
    let is_told = |state: &Value| !valve(state).is_null();
    client.state();

    assert_eq!(client.command(hand), Ok(()));
    let state = client.state_where(is_told);
    let expected = json!({ "commanded": 30.0, "true_value": 0.0, "decider": "hand" });
    assert_eq!(valve(&state), expected);
    assert_eq!(state["activity"][0]["change"], "hand");

    // The valve remembers this for later, so nothing changes now.
    assert_eq!(client.command(write(VALVE, 80)), Ok(()));
    let state = client.state_where(|state| state["activity"] != json!([]));
    assert_eq!(state["points"], json!({}));
    let entry = json!({
        "time": "2026-01-12T00:00:00",
        "who": "You",
        "point": VALVE,
        "change": "write",
        "old": 0.0,
        "new": 80.0,
    });
    assert_eq!(state["activity"], json!([entry]));

    assert_eq!(client.command(auto), Ok(()));
    let state = client.state_where(is_told);
    let expected = json!({ "commanded": 80.0, "true_value": 0.0, "decider": "auto" });
    assert_eq!(valve(&state), expected);

    // Who connects later gets the whole list.
    let activity = core.client().state()["activity"].clone();
    let changes = activity.as_array().expect("a list").iter();
    let changes: Vec<_> = changes.map(|it| it["change"].clone()).collect();
    assert_eq!(changes, ["hand", "write", "auto"]);
}

#[test]
fn a_change_of_the_building_reaches_the_client() {
    let core = Core::start(unit(), Mode::Paused);
    let mut client = core.client();
    client.state();
    let send = |command| {
        let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
        core.control.send(Request::Change(command, answer));
    };
    let id = |text: &str| Id::try_from(text.to_owned()).expect("a valid id");
    let fan = "supply-fan-pressure";
    send(simulation::Command::Edit(Edit::Resize {
        equipment: id("ahu-1"),
        sizes: [(id(fan), PointValue::Number(400.0))].into(),
    }));
    let is_changed = |state: &Value| state["activity"] != json!([]);
    let state = client.state_where(is_changed);
    let changes = state["model"].as_object().expect("changes of the model");
    assert_eq!(changes.keys().collect::<Vec<_>>(), ["equipment"]);
    assert_eq!(changes["equipment"][0]["sizes"][fan]["value"], 400.0);
    let entry = |old: f64, new: f64| {
        json!({
            "time": "2026-01-12T00:00:00",
            "who": "You",
            "change": "size",
            "equipment": "ahu-1",
            "size": fan,
            "old": old,
            "new": new,
        })
    };
    assert_eq!(state["activity"], json!([entry(286.0, 400.0)]));

    send(simulation::Command::Undo);
    let state = client.state_where(is_changed);
    let mut undone = entry(400.0, 286.0);
    undone["undo"] = true.into();
    assert_eq!(state["activity"], json!([undone]));
    let equipment = &state["model"]["equipment"];
    assert_eq!(equipment[0]["sizes"][fan]["value"], 286.0);
}

/// The real building, so that the commands reach its equipment.
#[test]
fn a_client_changes_the_building_and_undoes_it() {
    let core = Core::serve(Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    let first = client.state();
    assert_eq!(first["can_undo"], false);
    let undo = || json!({ "type": "undo" });
    client.assert_refused(undo(), "there is nothing to undo");

    let quantity = |value: f64, unit: &str| json!({ "value": value, "unit": unit });
    let heater = json!({
        "id": "heater-1",
        "name": "Heater",
        "type": "electric-heater",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 1, "z_m": 0 },
        "settings": { "setpoint": quantity(25.0, "°C") },
    });
    let duct = json!({
        "id": "second-duct",
        "medium": "air",
        "from": { "id": "ahu-1", "port": "supply-air" },
        "to": { "id": "room-1", "port": "air" },
        "sizes": { "length": quantity(6.0, "m"), "diameter": quantity(250.0, "mm") },
    });
    let fans = ["ahu-1/supply-fan", "ahu-1/extract-fan"];
    let sizes = json!({ "supply-fan-pressure": 400, "extract-fan-pressure": 344 });
    // Each with how many entries it makes in the activity list.
    let commands = [
        (
            json!({ "type": "set-hand-all", "points": fans, "value": 30 }),
            2,
        ),
        (json!({ "type": "set-auto-all", "points": fans }), 2),
        (
            json!({ "type": "change-physically", "point": "shut-off-valve-1/open", "value": false }),
            1,
        ),
        (
            json!({ "type": "change-physically", "point": "outdoor/temperature", "value": 5 }),
            1,
        ),
        (
            json!({ "type": "resize", "equipment": "ahu-1", "sizes": sizes }),
            2,
        ),
        (
            json!({ "type": "change-setting", "equipment": "room-unit-1", "setting": "setpoint", "value": 19 }),
            1,
        ),
        (
            json!({ "type": "add", "equipment": heater, "connections": [] }),
            1,
        ),
        (json!({ "type": "remove", "equipment": "heater-1" }), 1),
        (json!({ "type": "connect", "connection": duct }), 1),
        (
            json!({ "type": "disconnect", "connection": "second-duct" }),
            1,
        ),
    ];
    let count = commands.len();
    for (command, entries) in commands.clone() {
        assert_eq!(client.command(command.clone()), Ok(()), "{command}");
        let state = client.state_where(|state| state["activity"] != json!([]));
        let activity = state["activity"].as_array().expect("a list");
        assert_eq!(activity.len(), entries, "{command}");
        assert_eq!(state["can_undo"], true);
    }
    // One undo takes back all that one command did.
    for (nth, (command, entries)) in commands.into_iter().rev().enumerate() {
        assert_eq!(client.command(undo()), Ok(()));
        let state = client.state_where(|state| state["activity"] != json!([]));
        let activity = state["activity"].as_array().expect("a list");
        assert_eq!(activity.len(), entries, "{command}");
        assert!(activity.iter().all(|it| it["undo"] == true), "{command}");
        assert_eq!(state["can_undo"], nth + 1 < count);
    }
    let last = core.client().state();
    for point in [
        fans[0],
        fans[1],
        "shut-off-valve-1/open",
        "outdoor/temperature",
    ] {
        assert_eq!(last["points"][point], first["points"][point], "{point}");
    }
    client.assert_refused(undo(), "there is nothing to undo");
}

#[test]
fn a_client_connects_a_radiator_to_what_is_offered_and_replaces_it() {
    let core = Core::serve(Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    let radiator = json!({
        "id": "radiator-1",
        "name": "Radiator",
        "type": "radiator",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 0.1, "z_m": 0.15 },
    });
    let add = json!({ "type": "add", "equipment": radiator, "connections": [] });
    assert_eq!(client.command(add), Ok(()));

    let find = json!({ "type": "find-connection-points", "equipment": "radiator-1" });
    let answer = client.ask(find);
    assert_eq!(answer["type"], "connection-points");
    let ports = answer["ports"].as_array().expect("the ports");
    assert_eq!(ports.len(), 2, "{answer}");
    assert_eq!(ports[0]["port"], "heating-supply");
    assert_eq!(ports[0]["medium"], "water");
    assert_eq!(ports[0]["connected_to"], json!([]));
    let ends = ports.iter().map(|it| {
        assert!(it["points"][0]["length_m"].as_f64() > Some(1.0), "{it}");
        (it["port"].as_str().expect("an id"), &it["points"][0]["at"])
    });
    let ends: BTreeMap<_, _> = ends.collect();
    let connect = json!({ "type": "connect-to", "equipment": "radiator-1", "ends": ends });
    assert_eq!(client.command(connect), Ok(()));
    let find = json!({ "type": "find-connection-points", "equipment": "radiator-1" });
    let answer = client.ask(find);
    assert_eq!(
        answer["ports"][0]["connected_to"],
        json!([ends["heating-supply"]])
    );

    let replace = json!({
        "type": "replace",
        "equipment": "radiator-1",
        "with": "radiator",
        "sizes": { "power": 3 },
    });
    assert_eq!(client.command(replace), Ok(()));
    client.assert_refused(
        json!({ "type": "find-connection-points", "equipment": "radiator-9" }),
        "there is no equipment with the id",
    );
}

#[test]
fn several_actuators_go_in_hand_together_or_not_at_all() {
    let core = Core::serve(Simulation::start(building()), Mode::Paused);
    let mut client = core.client();
    client.state();
    let hand = |points: [&str; 2], value: f64| json!({ "type": "set-hand-all", "points": points, "value": value });
    let fan = "ahu-1/supply-fan";
    client.assert_refused(hand([fan, SETPOINT], 30.0), "is not an actuator");
    client.assert_refused(
        hand([fan, "ahu-1/extract-fan"], 130.0),
        "is outside the range",
    );
    let auto = json!({ "type": "set-auto-all", "points": [fan, "ahu-1/no-such"] });
    client.assert_refused(auto, "there is no such point");
    let state = client.state();
    assert_eq!(
        (&state["points"], &state["activity"], &state["can_undo"]),
        (&json!({}), &json!([]), &json!(false))
    );
}

#[test]
fn a_refused_command_says_why_and_changes_nothing() {
    let core = Core::start(unit(), Mode::Paused);
    let mut client = core.client();
    client.state();

    client.assert_refused(write("ahu-1/no-such", 1), "there is no such point");
    client.assert_refused(write("no-slash", 1), "write the device and the point");
    client.assert_refused(
        write(SETPOINT, 99),
        "99 °C is outside the range 10 to 40 °C",
    );
    client.assert_refused(write(SETPOINT, true), "must be a number");
    client.assert_refused(write(SETPOINT, "warm"), "expected a number, true or false");
    client.assert_refused(write(SUPPLY_AIR, 20), "can only be read");
    let hand = json!({ "type": "set-hand", "point": SETPOINT, "value": 20 });
    client.assert_refused(hand, "is not an actuator");
    client.assert_refused(json!({ "type": "explode" }), "unknown variant `explode`");
    client.assert_refused(
        json!({ "type": "write", "point": SETPOINT }),
        "missing field",
    );
    let mut extra = write(SETPOINT, 20);
    extra["priority"] = 1.into();
    client.assert_refused(extra, "unknown field `priority`");

    let state = client.state();
    assert_eq!(
        (&state["points"], &state["activity"]),
        (&json!({}), &json!([]))
    );
}

#[test]
fn a_message_that_cannot_be_answered_ends_the_connection() {
    let core = Core::start(unit(), Mode::Paused);
    for text in ["hello", "{}", r#"{ "id": -1, "command": {} }"#] {
        let mut client = core.client();
        client.send(text.to_owned());
        let reason = loop {
            match client.socket.read().expect("a message") {
                Message::Close(frame) => break frame.expect("a reason").reason,
                _ => continue,
            }
        };
        assert!(reason.contains("an id and a command"), "{reason}");
    }
}

// Slow clients.

/// The unit with so many noisy sensors that states soon fill every buffer on the way.
fn many_points() -> Points {
    let mut points = unit();
    let device = Id::try_from("sensors".to_owned()).expect("a valid id");
    for number in 0..2_000 {
        let value = ValueSpec::number(&format!("sensor-{number}"), "°C", -40.0, 100.0);
        let noisy = Sensor {
            noise: 1.0,
            ..Sensor::default()
        };
        let spec = PointSpec::new(value, Kind::Sensor(noisy));
        points.add(device.clone(), spec, PointValue::Number(20.0));
    }
    points
}

#[test]
fn a_slow_client_misses_pictures_but_no_events_and_slows_nothing() {
    const SPEED: f64 = 20.0;
    let core = Core::start(
        many_points(),
        Mode::Fast(Speed::new(SPEED).expect("a speed")),
    );
    let mut slow = core.client();
    slow.state();
    let mut quick = core.client();

    // The slow client reads nothing while the quick one works for six seconds.
    let mut pictures = 0;
    let mut writes = Vec::new();
    let mut speeds = Vec::new();
    while pictures < 120 {
        let state = quick.state();
        pictures += 1;
        if pictures > 60 {
            speeds.push(state["true_speed"].as_f64().expect("a speed"));
        }
        if pictures % 4 == 0 {
            let value = 10.0 + f64::from(pictures) / 8.0;
            assert_eq!(quick.command(write(SETPOINT, value)), Ok(()));
            writes.push(value);
        }
    }
    let average = speeds.iter().sum::<f64>() / speeds.len() as f64;
    assert!((average / SPEED - 1.0).abs() < 0.1, "{average}x");

    // Now it reads everything, up to the last write.
    let mut read = 0;
    let mut told = Vec::new();
    let mut values = BTreeMap::new();
    while told.len() < writes.len() {
        let state = slow.state();
        read += 1;
        let activity = state["activity"].as_array().expect("a list").iter();
        told.extend(activity.map(|it| it["new"].as_f64().expect("a number")));
        values.extend(state["points"].as_object().expect("points").clone());
    }
    assert_eq!(told, writes, "every event, once and in order");
    assert!(
        read < pictures / 2,
        "{read} of {pictures} pictures were kept"
    );
    let last = writes.last().expect("a write");
    assert_eq!(values[SETPOINT]["commanded"], *last);
}

// The program.

struct Serve(Child);

impl Serve {
    fn start(key: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
            .arg("serve")
            .arg(one_room())
            // Another building may run on this computer.
            .args([
                "--modbus-port",
                "0",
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
        writeln!(stdin, "{key}").expect("the key should be taken");
        Self(child)
    }

    fn port(&mut self) -> u16 {
        let mut line = String::new();
        let stdout = self.0.stdout.as_mut().expect("standard output");
        let read = BufReader::new(stdout).read_line(&mut line);
        read.expect("a line");
        line.trim_end().parse().expect("a port")
    }

    /// Whether it ends well. It must do so soon.
    fn ends_well(&mut self) -> bool {
        for _ in 0..PATIENCE.as_millis() / 20 {
            if let Some(status) = self.0.try_wait().expect("a status") {
                return status.success();
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("bsim-core did not end");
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
fn serve_runs_the_building_until_the_app_is_gone() {
    let mut serve = Serve::start(KEY);
    let mut client = Client::connect(serve.port());
    assert_eq!(client.next()["name"], building().name());
    let state = client.state_where(|state| state["seconds"].as_f64() >= Some(1.0));
    assert_eq!(state["mode"], json!({ "type": "live" }));

    // The computer closes this when the app is gone, however it ended.
    drop(serve.0.stdin.take());
    assert!(serve.ends_well());
}

#[test]
fn serve_refuses_a_bad_key() {
    let mut serve = Serve::start("too-short");
    assert!(!serve.ends_well());
    let mut message = String::new();
    let stderr = serve.0.stderr.as_mut().expect("standard error");
    BufReader::new(stderr)
        .read_line(&mut message)
        .expect("text");
    assert!(message.contains("at least 32 characters"), "{message}");
}

// The types of the app.

// Recordings.

impl Client {
    /// Sends a command that asks for something, and returns the answer to it.
    fn ask(&mut self, command: Value) -> Value {
        self.requests += 1;
        let id = self.requests;
        self.send(json!({ "id": id, "command": command }).to_string());
        let recorded = ["recordings", "recording", "recording-part"];
        let others = [
            "connection-points",
            "templates",
            "template-copied",
            "refused",
        ];
        let answer = self.next_of(&[&recorded[..], &others].concat());
        assert_eq!(answer["id"], id, "{answer}");
        answer
    }
}

fn recordings_in(folder: &Path) -> Folders {
    Folders {
        recordings: Some(folder.to_path_buf()),
        ..Folders::default()
    }
}

#[test]
fn a_client_records_the_run_and_reads_the_recording() {
    let folder = TempDir::new().expect("a temporary folder");
    let recordings = folder.path().join("recordings");
    let clock = Simulation::start(building());
    let core = Core::serve_in(recordings_in(&recordings), clock, Mode::Paused);
    let mut client = core.client();
    let list = client.ask(json!({ "type": "list-recordings" }));
    assert_eq!(list["recordings"], json!([]));
    assert_eq!(list["folder"], recordings.display().to_string());
    client.assert_refused(
        json!({ "type": "stop-recording" }),
        "nothing is being recorded",
    );
    let start = |interval: f64| json!({ "type": "start-recording", "interval": interval });
    client.assert_refused(start(0.7), "multiple of 0.5");

    let bms = json!(["127.0.0.1:50000"]);
    let name_bms = json!({ "type": "name-bms", "addresses": bms });
    assert_eq!(client.command(name_bms), Ok(()));
    assert_eq!(client.command(start(2.0)), Ok(()));
    // Everyone sees that it is recorded, and only one can do so.
    let mut other = core.client();
    other.assert_refused(start(2.0), "already");
    core.control.set_mode(Mode::Batch);
    let state = other.state_where(|it| it["recording"]["seconds"].as_f64() > Some(300.0));
    assert!(state["recording"]["bytes"].as_u64() > Some(1000), "{state}");
    core.control.set_mode(Mode::Paused);
    let file = state["recording"]["file"].clone();
    assert_eq!(client.command(json!({ "type": "stop-recording" })), Ok(()));
    let state = client.state_where(|it| it.get("recording").is_none());

    let list = client.ask(json!({ "type": "list-recordings" }));
    let info = &list["recordings"][0];
    assert_eq!((&info["file"], &info["length"]), (&file, &state["seconds"]));
    assert_eq!(info["building"], building().name());

    let recording = client.ask(json!({ "type": "open-recording", "file": file }));
    let recording = &recording["recording"];
    assert_eq!(recording["last"], state["seconds"]);
    assert_eq!(recording["model"]["equipment"][0]["id"], "ahu-1");
    assert_eq!(recording["bms"], bms);
    let read = |part: usize| json!({ "type": "read-recording", "file": file, "part": part });
    let second = client.ask(read(1));
    assert_eq!(second["samples"][0]["seconds"], recording["parts"][1]);
    assert_eq!(client.ask(read(9999))["type"], "refused");
}

#[test]
fn a_client_reads_only_the_recordings_in_their_folder() {
    let folder = TempDir::new().expect("a temporary folder");
    let recordings = folder.path().join("recordings");
    fs::create_dir(&recordings).expect("a folder");
    fs::write(folder.path().join("secret.bsimrun"), "secret").expect("a file");
    fs::write(recordings.join("other.txt"), "other").expect("a file");
    let clock = Simulation::start(building());
    let core = Core::serve_in(recordings_in(&recordings), clock, Mode::Paused);
    let mut client = core.client();
    let secret = folder.path().join("secret.bsimrun");
    for file in [
        "../secret.bsimrun",
        "..\\secret.bsimrun",
        &secret.to_string_lossy(),
        "other.txt",
    ] {
        for command in [
            json!({ "type": "open-recording", "file": file }),
            json!({ "type": "read-recording", "file": file, "part": 0 }),
        ] {
            let reason = client.ask(command)["reason"].to_string();
            assert!(reason.contains("there is no recording"), "{file}: {reason}");
        }
    }
}

#[test]
fn the_types_of_the_app_are_up_to_date() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/shared/api.ts");
    let text = fs::read_to_string(path).unwrap_or_default();
    assert!(
        text == typescript(),
        "app/src/shared/api.ts is out of date. Write it again with \
         `cargo run -p bsim-core --example write_api_types`"
    );
}
