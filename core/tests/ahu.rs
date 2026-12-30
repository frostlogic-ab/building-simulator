//! The equipment format, and the air handling unit that is made with it.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{Library, library, load, schema};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Problem, file};
use bsim_core::physics::balance::Balanced;
use bsim_core::points::{Access, PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const HOUR: Duration = Duration::from_secs(3600);

/// Where the control valve stands, in %, for supply air near 24 °C.
const VALVE: f64 = 59.0;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cooker-hood")
}

fn read_json(path: &Path) -> Json {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

fn try_one_room_with(
    library: &Library,
    change: impl FnOnce(&mut BTreeMap<&str, Json>),
) -> Result<Building, Vec<Problem>> {
    let names = [
        "building.json",
        "constructions.json",
        "rooms.json",
        "equipment.json",
        "connections.json",
    ];
    let from = repository().join("buildings/one-room");
    let mut files: BTreeMap<_, _> = names
        .into_iter()
        .map(|name| (name, read_json(&from.join(name))))
        .collect();
    change(&mut files);
    let folder = TempDir::new().expect("a temporary folder");
    for (name, json) in files {
        fs::write(folder.path().join(name), json.to_string()).expect("a file");
    }
    file::load(folder.path(), library)
}

/// `one-room` with a change made to its files.
fn one_room_with(library: &Library, change: impl FnOnce(&mut BTreeMap<&str, Json>)) -> Building {
    try_one_room_with(library, change).expect("the changed building should be valid")
}

fn one_room() -> Building {
    one_room_with(&library(), |_| {})
}

fn start(building: Building) -> Clock<Simulation> {
    let clock = Simulation::start(building);
    clock.control().set_mode(Mode::Batch);
    clock
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn set_hand(clock: &Clock<Simulation>, id: &str, percent: f64) {
    let command = Command::SetHand {
        point: point(id),
        value: Value::Number(percent),
    };
    send(clock, id, command);
}

fn switch_off(clock: &Clock<Simulation>) {
    let id = "ahu-1/auto";
    let command = Command::Write {
        who: Sender::Bms,
        point: point(id),
        value: Value::Switch(false),
    };
    send(clock, id, command);
}

fn send(clock: &Clock<Simulation>, id: &str, command: Command) {
    let name = id.to_owned();
    let answer = Box::new(move |outcome: Result<(), _>| {
        outcome.unwrap_or_else(|refused| panic!("{name}: {refused}"));
    });
    clock.control().send(Request::Change(command, answer));
}

/// Opens the dampers and runs fans and wheel at full speed, with the valve at
/// `valve`, in %. All are held in Hand.
fn hold(clock: &Clock<Simulation>, valve: f64) {
    for actuator in ["dampers", "supply-fan", "extract-fan", "wheel"] {
        set_hand(clock, &format!("ahu-1/{actuator}"), 100.0);
    }
    set_hand(clock, "ahu-1/heating-valve", valve);
}

fn run(clock: &mut Clock<Simulation>, time: Duration) {
    clock.run_until(clock.control().status().now.step() + steps_in(time));
}

fn true_value(clock: &Clock<Simulation>, id: &str) -> f64 {
    let values = clock.simulated().points().values(&point(id));
    match values.and_then(|it| it.true_value) {
        Some(Value::Number(number)) => number,
        other => panic!("{id} is {other:?}"),
    }
}

/// What a part gets from outside the building, in W: the electricity of a fan, or
/// the heat of the heating water.
fn power(clock: &Clock<Simulation>, part: &str) -> f64 {
    let reports = clock.simulated().heat_reports();
    let report = reports.iter().find(|it| it.part() == part);
    report.unwrap_or_else(|| panic!("no {part}")).from_outside()
}

/// What a fan uses, in W.
fn electricity(clock: &Clock<Simulation>, part: &str) -> f64 {
    let reports = clock.simulated().heat_reports();
    let report = reports.iter().find(|it| it.part() == part);
    report.unwrap_or_else(|| panic!("no {part}")).electricity()
}

#[track_caller]
fn assert_near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected} ± {tolerance}"
    );
}

