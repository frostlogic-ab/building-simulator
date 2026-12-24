//! Your own types of equipment: the folder that `new-equipment` makes, all parts that a
//! body can have, parts whose physics a program calculates, and mistakes that are corrected
//! while the building runs.

mod common;
mod own_heater;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command as Program, Output};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Control, Mode, steps_in};
use bsim_core::equipment::{Library, OwnEquipment, create, library, load};
use bsim_core::link::{FOLDER_VARIABLE, Links, VERSION};
use bsim_core::model::commands::Edit;
use bsim_core::model::connection::Connection;
use bsim_core::model::equipment::Equipment;
use bsim_core::model::values::Value as Number;
use bsim_core::model::{Building, Problem, file};
use bsim_core::physics::balance::{Balance, Balanced, HeatReport, TOLERANCE};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value, json};
use tempfile::TempDir;

use common::assert_balance;
use own_heater::{App, Core, Folders, MINUTE, PATIENCE, Played, id, point, read_json, wait_for};

const HOUR: Duration = Duration::from_secs(3600);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn one_room(types: &Library) -> Building {
    let building = file::load(&repository().join("buildings/one-room"), types);
    building.unwrap_or_else(|problems| panic!("{problems:#?}"))
}

/// One that stands in the room, with the defaults of its type.
fn one_of(type_id: &str) -> Equipment {
    let equipment = json!({
        "id": format!("{type_id}-1"),
        "name": "Mine",
        "type": type_id,
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 2, "z_m": 0 },
    });
    serde_json::from_value(equipment).expect("equipment")
}

fn add(type_id: &str, connections: Vec<Connection>) -> Command {
    Command::Edit(Edit::Add {
        equipment: one_of(type_id),
        connections,
    })
}

/// Makes a change between two steps of a clock that stands still. Gives what came of it.
fn change(clock: &mut Clock<Simulation>, command: Command) -> Result<(), String> {
    let (answer, answered) = channel();
    let answer = Box::new(move |outcome| drop(answer.send(outcome)));
    let control = clock.control();
    control.send(Request::Change(command, answer));
    control.set_mode(Mode::Batch);
    clock.run_until(control.status().now.step() + 1);
    let outcome = answered.recv().expect("an answer");
    outcome.map_err(|refused| refused.to_string())
}

fn true_number(simulation: &Simulation, id: &str) -> f64 {
    let values = simulation.points().values(&point(id)).expect("a point");
    match values.true_value.or(values.measured) {
        Some(Number::Number(number)) => number,
        other => panic!("{id} is {other:?}"),
    }
}

// The folder.

#[test]
fn a_new_folder_works_without_a_change() {
    let own = TempDir::new().expect("a folder");
    let folder = create(own.path(), "Smart heater").expect("a new folder");
    assert_eq!(folder, own.path().join("smart-heater"));
    let own = OwnEquipment {
        types: vec![],
        all: Some(own.path().to_owned()),
    };
    let found = own.read();
    assert_eq!(found.problems, []);
    let new = &found.types["smart-heater"];
    assert_eq!(new.name, "Smart heater");
    assert!(new.placeable);

    let mut clock = Simulation::start(one_room(&found.with_built_in()));
    change(&mut clock, add("smart-heater", vec![])).expect("it can be placed");
    let setpoint = Command::Edit(Edit::ChangeSetting {
        equipment: id("smart-heater-1"),
        setting: id("setpoint"),
        value: Number::Number(24.0),
    });
    change(&mut clock, setpoint).expect("it has a setpoint");
    assert_balance(&mut clock, 6 * HOUR);
    let room = true_number(clock.simulated(), "smart-heater-1/room-temperature");
    assert!((room - 24.0).abs() < 0.7, "the room has {room} °C");
}

#[test]
fn a_new_folder_never_takes_the_place_of_another() {
    let own = TempDir::new().expect("a folder");
    let make = |name: &str| create(own.path(), name);
    let folder = make("Värmare 2").expect("a new folder");
    assert_eq!(folder, own.path().join("varmare-2"));
    let before = fs::read(folder.join("equipment.json")).expect("a file");
    let refused = |name: &str, why: &str| {
        let error = make(name).expect_err("it must be refused");
        assert!(error.contains(why), "{error}");
    };
    refused("varmare 2", "is there already");
    refused("Radiator", "built-in equipment with the id \"radiator\"");
    refused("???", "no letter");
    let after = fs::read(folder.join("equipment.json")).expect("a file");
    assert_eq!(before, after);
    assert_eq!(fs::read_dir(own.path()).expect("a folder").count(), 1);
}

fn bsim_core(user: &Path, arguments: &[&str]) -> Output {
    Program::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(arguments)
        .env(FOLDER_VARIABLE, user)
        .output()
        .expect("bsim-core should start")
}

#[test]
fn the_command_makes_a_folder_that_every_building_finds() {
    let user = TempDir::new().expect("a folder");
    let made = bsim_core(user.path(), &["new-equipment", "smart-heater"]);
    assert!(made.status.success(), "{made:?}");
    let folder = user.path().join("equipment").join("smart-heater");
    let said = String::from_utf8(made.stdout).expect("text");
    assert_eq!(said.lines().next(), Some(&*folder.display().to_string()));

    // A building with one in it.
    let building = TempDir::new().expect("a folder");
    let one_room = repository().join("buildings/one-room");
    for name in ["building", "constructions", "rooms", "connections"] {
        let name = format!("{name}.json");
        fs::copy(one_room.join(&name), building.path().join(&name)).expect("a copy");
    }
    let mut list = read_json(&one_room.join("equipment.json"));
    let mut heater = serde_json::to_value(one_of("smart-heater")).expect("JSON");
    let defaults = read_json(&folder.join("equipment.json"))["defaults"].take();
    heater["sizes"] = defaults["sizes"].clone();
    heater["settings"] = defaults["settings"].clone();
    list["equipment"]
        .as_array_mut()
        .expect("a list")
        .push(heater);
    fs::write(building.path().join("equipment.json"), list.to_string()).expect("a file");
    let check = || {
        bsim_core(
            user.path(),
            &["check", building.path().to_str().expect("text")],
        )
    };
    let checked = check();
    assert_eq!(checked.stdout, b"ok\n", "{checked:?}");

    // With a mistake, the building has to do without the type. Both are told.
    fs::write(folder.join("equipment.json"), "{").expect("a file");
    let checked = check();
    assert!(!checked.status.success());
    let told = String::from_utf8(checked.stderr).expect("text");
    assert!(told.contains("smart-heater/equipment.json: "), "{told}");
    let again = bsim_core(user.path(), &["new-equipment", "Smart heater"]);
    assert!(!again.status.success());
}

#[test]
fn an_example_can_be_copied_to_where_it_can_be_changed() {
    let user = TempDir::new().expect("a folder");
    let example = repository().join("examples/python/smart_heater/smart-heater-python");
    let copy = || {
        bsim_core(
            user.path(),
            &["copy-equipment", example.to_str().expect("text")],
        )
    };
    let made = copy();
    assert!(made.status.success(), "{made:?}");
    let folder = user.path().join("equipment/smart-heater-python");
    let said = String::from_utf8(made.stdout).expect("text");
    assert_eq!(Path::new(said.lines().next().expect("a line")), folder);
    for name in ["smart_heater.py", "equipment_link.py"] {
        let read = |folder: &Path| fs::read(folder.join(name)).expect("a file");
        assert_eq!(read(&folder), read(&example));
    }
    let command = &read_json(&folder.join("equipment.json"))["controller"]["program"]["command"];
    let python = if cfg!(windows) { "python" } else { "python3" };
    assert_eq!(command, &serde_json::json!([python, "smart_heater.py"]));

    // Whatever the user has changed there stays.
    fs::write(folder.join("smart_heater.py"), "mine").expect("a file");
    let again = copy();
    assert!(!again.status.success());
    let told = String::from_utf8(again.stderr).expect("text");
    assert!(told.contains("is there already"), "{told}");
    assert_eq!(
        fs::read(folder.join("smart_heater.py")).expect("a file"),
        b"mine"
    );
    let left = fs::read_dir(user.path().join("equipment")).expect("a folder");
    assert_eq!(left.count(), 1);
}

/// Only where a type comes from tells them apart.
#[test]
fn own_types_are_loaded_as_built_in_ones_are() {
    let own = TempDir::new().expect("a folder");
    let built_in = library();
    for type_id in built_in.keys() {
        let folder = own.path().join(format!("my-{type_id}"));
        fs::create_dir(&folder).expect("a folder");
        let from = repository().join("equipment").join(type_id.as_str());
        let name = "equipment.json";
        fs::copy(from.join(name), folder.join(name)).expect("a copy");
    }
    let own = OwnEquipment {
        types: vec![],
        all: Some(own.path().to_owned()),
    };
    let found = own.read();
    assert_eq!(found.problems, []);
    assert_eq!(found.types.len(), built_in.len());
    for (type_id, built_in) in built_in {
        let mut own = (*found.types[format!("my-{type_id}").as_str()]).clone();
        assert!(own.own_file.take().is_some());
        assert_eq!(own, *built_in);
    }
}