// The unit in its building.

/// Spec section 12, by hand: the coil gives about 1.7 kW, and the supply air is
/// about 24 °C, which holds the room at 21 °C.
#[test]
fn the_unit_and_the_room_settle_at_the_values_of_the_spec() {
    let mut clock = start(one_room());
    hold(&clock, VALVE);
    run(&mut clock, 42 * HOUR);
    let before = true_value(&clock, "ahu-1/extract-air");
    run(&mut clock, 6 * HOUR);

    let room = true_value(&clock, "ahu-1/extract-air");
    assert_near(room, before, 0.02);
    assert_near(room, 21.0, 1.0);
    assert_near(true_value(&clock, "ahu-1/air-flow"), 150.0, 1.5);
    assert_near(true_value(&clock, "ahu-1/supply-air"), 24.0, 1.0);
    let coil = power(&clock, "heat-source-1/water");
    assert_near(coil, 1700.0, 170.0);
    // The hand calculation has no fan heat. The coil gives that much less.
    let fan = electricity(&clock, "ahu-1/supply-fan");
    assert_near(coil + fan, 1700.0, 50.0);
    // The wheel recovers 80%.
    let after_wheel = true_value(&clock, "ahu-1/after-wheel");
    assert_near((after_wheel + 10.0) / (room + 10.0), 0.8, 0.01);
}

#[test]
fn the_whole_building_keeps_its_energy_balance_over_a_day() {
    let mut clock = start(one_room());
    hold(&clock, VALVE);
    assert_balance(&mut clock, 24 * HOUR);
}

#[test]
fn the_heat_adds_up_through_every_change() {
    let mut clock = start(one_room());
    hold(&clock, 100.0);
    assert_balance(&mut clock, HOUR);
    set_hand(&clock, "ahu-1/wheel", 0.0);
    assert_balance(&mut clock, HOUR);
    // The other fan sucks some air through the unit.
    set_hand(&clock, "ahu-1/extract-fan", 0.0);
    set_hand(&clock, "ahu-1/heating-valve", 20.0);
    assert_balance(&mut clock, HOUR);
    set_hand(&clock, "ahu-1/supply-fan", 0.0);
    set_hand(&clock, "ahu-1/dampers", 0.0);
    assert_balance(&mut clock, HOUR);
}

#[test]
fn a_shut_valve_in_the_pipe_takes_the_heat_away() {
    let shut = one_room_with(&library(), |files| {
        let equipment = &mut files.get_mut("equipment.json").unwrap()["equipment"];
        equipment[3]["settings"]["open"]["value"] = json!(false);
    });
    let mut clock = start(shut);
    hold(&clock, 100.0);
    run(&mut clock, 2 * HOUR);
    assert_eq!(power(&clock, "heat-source-1/water"), 0.0);
    let fan = electricity(&clock, "ahu-1/supply-fan") / (0.18 * 1006.0);
    let supply = true_value(&clock, "ahu-1/supply-air");
    assert_near(supply, true_value(&clock, "ahu-1/after-wheel") + fan, 0.05);
    // The coil has taken the temperature of the air that enters it.
    let water = true_value(&clock, "ahu-1/coil-return-water");
    assert_near(water, supply, 0.05);
}