#[test]
fn an_id_can_be_used_once() {
    let own = TempDir::new().expect("a folder");
    fs::create_dir(own.path().join("ahu")).expect("a folder");
    let ahu = repository().join("equipment/ahu/equipment.json");
    fs::copy(ahu, own.path().join("ahu/equipment.json")).expect("a copy");
    fs::create_dir(own.path().join("My heater")).expect("a folder");
    let own = OwnEquipment {
        types: vec![],
        all: Some(own.path().to_owned()),
    };
    let Problems { files, messages } = Problems::of(&own.read().problems);
    assert_eq!(files, ["My heater/equipment.json", "ahu/equipment.json"]);
    assert!(messages[0].contains("cannot read"), "{messages:?}");
    assert!(messages[1].contains("another name"), "{messages:?}");
}

struct Problems {
    files: Vec<String>,
    messages: Vec<String>,
}

impl Problems {
    fn of(problems: &[Problem]) -> Self {
        let problems = problems.iter();
        let (files, messages) = problems
            .map(|it| (it.file.clone(), it.message.clone()))
            .unzip();
        Self { files, messages }
    }
}

/// What `docs/new-equipment.md` shows must work as it stands there.
#[test]
fn the_example_in_the_guide_works() {
    let guide = fs::read_to_string(repository().join("docs/new-equipment.md")).expect("a guide");
    let guide = guide.replace("\r\n", "\n");
    let whole = guide.split("```json\n").skip(1).find_map(|it| {
        let text = it.split("```").next()?;
        text.contains("format_version").then_some(text)
    });
    let own = TempDir::new().expect("a folder");
    let folder = own.path().join("heat-battery");
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), whole.expect("an example")).expect("a file");
    let (type_id, example) = load(&folder).unwrap_or_else(|problems| panic!("{problems:#?}"));
    assert!(example.placeable && example.program().is_some());
    let mut types = library();
    types.insert(type_id, example);
    let mut clock = Simulation::start(one_room(&types));
    change(&mut clock, add("heat-battery", vec![])).expect("it can be placed");
}

// All parts.

/// A unit with an electric boiler, a pump, a valve, a tank with two circuits, a coil, a fan
/// and an electric heater. It takes air from the room and gives it back.
#[test]
fn a_body_can_have_every_part() {
    let folder = repository().join("core/tests/fixtures/heat-bench");
    let (type_id, bench) = load(&folder).unwrap_or_else(|problems| panic!("{problems:#?}"));
    let mut types = library();
    types.insert(type_id, bench);
    let mut clock = Simulation::start(one_room(&types));
    let duct = |name: &str, from: (&str, &str), to: (&str, &str)| -> Connection {
        serde_json::from_value(json!({
            "id": name,
            "medium": "air",
            "from": { "id": from.0, "port": from.1 },
            "to": { "id": to.0, "port": to.1 },
            "sizes": {
                "length": { "value": 2, "unit": "m" },
                "diameter": { "value": 200, "unit": "mm" },
            },
        }))
        .expect("a duct")
    };
    let ducts = vec![
        duct("bench-in", ("room-1", "air"), ("heat-bench-1", "air-in")),
        duct("bench-out", ("heat-bench-1", "air-out"), ("room-1", "air")),
    ];
    change(&mut clock, add("heat-bench", ducts)).expect("it can be placed");
    let mut set = |name: &str, percent: f64| {
        let command = Command::SetHand {
            point: point(&format!("heat-bench-1/{name}")),
            value: Number::Number(percent),
        };
        change(&mut clock, command).expect("a motor");
    };
    for name in ["fan", "charge-pump", "load-pump", "valve"] {
        set(name, 100.0);
    }
    set("heater", 50.0);
    assert_balance(&mut clock, 6 * HOUR);

    let felt = |name: &str| true_number(clock.simulated(), &format!("heat-bench-1/{name}"));
    let (tank, source) = (felt("tank-temperature"), 60.0);
    let (air_in, air_out) = (felt("air-in-temperature"), felt("air-out-temperature"));
    assert!(tank > 40.0 && tank < source, "the tank has {tank} °C");
    assert!(air_out > air_in + 3.0, "from {air_in} to {air_out} °C");
    assert!(felt("load-flow") > 0.02);
    assert!((felt("heater-power") - 0.5).abs() < 1e-9);
}

// Parts whose physics a program calculates.

/// The own heater, with a part that its program calculates in place of the element.
fn calculated(change: impl FnOnce(&mut Value)) -> Folders {
    Folders::with(|equipment| {
        equipment["body"] = json!([{
            "id": "core",
            "type": "custom",
            "paths": {},
            "sizes": {
                "power": { "size": "power" },
                "heat": { "value": 5, "unit": "kW" },
                "coldest": { "value": 0, "unit": "°C" },
                "warmest": { "value": 60, "unit": "°C" },
                "storage": { "value": 0, "unit": "kWh" },
                "stored": { "value": 0, "unit": "kWh" },
            },
        }]);
        equipment["sensors"][0]["measures"]["power"]["part"] = json!("core");
        equipment["actuators"] = json!([]);
        equipment["points"] = json!([
            { "sensor": { "id": "power" } },
            { "sensor": { "id": "room-temperature" } },
        ]);
        change(equipment);
    })
}

/// Answers every message as the program of a part would, until the building is closed.
/// Returns the errors that it was told.
fn play(port: u16, answer: impl Fn(&Value) -> Value) -> Vec<Value> {
    let mut program = Played::connect(port);
    let mut errors = Vec::new();
    while let Some(message) = program.hear() {
        match message["type"].as_str() {
            Some("hello") => program.say(&json!({ "type": "ready", "version": VERSION })),
            Some("step") => {
                let parts = answer(&message);
                program.say(&json!({ "type": "commands", "parts": parts }));
            }
            Some("error") => errors.push(message),
            Some("stop") => {
                program.say(&json!({ "type": "done" }));
                break;
            }
            _ => program.say(&json!({ "type": "done" })),
        }
    }
    errors
}

/// Runs the building with a program that answers like this. Returns the energy balance, what
/// `core` reports in the last step, and the errors that the program was told.
fn run_calculated(
    folders: &Folders,
    time: Duration,
    answer: impl Fn(&Value) -> Value + Send,
) -> (Balance, Vec<HeatReport>, Vec<Value>) {
    let mut clock = folders.start();
    let control = clock.control();
    let permissions = folders.permissions();
    let links = Links::start(clock.simulated(), control.clone(), 0, &permissions);
    let links = links.unwrap_or_else(|error| panic!("{error}"));
    let port = links.awaited()[0].1;
    control.set_mode(Mode::Batch);
    thread::scope(|scope| {
        let program = scope.spawn(move || play(port, answer));
        let mut balance = Balance::default();
        balance.record(clock.simulated());
        for step in 1..=steps_in(time) {
            clock.run_until(step);
            balance.record(clock.simulated());
        }
        let reports = clock.simulated().heat_reports();
        drop(links);
        (balance, reports, program.join().expect("a program"))
    })
}

#[test]
fn a_program_can_calculate_heat_and_power() {
    let folders = calculated(|_| {});
    let answer = |step: &Value| {
        let reaching = &step["parts"]["core"];
        let room = reaching["room-temperature"].as_f64().expect("a number");
        assert_eq!(reaching.as_object().expect("an object").len(), 1);
        let heat = ((23.0 - room) * 2.0).clamp(0.0, 2.0);
        json!({ "core": { "power": heat, "room-heat": heat } })
    };
    let (balance, reports, errors) = run_calculated(&folders, HOUR, answer);
    balance.check(TOLERANCE).expect("it adds up");
    assert_eq!(errors, [] as [Value; 0]);
    let core = reports.iter().find(|it| it.part() == "heater-1/core");
    assert!(core.expect("a report").from_outside() > 100.0);
}