#[test]
fn the_network_sees_the_points_of_the_spec() {
    let clock = start(one_room());
    let readings = clock.simulated().points().readings();
    let of = |access| -> BTreeSet<_> {
        let readings = readings
            .iter()
            .filter(|(device, _)| device.as_str() == "ahu-1");
        let readings = readings.filter(|(_, it)| it.access == access);
        readings.map(|(_, it)| it.spec.id.to_string()).collect()
    };
    let read = [
        "after-wheel",
        "air-flow",
        "coil-return-water",
        "dampers",
        "extract-air",
        "extract-duct-pressure",
        "extract-fan",
        "extract-fan-power",
        "filter-alarm",
        "filter-pressure-drop",
        "frost-alarm",
        "heating-valve",
        "low-air-flow-alarm",
        "outdoor-air",
        "running",
        "supply-air",
        "supply-duct-pressure",
        "supply-fan",
        "supply-fan-power",
    ];
    let write = [
        "alarm-acknowledge",
        "auto",
        "duct-pressure-setpoint",
        "fan-speed-setpoint",
        "pressure-control",
        "supply-air-setpoint",
    ];
    assert_eq!(of(Access::Read), read.map(str::to_owned).into());
    assert_eq!(of(Access::ReadWrite), write.map(str::to_owned).into());
    // The app knows that the wheel turns, and so does the controller.
    assert_eq!(true_value(&clock, "ahu-1/wheel"), 0.0);
    // Nothing of a valve without a motor.
    let devices: BTreeSet<_> = readings.iter().map(|(device, _)| device.as_str()).collect();
    assert_eq!(devices, ["ahu-1", "room-unit-1"].into());
}

#[test]
fn sensors_measure_close_to_the_truth() {
    let mut clock = start(one_room());
    hold(&clock, VALVE);
    run(&mut clock, 2 * HOUR);
    let points = clock.simulated().points();
    for (id, tolerance) in [
        ("ahu-1/outdoor-air", 0.5),
        ("ahu-1/supply-air", 0.5),
        ("ahu-1/coil-return-water", 1.0),
        ("ahu-1/air-flow", 6.0),
        ("ahu-1/filter-pressure-drop", 4.0),
        ("ahu-1/heating-valve", 0.5),
    ] {
        let measured = points.values(&point(id)).and_then(|it| it.measured);
        let Some(Value::Number(measured)) = measured else {
            panic!("{id} measures nothing");
        };
        assert_near(measured, true_value(&clock, id), tolerance);
    }
    assert_near(true_value(&clock, "ahu-1/outdoor-air"), -10.0, 1e-9);
    assert_near(true_value(&clock, "ahu-1/filter-pressure-drop"), 80.0, 1.0);
}

/// Also before anything has moved, and after the unit has run and stopped.
#[test]
fn a_stopped_unit_feels_the_outdoors_and_the_room_in_its_ducts() {
    #[track_caller]
    fn assert_still(clock: &Clock<Simulation>) {
        assert_near(true_value(clock, "ahu-1/outdoor-air"), -10.0, 0.01);
        let room = true_value(clock, "ahu-1/extract-air");
        assert_near(room, 20.5, 1.0);
        assert_near(true_value(clock, "ahu-1/supply-air"), room, 0.01);
    }

    let mut clock = start(one_room());
    assert_still(&clock);
    switch_off(&clock);
    run(&mut clock, HOUR);
    assert_still(&clock);
    hold(&clock, VALVE);
    run(&mut clock, HOUR);
    for actuator in ["dampers", "supply-fan", "extract-fan", "wheel"] {
        set_hand(&clock, &format!("ahu-1/{actuator}"), 0.0);
    }
    run(&mut clock, HOUR);
    assert_still(&clock);
}

// Buildings that cannot be put together.

#[track_caller]
fn assert_refused(change: impl FnOnce(&mut BTreeMap<&str, Json>), place: &str, message: &str) {
    let problems = try_one_room_with(&library(), change).expect_err("the building is broken");
    let [problem] = &problems[..] else {
        panic!("expected one problem, got {problems:#?}");
    };
    let text = problem.to_string();
    assert!(text.starts_with(&format!("{place}: ")), "{text}");
    assert!(text.contains(message), "{text}");
}

#[test]
fn a_coil_that_cannot_exist_is_refused() {
    assert_refused(
        |files| {
            let equipment = &mut files.get_mut("equipment.json").unwrap()["equipment"];
            equipment[0]["sizes"]["coil-water-out"]["value"] = json!(70);
        },
        "equipment.json: equipment[0].sizes",
        "the part \"coil\" is impossible: no coil can give that power",
    );
}

// The format.

#[test]
fn every_folder_in_equipment_is_built_in_and_loads_as_one_of_your_own() {
    let folders = fs::read_dir(repository().join("equipment")).expect("a folder");
    let folders = folders.map(|it| it.expect("a folder entry").path());
    let types = folders.filter(|it| !it.ends_with("schema"));
    let types = types.map(|it| {
        let (id, own) = load(&it).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let mut own = (*own).clone();
        // Only your own keep the text of their file, for the app.
        own.own_file = None;
        (id, Arc::new(own))
    });
    assert_eq!(types.collect::<Library>(), library());
}

#[test]
fn the_schema_matches_the_rust_types() {
    let (name, expected) = schema();
    let path = repository().join("equipment/schema").join(name);
    let text = fs::read_to_string(path).unwrap_or_default();
    assert!(
        text == expected,
        "equipment/schema/ is out of date. Run: cargo run -p bsim-core --example write_schemas"
    );
}

#[test]
fn every_number_in_a_built_in_type_has_a_source() {
    fn assert_sources(path: &str, json: &Json) {
        match json {
            Json::Object(fields) => {
                let is_value = fields.get("value").is_some_and(Json::is_number);
                let is_guess = is_value
                    || fields.contains_key("percent")
                    || fields.contains_key("travel_time_s")
                    || fields.contains_key("delay_s");
                assert!(!is_guess || fields.contains_key("source"), "{path}");
                for (name, field) in fields {
                    assert_sources(&format!("{path}.{name}"), field);
                }
            }
            Json::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    assert_sources(&format!("{path}[{index}]"), item);
                }
            }
            _ => {}
        }
    }
    for id in library().keys() {
        let path = repository().join(format!("equipment/{id}/equipment.json"));
        assert_sources(id.as_str(), &read_json(&path));
    }
}

/// A cooker hood in the room, with its own way out of the building. A hand has set
/// its flap to `flap`, in %.
fn one_room_with_a_hood(flap: f64) -> Building {
    let mut library = library();
    let (id, hood) = load(&fixture()).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    library.insert(id, hood);
    one_room_with(&library, |files| {
        let equipment = &mut files.get_mut("equipment.json").unwrap()["equipment"];
        equipment.as_array_mut().unwrap().push(json!({
            "id": "hood-1",
            "name": "Hood",
            "type": "cooker-hood",
            "room": "room-1",
            "position": { "x_m": 2, "y_m": 2, "z_m": 2 },
            "sizes": {
                "air-flow": { "value": 60, "unit": "l/s" },
                "fan-pressure": { "value": 100, "unit": "Pa" },
            },
            "settings": { "flap": { "value": flap, "unit": "%" } },
        }));
        let connections = &mut files.get_mut("connections.json").unwrap()["connections"];
        for (id, from, to) in [
            ("hood-inlet", ["room-1", "air"], ["hood-1", "room-air"]),
            ("hood-outlet", ["hood-1", "exhaust-air"], ["outdoor", "air"]),
        ] {
            let end = |[id, port]: [&str; 2]| json!({ "id": id, "port": port });
            connections.as_array_mut().unwrap().push(json!({
                "id": id,
                "medium": "air",
                "from": end(from),
                "to": end(to),
                "sizes": {
                    "diameter": { "value": 160, "unit": "mm" },
                    "length": { "value": 1, "unit": "m" },
                },
            }));
        }
    })
}