#[test]
fn heat_from_nothing_is_reported_by_the_energy_balance() {
    let folders = calculated(|_| {});
    // It gives twice as much as it uses.
    let answer = |_: &Value| json!({ "core": { "power": 1.0, "room-heat": 2.0 } });
    let (balance, _, errors) = run_calculated(&folders, HOUR, answer);
    let wrong = balance.check(TOLERANCE).expect_err("it does not add up");
    let part = wrong
        .iter()
        .find(|it| it.part.as_deref() == Some("heater-1/core"));
    let part = part.unwrap_or_else(|| panic!("{wrong:#?}"));
    // 1 kW for an hour, less the round before the first answer.
    assert!((part.missing() + 3.6e6).abs() < 2e4, "{part}");
    assert!(part.to_string().ends_with("came from nowhere"), "{part}");
    // And with it that of the whole building.
    assert_eq!(wrong.last().expect("a problem").part, None);

    // The program hears of it, once.
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["field"], "parts.core");
    let message = errors[0]["message"].as_str().expect("text");
    assert!(
        message.contains("gives heat that it never had"),
        "{message}"
    );
}

#[test]
fn stored_heat_can_be_given_until_the_store_is_empty() {
    let folders = calculated(|equipment| {
        let sizes = &mut equipment["body"][0]["sizes"];
        sizes["storage"]["value"] = json!(2);
        sizes["stored"]["value"] = json!(1.2);
    });
    let answer = |step: &Value| {
        let stored = step["parts"]["core"]["stored"].as_f64();
        assert!(
            stored.is_some_and(|it| (0.0..=1.2).contains(&it)),
            "{stored:?}"
        );
        json!({ "core": { "room-heat": 1.0 } })
    };
    let (balance, _, errors) = run_calculated(&folders, HOUR, answer);
    balance.check(TOLERANCE).expect("it had 1.2 kWh");
    assert_eq!(errors, [] as [Value; 0]);
    let (balance, _, errors) = run_calculated(&folders, 2 * HOUR, answer);
    balance
        .check(TOLERANCE)
        .expect_err("that is more than it had");
    assert_eq!(errors.len(), 1);
}

/// The people see the same as the program, and the building goes on.
#[test]
fn what_is_beyond_the_limits_of_a_part_is_refused() {
    let folders = calculated(|_| {});
    let core = Core::start_in(&folders, Mode::Batch);
    let mut app = App::connect(core.api);
    let mut program = Played::connect(core.port);
    let hello = program.hear().expect("a message");
    assert_eq!(
        hello["parts"],
        json!([{
            "id": "core",
            "inputs": [{ "id": "room-temperature", "unit": "°C" }],
            "outputs": [
                { "id": "power", "unit": "kW", "min": 0.0, "max": 2.0 },
                { "id": "room-heat", "unit": "kW", "min": -5.0, "max": 5.0 },
            ],
        }])
    );
    program.say(&json!({ "type": "ready", "version": 1 }));
    program.hear_step();
    let good = json!({ "power": 1.0, "room-heat": 1.0 });
    program.say(&json!({ "type": "commands", "parts": { "core": good } }));
    for (parts, field, message) in [
        (
            json!({ "core": { "power": 2.5 } }),
            "parts.core.power",
            "2.5 kW is outside the range 0 to 2 kW",
        ),
        (
            json!({ "core": { "water-heat": 1 } }),
            "parts.core.water-heat",
            "there is no such output. Known: power, room-heat",
        ),
        (
            json!({ "heart": {} }),
            "parts.heart",
            "there is no such part. Known: core",
        ),
        (
            json!({ "core": 1 }),
            "parts.core",
            "must be an object with a number for each output",
        ),
    ] {
        program.hear_step();
        program.say(&json!({ "type": "commands", "parts": parts }));
        let error = program.hear().expect("a message");
        assert_eq!(error["field"], field);
        assert_eq!(error["message"], message);
        app.program_where(|it| it["problem"]["field"] == field);
        // Nothing of the wrong answer counts.
        let power = core.values("heater-1/power").true_value;
        assert_eq!(power, Some(Number::Number(1.0)));
    }
}