#[test]
fn an_invented_type_from_a_folder_works_like_a_built_in_one() {
    let mut clock = start(one_room_with_a_hood(100.0));
    hold(&clock, VALVE);
    run(&mut clock, HOUR);
    let without = true_value(&clock, "ahu-1/air-flow");
    // Its flap leaks nothing in while the fan stands.
    assert!(true_value(&clock, "hood-1/air-flow") < 20.0);

    let write = Command::Write {
        who: Sender::Address("192.0.2.7:5000".parse().expect("an address")),
        point: point("hood-1/fan"),
        value: Value::Number(100.0),
    };
    let answer = Box::new(|outcome: Result<(), _>| assert_eq!(outcome, Ok(())));
    clock.control().send(Request::Change(write, answer));
    assert_balance(&mut clock, HOUR);

    let flow = true_value(&clock, "hood-1/air-flow");
    assert!(flow > 30.0, "{flow} l/s");
    // The room must get what the hood takes, so the unit gives more.
    assert!(true_value(&clock, "ahu-1/air-flow") > without + 1.0);
    let warmer = power(&clock, "hood-1/fan") / (flow * 1.2 / 1000.0 * 1006.0);
    let room = true_value(&clock, "ahu-1/extract-air");
    assert_near(
        true_value(&clock, "hood-1/exhaust-air"),
        room + warmer,
        0.05,
    );

    // The network sees its points, and not the flap that only a hand can set.
    let readings = clock.simulated().points().readings();
    assert!(readings.get(&point("hood-1/fan")).is_some());
    assert!(readings.get(&point("hood-1/flap")).is_none());
    assert!(readings.get(&point("hood-1/exhaust-air")).is_none());
    assert_eq!(true_value(&clock, "hood-1/flap"), 100.0);
}

#[test]
fn a_flap_that_a_hand_has_shut_stops_the_air() {
    let mut clock = start(one_room_with_a_hood(0.0));
    set_hand(&clock, "hood-1/fan", 100.0);
    run(&mut clock, HOUR);
    assert_near(true_value(&clock, "hood-1/air-flow"), 0.0, 0.1);
}

// Broken equipment files.

/// The unit with a change made to its file.
fn changed(change: impl FnOnce(&mut Json)) -> Result<(), Vec<Problem>> {
    let mut json = read_json(&repository().join("equipment/ahu/equipment.json"));
    change(&mut json);
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join("my-unit");
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    load(&folder).map(|_| ())
}

/// Checks that the first problem after the change names the file and this field.
/// One mistake can have more than one effect.
#[track_caller]
fn assert_problem(change: impl FnOnce(&mut Json), field: &str, message: &str) {
    let problems = changed(change).expect_err("the file is broken");
    let problem = &problems[0];
    assert_eq!(problem.file, "my-unit/equipment.json");
    assert_eq!(problem.field, field, "{problems:#?}");
    assert!(problem.message.contains(message), "{problem}");
    let start = format!("my-unit/equipment.json: {field}: ");
    assert!(problem.to_string().starts_with(&start), "{problem}");
}

#[test]
fn an_unchanged_copy_is_valid() {
    assert_eq!(changed(|_| {}), Ok(()));
}

#[test]
fn broken_values_are_named() {
    assert_problem(
        |json| json["format_version"] = json!(2),
        "format_version",
        "this program reads version 1, not 2",
    );
    assert_problem(
        |json| json["body"][0]["type"] = json!("propeller"),
        "body[0].type",
        "unknown variant `propeller`, expected one of `fan`",
    );
    assert_problem(
        |json| json["body"][0]["sizes"]["velocity"]["value"] = json!("fast"),
        "body[0].sizes.velocity.value",
        "expected a number",
    );
    assert_problem(
        |json| json["body"][0]["sizes"]["velocity"]["unit"] = json!("km/h"),
        "body[0].sizes.velocity.unit",
        "must be \"m/s\"",
    );
    assert_problem(
        |json| json["body"][0]["sizes"]["velocity"]["value"] = json!(300),
        "body[0].sizes.velocity.value",
        "300 m/s is outside the range",
    );
    assert_problem(
        |json| json["body"][0]["sizes"]["velocity"]["size"] = json!("air-flow"),
        "body[0].sizes.velocity",
        "a value with its unit, or only a size",
    );
    assert_problem(
        |json| json["sensors"][0]["accuracy"]["noise"] = json!(-1),
        "sensors[0].accuracy.noise",
        "lower than 0",
    );
    assert_problem(
        |json| json["sizes"][0]["kind"]["number"]["max"] = json!(10),
        "sizes[0].kind.number.max",
        "must be more than the smallest value, 50",
    );
    assert_problem(
        |json| json["actuators"][0]["by"]["motor"]["safe_position"]["at"] = json!(120),
        "actuators[0].by.motor.safe_position.at",
        "120 % is outside the range 0 to 100 %",
    );
}

#[test]
fn parts_that_do_not_fit_together_are_named() {
    assert_problem(
        |json| {
            let sizes = json["body"][1]["sizes"].as_object_mut().unwrap();
            sizes.remove("pressure-drop");
        },
        "body[1].sizes.pressure-drop",
        "missing",
    );
    assert_problem(
        |json| json["body"][1]["sizes"]["colour"] = json!({ "size": "air-flow" }),
        "body[1].sizes.colour",
        "Known: air-flow, pressure-drop",
    );
    assert_problem(
        |json| json["body"][1]["sizes"]["air-flow"]["size"] = json!("flow"),
        "body[1].sizes.air-flow.size",
        "there is no size with the id \"flow\"",
    );
    assert_problem(
        |json| json["body"][1]["sizes"]["air-flow"]["size"] = json!("coil-power"),
        "body[1].sizes.air-flow.size",
        "\"coil-power\" is in kW, but this must be in l/s",
    );
    assert_problem(
        |json| json["sizes"][3]["kind"]["number"]["max"] = json!(100),
        "body[2].sizes.heat-recovery.size",
        "can be from 0 to 100 %, but this must be from 0 to 95 %",
    );
    assert_problem(
        |json| json["body"][4]["paths"]["water"]["to"] = json!("supply-air"),
        "body[4].paths.water.to",
        "the path is for water, but \"supply-air\" is for air",
    );
}

#[test]
fn a_place_that_leads_nowhere_is_named() {
    let problems = changed(|json| {
        json["body"][1]["paths"]["air"]["to"] = json!("before-wheeel");
    });
    let problems = problems.expect_err("the file is broken");
    let fields: Vec<_> = problems.iter().map(|it| it.field.as_str()).collect();
    assert_eq!(
        fields,
        ["body[1].paths.air.to", "body[2].paths.supply.from"]
    );
    let text = problems[0].to_string();
    assert!(
        text.contains("\"before-wheeel\" is not a connection"),
        "{text}"
    );
}