/// A program moves the water and the air too, and heats both.
#[test]
fn a_program_can_calculate_flows() {
    let folder = TempDir::new().expect("a folder");
    let bench = repository().join("core/tests/fixtures/heat-bench/equipment.json");
    let mut bench = read_json(&bench);
    // It takes the place of the boiler with its pump, and of the fan.
    let fixed = |value: f64, unit: &str| json!({ "value": value, "unit": unit });
    let body = bench["body"].as_array_mut().expect("a list");
    body.retain(|it| !["boiler", "charge-pump", "fan"].contains(&it["id"].as_str().unwrap_or("")));
    body.push(json!({
        "id": "core",
        "type": "custom",
        "paths": {
            "water": { "from": "tank-return", "to": "tank-supply" },
            "air": { "from": "air-in", "to": "after-fan" },
        },
        "sizes": {
            "power": fixed(5.0, "kW"),
            "heat": fixed(5.0, "kW"),
            "coldest": fixed(0.0, "°C"),
            "warmest": fixed(70.0, "°C"),
            "storage": fixed(0.0, "kWh"),
            "stored": fixed(0.0, "kWh"),
            "air-flow": fixed(200.0, "l/s"),
            "air-pressure": fixed(500.0, "Pa"),
            "water-flow": fixed(0.3, "l/s"),
            "water-pressure": fixed(50.0, "kPa"),
        },
    }));
    let is_left = |it: &Value| {
        let gone = ["charge-pump", "fan"];
        !gone.contains(&it["id"].as_str().unwrap_or(""))
    };
    for list in ["actuators", "points"] {
        bench[list]
            .as_array_mut()
            .expect("a list")
            .retain(|it| is_left(it) && is_left(it.get("actuator").unwrap_or(&Value::Null)));
    }
    let sensors = bench["sensors"].as_array_mut().expect("a list");
    for (name, medium, most) in [
        ("core-air", "air-flow", 300),
        ("core-water", "water-flow", 1),
    ] {
        let path = medium.split('-').next();
        sensors.push(json!({
            "id": name,
            "measures": { medium: { "part": "core", "path": path } },
            "range": { "unit": "l/s", "min": 0, "max": most },
            "accuracy": { "delay_s": 0, "noise": 0, "offset": 0, "rounding": 0 },
        }));
    }
    bench["controller"] = json!({ "interval_s": 1, "program": {} });
    let own = folder.path().join("bench");
    fs::create_dir(&own).expect("a folder");
    fs::write(own.join("equipment.json"), bench.to_string()).expect("a file");
    let (type_id, bench) = load(&own).unwrap_or_else(|problems| panic!("{problems:#?}"));
    let mut types = library();
    types.insert(type_id, bench);

    let mut clock = Simulation::start(one_room(&types));
    let duct = |name: &str, from: Value, to: Value| -> Connection {
        serde_json::from_value(json!({
            "id": name, "medium": "air", "from": from, "to": to,
            "sizes": {
                "length": { "value": 2, "unit": "m" },
                "diameter": { "value": 200, "unit": "mm" },
            },
        }))
        .expect("a duct")
    };
    let room = json!({ "id": "room-1", "port": "air" });
    let ducts = vec![
        duct(
            "in",
            room.clone(),
            json!({ "id": "bench-1", "port": "air-in" }),
        ),
        duct("out", json!({ "id": "bench-1", "port": "air-out" }), room),
    ];
    change(&mut clock, add("bench", ducts)).expect("it can be placed");
    let control = clock.control();
    let folders = Folders::new();
    let links = Links::start(
        clock.simulated(),
        control.clone(),
        0,
        &folders.permissions(),
    );
    let links = links.unwrap_or_else(|error| panic!("{error}"));
    let port = links.awaited()[0].1;
    thread::scope(|scope| {
        let program = scope.spawn(move || {
            play(port, |step| {
                let water = step["parts"]["core"]["water-flow"].as_f64();
                // Water that stands still takes no heat.
                let heat = if water.expect("a flow") > 0.1 {
                    2.0
                } else {
                    0.0
                };
                json!({ "core": {
                    "power": heat, "water-heat": heat,
                    "water-flow": 0.2, "air-flow": 100.0,
                } })
            })
        });
        assert_balance(&mut clock, HOUR);
        let felt = |name: &str| true_number(clock.simulated(), &format!("bench-1/{name}"));
        let (air, water) = (felt("core-air"), felt("core-water"));
        assert!((air - 100.0).abs() < 0.3, "{air} l/s");
        assert!((water - 0.2).abs() < 0.0005, "{water} l/s");
        assert!(felt("tank-temperature") > 24.0);
        drop(links);
        assert_eq!(program.join().expect("a program"), [] as [Value; 0]);
    });
}

#[test]
fn a_calculated_part_needs_a_program() {
    let folders = calculated(|it| {
        it["controller"] = json!({ "interval_s": 1, "functions": [{
            "id": "alarm", "type": "limit-alarm",
            "reads": { "measured": "power" }, "writes": { "alarm": "alarm" },
            "values": { "above": { "value": 1, "unit": "kW" }, "delay": { "value": 1, "unit": "s" } },
        }] });
        let alarm = json!({ "status": { "id": "alarm", "kind": "switch" } });
        it["points"].as_array_mut().expect("a list").push(alarm);
    });
    let problems = folders.load().expect_err("nobody calculates it");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0].field, "body[0].type");
    assert!(problems[0].message.contains("\"program\""));
}