#[test]
fn references_to_nothing_are_named() {
    assert_problem(
        |json| json["sensors"][0]["measures"]["temperature"]["place"] = json!("roof"),
        "sensors[0].measures.temperature.place",
        "no air, water or refrigerant passes a place with the id \"roof\"",
    );
    assert_problem(
        |json| json["sensors"][5]["measures"]["air-flow"]["path"] = json!("water"),
        "sensors[5].measures.air-flow.path",
        "\"supply-fan\" has no path \"water\" for air",
    );
    assert_problem(
        |json| json["sensors"][0]["range"]["unit"] = json!("K"),
        "sensors[0].range.unit",
        "must be \"°C\"",
    );
    assert_problem(
        |json| json["actuators"][0]["moves"][1] = json!("coil"),
        "actuators[0].moves[1]",
        "has nothing that moves",
    );
    assert_problem(
        |json| {
            json["actuators"][0]["moves"].as_array_mut().unwrap().pop();
        },
        "body[8].id",
        "no actuator moves \"exhaust-damper\"",
    );
    assert_problem(
        |json| json["points"][0]["sensor"]["id"] = json!("indoor-air"),
        "points[0].sensor.id",
        "there is no sensor with the id \"indoor-air\"",
    );
    assert_problem(
        |json| json["points"][11]["status"]["id"] = json!("supply-air"),
        "points[11].status.id",
        "already used",
    );
    assert_problem(
        |json| json["points"][16]["setpoint"]["start"]["setting"] = json!("speed"),
        "points[16].setpoint.start.setting",
        "there is no setting with the id \"speed\"",
    );
    assert_problem(
        |json| json["controller"]["functions"][1]["writes"]["supply-fan"] = json!("supply-air"),
        "controller.functions[1].writes.supply-fan",
        "no motor, setpoint or status with the id \"supply-air\"",
    );
    assert_problem(
        |json| json["controller"]["interval_s"] = json!(0.7),
        "controller.interval_s",
        "whole number of steps",
    );
    assert_problem(
        |json| json["look"]["shapes"][1]["part"] = json!("door"),
        "look.shapes[1].part",
        "there is no part with the id \"door\"",
    );
    assert_problem(
        |json| json["tour"][0]["parts"] = json!(["door"]),
        "tour[0].parts[0]",
        "there is no part with the id \"door\"",
    );
    assert_problem(
        |json| json["tour"][0]["text"] = json!("It is {warm:1} now"),
        "tour[0].text",
        "there is no point with the id \"warm\"",
    );
    assert_problem(
        |json| json["tour"][0]["text"] = json!("It is {supply-air now"),
        "tour[0].text",
        "a brace has no other one that belongs to it",
    );
}

#[test]
fn a_controller_that_cannot_work_is_named() {
    // The functions in the file: start and stop, fan speed, temperature, frost
    // protection, low air flow, dirty filter.
    assert_problem(
        |json| json["controller"]["functions"][1]["type"] = json!("magic"),
        "controller.functions[1].type",
        "unknown variant `magic`, expected one of `start-stop`",
    );
    assert_problem(
        |json| {
            let reads = &mut json["controller"]["functions"][3]["reads"];
            reads.as_object_mut().unwrap().remove("measured");
        },
        "controller.functions[3].reads.measured",
        "missing",
    );
    assert_problem(
        |json| json["controller"]["functions"][1]["reads"]["speed"] = json!("auto"),
        "controller.functions[1].reads.speed",
        "Known: speed-setpoint, by-pressure",
    );
    assert_problem(
        |json| json["controller"]["functions"][3]["reads"]["measured"] = json!("air-flow"),
        "controller.functions[3].reads.measured",
        "\"air-flow\" is in l/s, but this must be in °C",
    );
    assert_problem(
        |json| json["controller"]["functions"][0]["reads"]["on"] = json!("supply-air"),
        "controller.functions[0].reads.on",
        "\"supply-air\" is a number, but this must be a switch",
    );
    assert_problem(
        |json| json["actuators"][0]["by"]["motor"]["position_sensor"] = json!(null),
        "controller.functions[0].reads.damper-position",
        "\"dampers\" has no position sensor",
    );
    assert_problem(
        |json| json["controller"]["functions"][3]["writes"]["alarm"] = json!("auto"),
        "controller.functions[3].writes.alarm",
        "\"auto\" must be a status that is a switch",
    );
    assert_problem(
        |json| json["controller"]["functions"][2]["writes"]["first"] = json!("supply-fan"),
        "controller.functions[2].writes.first",
        "\"supply-fan\" is already written by a function",
    );
    assert_problem(
        |json| {
            let values = &mut json["controller"]["functions"][4]["values"];
            values["below"] = json!({ "value": 30, "unit": "Pa" });
        },
        "controller.functions[4].values.below.unit",
        "must be \"l/s\"",
    );
    assert_problem(
        |json| {
            let values = &mut json["controller"]["functions"][5]["values"];
            values.as_object_mut().unwrap().remove("above");
        },
        "controller.functions[5].values",
        "must have \"below\", \"above\" or both",
    );
    assert_problem(
        |json| {
            let values = &mut json["controller"]["functions"][3]["values"];
            values["release-above"]["value"] = json!(5);
        },
        "controller.functions[3].values.release-above",
        "must be more than 7",
    );
}