// While the building runs.

/// A building that follows a folder of own equipment.
struct Followed {
    own: TempDir,
    core: Core,
    _folders: Folders,
}

impl Followed {
    fn start(mode: Mode) -> Self {
        let own = TempDir::new().expect("a folder");
        create(own.path(), "smart-heater").expect("a new folder");
        let folders = Folders::new();
        let core = Core::start_in(&folders, mode);
        let equipment = OwnEquipment {
            types: vec![folders.equipment()],
            all: Some(own.path().to_owned()),
        };
        equipment.follow(core.control.clone()).expect("a thread");
        let followed = Self {
            own,
            core,
            _folders: folders,
        };
        wait_for("the type is there", || {
            followed.see(|it| it.building().types().contains_key("smart-heater"))
        });
        followed
    }

    fn see<T: Send + 'static>(&self, see: impl FnOnce(&Simulation) -> T + Send + 'static) -> T {
        see_in(&self.core.control, see)
    }

    fn file(&self) -> PathBuf {
        self.own.path().join("smart-heater/equipment.json")
    }

    fn write(&self, change: impl FnOnce(&mut Value)) {
        let mut json = read_json(&self.file());
        change(&mut json);
        fs::write(self.file(), json.to_string()).expect("a file");
    }

    fn problems(&self) -> Vec<Problem> {
        self.see(|it| it.equipment_problems().to_vec())
    }

    #[track_caller]
    fn wait_for_problem(&self) -> Problem {
        wait_for("a problem", || !self.problems().is_empty());
        self.problems().remove(0)
    }
}

fn see_in<T: Send + 'static>(
    control: &Control<Request>,
    see: impl FnOnce(&Simulation) -> T + Send + 'static,
) -> T {
    let (show, shown) = channel();
    let look = move |_, simulation: &Simulation| drop(show.send(see(simulation)));
    control.send(Request::Look(Box::new(look)));
    shown.recv_timeout(PATIENCE).expect("a look")
}

#[test]
fn a_mistake_is_told_and_gone_when_it_is_corrected() {
    let followed = Followed::start(Mode::Paused);
    let good = fs::read_to_string(followed.file()).expect("a file");
    followed.core.change(add("smart-heater", vec![]));
    let before = followed.see(|it| Arc::clone(it.building()));
    assert_eq!(followed.problems(), []);

    type Mistake = fn(&mut Value);
    let mistakes: [(Mistake, &str, &str); 4] = [
        (
            |it| it["body"][0]["type"] = json!("electric-heatr"),
            "body[0].type",
            "expected one of `fan`",
        ),
        (
            |it| it["sensors"][0]["measures"]["power"]["part"] = json!("elemnt"),
            "sensors[0].measures.power.part",
            "Use one of these: element",
        ),
        (
            |it| {
                it["look"]["shapes"] =
                    json!([{ "shape": "box", "position": { "x_m": 0, "y_m": 0, "z_m": 0 } }])
            },
            "look.shapes[0].shape",
            "expected one of `casing`",
        ),
        (
            |it| {
                drop(
                    it["body"][0]["sizes"]
                        .as_object_mut()
                        .expect("sizes")
                        .remove("power"),
                )
            },
            "body[0].sizes.power",
            "Add it",
        ),
    ];
    for (mistake, field, advice) in mistakes {
        followed.write(mistake);
        let problem = followed.wait_for_problem();
        assert_eq!(problem.file, "smart-heater/equipment.json");
        assert_eq!(problem.field, field);
        assert!(problem.message.contains(advice), "{problem}");
        // The one in the building goes on as it was.
        let expected = Arc::clone(&before);
        assert!(followed.see(move |it| *it.building() == expected));
        fs::write(followed.file(), &good).expect("a file");
        wait_for("it is corrected", || followed.problems().is_empty());
    }
}

#[test]
fn a_change_of_the_file_changes_the_equipment_that_is_there() {
    let followed = Followed::start(Mode::Paused);
    let step = |core: &Core| {
        let before = core.step();
        core.control.set_mode(Mode::Step);
        wait_for("a step", || core.step() > before);
    };
    // The program of the other heater in the building is not needed here.
    let mut other = followed.core.program();
    other.hear_step();
    drop(other);
    followed.core.change(add("smart-heater", vec![]));
    step(&followed.core);
    followed.write(|it| {
        // A new size, a new range, and a new sensor.
        it["name"] = json!("Better heater");
        let size =
            json!({ "id": "weight", "kind": { "number": { "unit": "kg", "min": 1, "max": 9 } } });
        it["sizes"].as_array_mut().expect("a list").push(size);
        it["defaults"]["sizes"]["weight"] = json!({ "value": 3, "unit": "kg" });
        let mut sensor = it["sensors"][1].clone();
        sensor["id"] = json!("second");
        it["sensors"].as_array_mut().expect("a list").push(sensor);
    });
    wait_for("the new sensor", || {
        followed.see(|it| {
            it.points()
                .values(&point("smart-heater-1/second"))
                .is_some()
        })
    });
    assert_eq!(followed.problems(), []);
    let weight = followed.see(|it| {
        let mut all = it.building().equipment().iter();
        let heater = all
            .find(|it| it.id.as_str() == "smart-heater-1")
            .expect("a heater");
        heater.sizes["weight"].value
    });
    assert_eq!(weight, Number::Number(3.0));
    step(&followed.core);

    // The way back over the change of the type.
    followed.core.change(Command::Undo);
    let is_there = |it: &Simulation| {
        let mut all = it.building().equipment().iter();
        all.any(|it| it.id.as_str() == "smart-heater-1")
    };
    assert!(!followed.see(is_there));
    step(&followed.core);
}

#[test]
fn a_type_that_the_building_cannot_have_waits_until_it_can() {
    let followed = Followed::start(Mode::Paused);
    followed.core.change(add("smart-heater", vec![]));
    let file = followed.file();
    let good = fs::read_to_string(&file).expect("a file");
    // The one that is there has 2 kW.
    followed.write(|it| {
        it["sizes"][0]["kind"]["number"]["max"] = json!(1);
        it["defaults"]["sizes"]["power"]["value"] = json!(1);
    });
    let problem = followed.wait_for_problem();
    assert_eq!(problem.file, "smart-heater/equipment.json");
    assert!(
        problem
            .message
            .contains("2 kW is outside the range 0.5 to 1 kW"),
        "{problem}"
    );
    fs::write(&file, &good).expect("a file");
    wait_for("it is corrected", || followed.problems().is_empty());

    // One that is in the building stays when its folder is gone. Then it can go.
    fs::remove_dir_all(file.parent().expect("a folder")).expect("it can be removed");
    let problem = followed.wait_for_problem();
    assert!(problem.message.contains("the folder is gone"), "{problem}");
    create(followed.own.path(), "smart-heater").expect("a new folder");
    wait_for("it is back", || followed.problems().is_empty());
    followed.core.change(Command::Undo);
    fs::remove_dir_all(file.parent().expect("a folder")).expect("it can be removed");
    wait_for("the type is gone", || {
        followed.see(|it| !it.building().types().contains_key("smart-heater"))
    });
    assert_eq!(followed.problems(), []);
}

/// Without this, equipment with a program could only be used by those who write it into the
/// files of a building.
#[test]
fn equipment_that_is_placed_while_the_building_runs_gets_its_program() {
    let folders = Folders::new();
    let core = Core::start_in(&folders, Mode::Batch);
    let mut first = core.program();
    first.hear_step();
    let mut second: Equipment = one_of("own-heater");
    second.id = id("heater-2");
    core.change(Command::Edit(Edit::Add {
        equipment: second,
        connections: vec![],
    }));
    let port = App::connect(core.api).port_of("heater-2");
    let mut program = Played::connect(port);
    assert_eq!(program.hear().expect("a message")["equipment"], "heater-2");
    program.say(&json!({ "type": "ready", "version": 1 }));
    first.ask_heater(0.0);
    program.hear_step();
    program.ask_heater(100.0);
    let end = core.step() + steps_in(2 * MINUTE);
    thread::scope(|scope| {
        scope.spawn(|| {
            while core.step() < end {
                first.hear_step();
                first.ask_heater(0.0);
            }
        });
        while core.step() < end {
            program.hear_step();
            program.ask_heater(100.0);
        }
    });
    let position = core.values("heater-2/heater").true_value;
    assert_eq!(position, Some(Number::Number(100.0)));
}