/// Checks what is said about the values of the low air flow alarm. They are `below`, which
/// is 20% of 50 to 5000 l/s, and `delay`.
#[track_caller]
fn assert_tuning(name: &str, value: Json, field: &str, message: &str) {
    let change = |json: &mut Json| {
        let function = &mut json["controller"]["functions"][4];
        assert_eq!(function["id"], "low-air-flow");
        function["values"][name] = value;
    };
    let problems = changed(change).expect_err("the file is broken");
    let [problem] = &problems[..] else {
        panic!("expected one problem, got {problems:#?}");
    };
    let field = format!("controller.functions[4].values.{field}");
    assert_eq!(problem.field, field, "{problem}");
    assert!(problem.message.contains(message), "{problem}");
}

#[test]
fn a_share_of_a_size_that_cannot_work_is_named() {
    assert_tuning(
        "below",
        json!({ "size": "flow", "percent": 20 }),
        "below.size",
        "there is no size with the id \"flow\". Use one of these: air-flow, coil-air-in",
    );
    assert_tuning(
        "below",
        json!({ "size": "coil-power", "percent": 20 }),
        "below.size",
        "20% of \"coil-power\" is in kW, but this must be in l/s",
    );
    assert_tuning(
        "below",
        json!({ "size": "air-flow", "percent": 300 }),
        "below.size",
        "300% of \"air-flow\" can be from 150 to 15000 l/s, but this must be from 0 to 10000 l/s",
    );
    for percent in [0, -20] {
        assert_tuning(
            "below",
            json!({ "size": "air-flow", "percent": percent }),
            "below.percent",
            "must be more than 0",
        );
    }
    for mixed in [
        json!({ "size": "air-flow" }),
        json!({ "percent": 20 }),
        json!({ "size": "air-flow", "percent": 20, "unit": "l/s" }),
        json!({ "size": "air-flow", "percent": 20, "value": 30 }),
    ] {
        let message = "a value with its unit, or a size with a percent of it";
        assert_tuning("below", mixed, "below", message);
    }
}

#[test]
fn limits_with_nothing_between_them_are_named_for_every_size() {
    let above =
        |above: Json| changed(|json| json["controller"]["functions"][4]["values"]["above"] = above);
    assert_eq!(above(json!({ "size": "air-flow", "percent": 120 })), Ok(()));
    assert_eq!(above(json!({ "value": 1001, "unit": "l/s" })), Ok(()));
    assert_tuning(
        "above",
        json!({ "size": "air-flow", "percent": 20 }),
        "above",
        "must be more than \"below\" for every size that a building can give, but it can be 10 \
         when \"below\" is 10",
    );
    assert_tuning(
        "above",
        json!({ "value": 500, "unit": "l/s" }),
        "above",
        "it can be 500 when \"below\" is 1000",
    );
}

#[test]
fn a_folder_without_a_type_is_named() {
    let folder = TempDir::new().expect("a temporary folder");
    let empty = folder.path().join("empty");
    fs::create_dir(&empty).expect("a folder");
    let problems = load(&empty).expect_err("there is no file");
    let text = problems[0].to_string();
    assert!(
        text.starts_with("empty/equipment.json: cannot read "),
        "{text}"
    );

    let badly_named = folder.path().join("My unit");
    fs::create_dir(&badly_named).expect("a folder");
    fs::copy(
        fixture().join("equipment.json"),
        badly_named.join("equipment.json"),
    )
    .expect("a copy");
    let problems = load(&badly_named).expect_err("the name is no id");
    let text = problems[0].to_string();
    assert!(text.contains("\"My unit\" is not an id"), "{text}");
}
