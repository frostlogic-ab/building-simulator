//! Equipment with refrigerant in it: circuits that are joined through a building, their
//! sensors, and the protection of the compressor.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{Library, library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::connection::End;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, Problem, file};
use bsim_core::physics::balance::Balanced;
use bsim_core::physics::refrigerant::{BranchId, Circuit, Phase, Place, SECTIONS};
use bsim_core::points::{Decider, PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const TYPES: [&str; 3] = ["condensing-unit", "cooler", "heat-pump"];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn read_json(path: &Path) -> Json {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).expect("JSON")
}

/// The built-in types and those for these tests.
fn types() -> Library {
    let mut library = library();
    for name in TYPES {
        let (id, equipment) = load(&fixture(name)).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        library.insert(id, equipment);
    }
    library
}

/// The unit of a type with a change made to its file.
fn changed_type(name: &str, change: impl FnOnce(&mut Json)) -> Result<Library, Vec<Problem>> {
    let mut json = read_json(&fixture(name).join("equipment.json"));
    change(&mut json);
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join(name);
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    let (id, equipment) = load(&folder)?;
    let mut library = types();
    library.insert(id, equipment);
    Ok(library)
}

/// `one-room` with more equipment and more connections.
fn one_room_with(
    library: &Library,
    equipment: Vec<Json>,
    connections: Vec<Json>,
) -> Result<Building, Vec<Problem>> {
    let from = repository().join("buildings/one-room");
    let folder = TempDir::new().expect("a temporary folder");
    for file in ["building.json", "constructions.json", "rooms.json"] {
        fs::copy(from.join(file), folder.path().join(file)).expect("a copy");
    }
    for (list, new) in [("equipment", equipment), ("connections", connections)] {
        let name = format!("{list}.json");
        let mut json = read_json(&from.join(&name));
        json[list].as_array_mut().expect("a list").extend(new);
        fs::write(folder.path().join(name), json.to_string()).expect("a file");
    }
    file::load(folder.path(), library)
}

fn quantity(value: f64, unit: &str) -> Json {
    json!({ "value": value, "unit": unit })
}

fn unit(id: &str, equipment_type: &str, room: Option<&str>) -> Json {
    let mut unit = json!({
        "id": id,
        "name": id,
        "type": equipment_type,
        "position": { "x_m": 1, "y_m": 1, "z_m": 1 },
    });
    if let Some(room) = room {
        unit["room"] = json!(room);
    }
    unit
}

fn connection(id: &str, medium: &str, from: &str, to: &str, length: f64, diameter: f64) -> Json {
    let end = |it: &str| {
        let (id, port) = it.split_once('/').expect("an end");
        json!({ "id": id, "port": port })
    };
    json!({
        "id": id,
        "medium": medium,
        "from": end(from),
        "to": end(to),
        "sizes": { "length": quantity(length, "m"), "diameter": quantity(diameter, "mm") },
    })
}

/// A condensing unit outside, and two coolers in the room on the same pipes.
fn coolers(library: &Library) -> Result<Building, Vec<Problem>> {
    let equipment = vec![
        unit("outside-1", "condensing-unit", None),
        unit("cooler-1", "cooler", Some("room-1")),
        unit("cooler-2", "cooler", Some("room-1")),
    ];
    let mut connections = vec![
        connection(
            "condenser-in",
            "air",
            "outdoor/air",
            "outside-1/outdoor-air",
            1.0,
            800.0,
        ),
        connection(
            "condenser-out",
            "air",
            "outside-1/exhaust-air",
            "outdoor/air",
            1.0,
            800.0,
        ),
    ];
    for cooler in ["cooler-1", "cooler-2"] {
        let own = |it: &str| format!("{cooler}/{it}");
        connections.extend([
            connection(
                &format!("{cooler}-in"),
                "air",
                "room-1/air",
                &own("room-air"),
                1.0,
                500.0,
            ),
            connection(
                &format!("{cooler}-out"),
                "air",
                &own("cold-air"),
                "room-1/air",
                1.0,
                500.0,
            ),
            connection(
                &format!("{cooler}-liquid"),
                "refrigerant",
                "outside-1/liquid",
                &own("liquid"),
                15.0,
                10.0,
            ),
            connection(
                &format!("{cooler}-gas"),
                "refrigerant",
                &own("gas"),
                "outside-1/gas",
                15.0,
                22.0,
            ),
        ]);
    }
    one_room_with(library, equipment, connections)
}

fn start(building: Result<Building, Vec<Problem>>) -> Clock<Simulation> {
    let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let clock = Simulation::start(building);
    clock.control().set_mode(Mode::Batch);
    clock
}

fn run(clock: &mut Clock<Simulation>, time: Duration) {
    let step = clock.control().status().now.step();
    clock.run_until(step + steps_in(time));
}

fn send(clock: &Clock<Simulation>, command: Command) {
    let answer = Box::new(|outcome: Result<(), _>| assert_eq!(outcome, Ok(())));
    clock.control().send(Request::Change(command, answer));
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

fn write(clock: &Clock<Simulation>, id: &str, value: impl Into<Written>) {
    let command = Command::Write {
        who: Sender::You,
        point: point(id),
        value: value.into().0,
    };
    send(clock, command);
}

struct Written(Value);

impl From<f64> for Written {
    fn from(number: f64) -> Self {
        Self(Value::Number(number))
    }
}

impl From<bool> for Written {
    fn from(switch: bool) -> Self {
        Self(Value::Switch(switch))
    }
}

fn number(clock: &Clock<Simulation>, id: &str) -> f64 {
    let values = clock.simulated().points().values(&point(id));
    match values.and_then(|it| it.measured) {
        Some(Value::Number(number)) => number,
        other => panic!("{id} is {other:?}"),
    }
}

fn is_on(clock: &Clock<Simulation>, id: &str) -> bool {
    let values = clock.simulated().points().values(&point(id));
    match values.and_then(|it| it.measured.or(it.commanded)) {
        Some(Value::Switch(is_on)) => is_on,
        other => panic!("{id} is {other:?}"),
    }
}

/// The heat that a part got from outside the building in the last step, in W.
fn from_outside(clock: &Clock<Simulation>, part: &str) -> f64 {
    let reports = clock.simulated().heat_reports();
    let report = reports.iter().find(|it| it.part() == part);
    report.expect("the part").from_outside()
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn place(equipment: &str, port: &str) -> Place {
    Place::Between(End {
        id: id(equipment),
        port: id(port),
    })
}

fn only_circuit(clock: &Clock<Simulation>) -> &Circuit {
    match clock.simulated().refrigerant_circuits() {
        [circuit] => circuit,
        other => panic!("{} circuits", other.len()),
    }
}

fn start_coolers(clock: &Clock<Simulation>) {
    for (id, percent) in [
        ("outside-1/speed", 100.0),
        ("outside-1/fan", 100.0),
        ("cooler-1/fan", 100.0),
        ("cooler-1/expansion-valve", 50.0),
        ("cooler-2/fan", 100.0),
        ("cooler-2/expansion-valve", 50.0),
    ] {
        write(clock, id, percent);
    }
}

/// Sets the outdoors, in °C.
fn set_outdoors(clock: &Clock<Simulation>, temperature: f64) {
    let command = Command::ChangePhysically {
        point: point("outdoor/temperature"),
        value: Value::Number(temperature),
    };
    send(clock, command);
}

#[test]
fn coolers_and_a_condensing_unit_make_one_circuit() {
    let mut clock = start(coolers(&types()));
    set_outdoors(&clock, 25.0);
    run(&mut clock, MINUTE);
    let circuit = only_circuit(&clock);
    // Receiver, condenser and two evaporators, and where parts meet.
    let inside = 1 + 3 * SECTIONS;
    assert_eq!(circuit.states().count(), inside + 4 + 2 * 3);
    assert_eq!(circuit.refrigerant().designation(), "R290");
    let mass = circuit.mass();

    start_coolers(&clock);
    assert_balance(&mut clock, HOUR);
    let circuit = only_circuit(&clock);
    assert!((circuit.mass() / mass - 1.0).abs() < 1e-9);
    assert!(circuit.is_in_table());

    // The sensors feel what is in the circuit.
    let high = circuit
        .state(&place("outside-1", "hot-gas"))
        .expect("a place");
    let gauge = high.pressure / 1e5 - 1.013_25;
    assert!((number(&clock, "outside-1/high-pressure") - gauge).abs() < 1e-9);
    assert_eq!(number(&clock, "outside-1/hot-gas"), high.temperature);
    assert!((8.0..18.0).contains(&gauge), "{gauge} bar");
    let electricity = number(&clock, "outside-1/power");
    assert!((electricity * 1000.0 - circuit.power()).abs() < 1e-6);
    assert!((1.0..4.0).contains(&electricity), "{electricity} kW");

    // Both cool alike, and the refrigerant splits.
    for cooler in ["cooler-1", "cooler-2"] {
        let room = number(&clock, "room-unit-1/room-temperature");
        let cold = number(&clock, &format!("{cooler}/cold-air"));
        // The air also loses water, which takes a part of the cooling.
        assert!(cold < room - 3.0, "{cold} °C from {room} °C");
        let boiling = circuit
            .state(&place(cooler, "behind-valve"))
            .expect("a place");
        assert_eq!(boiling.phase, Phase::Mixture);
        assert!(boiling.temperature < cold, "{boiling:?}");
        let pipe = BranchId::Connection(id(&format!("{cooler}-gas")));
        let flow = circuit.flow(&pipe).expect("a pipe");
        assert!((0.005..0.03).contains(&flow), "{flow} kg/s");
    }
    assert!(from_outside(&clock, "outside-1/receiver") > 1000.0);

    // It stops, and everything comes to rest.
    write(&clock, "outside-1/speed", 0.0);
    assert_balance(&mut clock, HOUR);
    assert_eq!(number(&clock, "outside-1/power"), 0.0);
    assert!(number(&clock, "cooler-1/cold-air") > 10.0);
}

#[test]
fn a_heat_pump_moves_heat_between_two_water_circuits() {
    let source = |id: &str, temperature: f64| {
        let mut source = unit(id, "heat-source", None);
        source["settings"] = json!({
            "supply-temperature": quantity(temperature, "°C"),
            "pressure": quantity(15.0, "kPa"),
        });
        source
    };
    let equipment = vec![
        unit("heat-pump-1", "heat-pump", None),
        source("cold-side", 20.0),
        source("warm-side", 35.0),
    ];
    let pipe = |id: &str, from: &str, to: &str| connection(id, "water", from, to, 3.0, 25.0);
    let connections = vec![
        pipe("cold-1", "cold-side/supply", "heat-pump-1/cold-in"),
        pipe("cold-2", "heat-pump-1/cold-out", "cold-side/return"),
        pipe("warm-1", "warm-side/supply", "heat-pump-1/warm-in"),
        pipe("warm-2", "heat-pump-1/warm-out", "warm-side/return"),
    ];
    let mut clock = start(one_room_with(&types(), equipment, connections));
    write(&clock, "heat-pump-1/speed", 100.0);
    write(&clock, "heat-pump-1/expansion-valve", 50.0);
    assert_balance(&mut clock, HOUR);

    let (cold, warm) = (
        number(&clock, "heat-pump-1/cold-water"),
        number(&clock, "heat-pump-1/warm-water"),
    );
    assert!((5.0..18.5).contains(&cold), "{cold} °C");
    assert!((37.0..50.0).contains(&warm), "{warm} °C");
    let taken = from_outside(&clock, "cold-side/water");
    let given = -from_outside(&clock, "warm-side/water");
    let electricity = number(&clock, "heat-pump-1/power") * 1000.0;
    // The pipes lose a little too.
    let missing = (given - taken - electricity) / given;
    assert!(
        missing.abs() < 0.05,
        "{taken} W and {electricity} W in, {given} W out"
    );
    let factor = given / electricity;
    assert!((3.0..7.0).contains(&factor), "{factor}");
}

/// Seconds until `is_so`, at most `time`.
#[track_caller]
fn until(
    clock: &mut Clock<Simulation>,
    time: Duration,
    is_so: impl Fn(&Clock<Simulation>) -> bool,
) -> f64 {
    let first = clock.control().status().now.step();
    for step in 1..=steps_in(time) {
        clock.run_until(first + step);
        if is_so(clock) {
            return step as f64 * 0.5;
        }
    }
    panic!("not within {time:?}");
}

fn speed_asked(clock: &Clock<Simulation>) -> f64 {
    let values = clock
        .simulated()
        .points()
        .values(&point("outside-1/compressor"));
    match values.and_then(|it| it.commanded) {
        Some(Value::Number(percent)) => percent,
        other => panic!("{other:?}"),
    }
}

/// The limits of the fixture: 60 s of running at 30% at least, and 180 s of rest.
#[test]
fn a_compressor_runs_and_rests_for_long_enough() {
    let mut clock = start(coolers(&types()));
    set_outdoors(&clock, 25.0);
    start_coolers(&clock);
    // It has rested before, so it starts at once.
    let seconds = until(&mut clock, MINUTE, |it| speed_asked(it) == 100.0);
    assert!(seconds <= 0.5, "{seconds} s");
    run(&mut clock, Duration::from_secs(10));

    write(&clock, "outside-1/speed", 0.0);
    run(&mut clock, Duration::from_secs(1));
    assert_eq!(speed_asked(&clock), 30.0);
    let compressor = clock
        .simulated()
        .points()
        .values(&point("outside-1/compressor"));
    assert_eq!(
        compressor.and_then(|it| it.decider),
        Some(Decider::Protection)
    );
    let seconds = until(&mut clock, 2 * MINUTE, |it| speed_asked(it) == 0.0);
    assert!((48.0..50.0).contains(&seconds), "{seconds} s");

    // Hand does not help either.
    let hand = Command::SetHand {
        point: point("outside-1/compressor"),
        value: Value::Number(80.0),
    };
    send(&clock, hand);
    let seconds = until(&mut clock, 5 * MINUTE, |it| speed_asked(it) > 0.0);
    assert!((179.0..181.0).contains(&seconds), "{seconds} s");
    assert_eq!(speed_asked(&clock), 80.0);
}

#[test]
fn a_high_pressure_stops_the_compressor_until_someone_acknowledges_it() {
    let mut clock = start(coolers(&types()));
    set_outdoors(&clock, 35.0);
    start_coolers(&clock);
    run(&mut clock, 5 * MINUTE);
    assert!(!is_on(&clock, "outside-1/high-pressure-alarm"));

    write(&clock, "outside-1/fan", 0.0);
    until(&mut clock, HOUR, |it| {
        is_on(it, "outside-1/high-pressure-alarm")
    });
    assert_eq!(speed_asked(&clock), 0.0);
    assert!(number(&clock, "outside-1/high-pressure") < 22.0);
    write(&clock, "outside-1/fan", 100.0);
    run(&mut clock, HOUR);
    assert!(number(&clock, "outside-1/high-pressure") < 15.0);
    assert!(is_on(&clock, "outside-1/high-pressure-alarm"));
    assert_eq!(speed_asked(&clock), 0.0);

    write(&clock, "outside-1/acknowledge", true);
    run(&mut clock, MINUTE);
    assert!(!is_on(&clock, "outside-1/high-pressure-alarm"));
    assert!(!is_on(&clock, "outside-1/acknowledge"));
    assert_eq!(speed_asked(&clock), 100.0);
}

#[test]
fn a_low_pressure_stops_the_compressor_for_a_while() {
    let mut clock = start(coolers(&types()));
    set_outdoors(&clock, 25.0);
    start_coolers(&clock);
    run(&mut clock, 10 * MINUTE);
    for cooler in ["cooler-1", "cooler-2"] {
        write(&clock, &format!("{cooler}/expansion-valve"), 0.0);
    }
    until(&mut clock, 10 * MINUTE, |it| {
        number(it, "outside-1/low-pressure") < 1.0
    });
    let seconds = until(&mut clock, MINUTE, |it| {
        is_on(it, "outside-1/low-pressure-alarm")
    });
    assert!((19.0..22.0).contains(&seconds), "{seconds} s");
    assert_eq!(speed_asked(&clock), 0.0);

    for cooler in ["cooler-1", "cooler-2"] {
        write(&clock, &format!("{cooler}/expansion-valve"), 50.0);
    }
    until(&mut clock, 10 * MINUTE, |it| {
        !is_on(it, "outside-1/low-pressure-alarm")
    });
    until(&mut clock, 10 * MINUTE, |it| speed_asked(it) == 100.0);
}

/// Changing something else in the building leaves the refrigerant as it is.
#[test]
fn a_change_of_the_building_keeps_the_circuit_running() {
    let mut clock = start(coolers(&types()));
    set_outdoors(&clock, 25.0);
    start_coolers(&clock);
    run(&mut clock, 20 * MINUTE);
    let before = only_circuit(&clock).clone();
    let edit = Edit::Remove {
        equipment: id("cooler-2"),
    };
    send(&clock, Command::Edit(edit));
    run(&mut clock, Duration::from_millis(500));
    let after = only_circuit(&clock);
    assert_eq!(
        after.states().count(),
        before.states().count() - 3 - SECTIONS
    );
    for port in ["hot-gas", "liquid", "gas"] {
        let at = place("outside-1", port);
        let (old, new) = (before.state(&at).unwrap(), after.state(&at).unwrap());
        assert!(
            (new.pressure / old.pressure - 1.0).abs() < 0.1,
            "{old:?} {new:?}"
        );
    }
    assert_balance(&mut clock, HOUR);
    assert!(number(&clock, "cooler-1/cold-air") < 18.0);
}

// Descriptions and buildings that cannot be.

#[track_caller]
fn assert_problem(problems: Result<Building, Vec<Problem>>, field: &str, message: &str) {
    let problems = problems.expect_err("it should be refused");
    let is_there = |it: &Problem| it.field == field && it.message.contains(message);
    assert!(problems.iter().any(is_there), "{problems:#?}");
}

#[test]
fn a_description_with_mistakes_is_refused() {
    type Change = fn(&mut Json);
    let cases: [(&str, Change, &str, &str); 9] = [
        (
            "condensing-unit",
            |it| drop(it["body"][2].as_object_mut().unwrap().remove("refrigerant")),
            "body[2].refrigerant",
            "missing",
        ),
        (
            "condensing-unit",
            |it| it["body"][0]["refrigerant"] = json!("propane"),
            "body[0].refrigerant",
            "only a receiver has this",
        ),
        (
            "condensing-unit",
            |it| it["connections"][2]["medium"] = json!("water"),
            "body[0].paths.refrigerant.from",
            "the path is for refrigerant, but \"gas\" is for water",
        ),
        (
            "condensing-unit",
            |it| {
                it["sensors"][0]["measures"]["refrigerant-pressure"]["place"] = json!("behind-fan")
            },
            "sensors[0].measures.refrigerant-pressure.place",
            "no refrigerant passes",
        ),
        (
            "condensing-unit",
            |it| it["sensors"][3]["measures"]["power"]["part"] = json!("receiver"),
            "sensors[3].measures.power.part",
            "is not a fan, an electric heater or a compressor",
        ),
        (
            "condensing-unit",
            |it| it["controller"]["functions"][1]["values"]["high-above"]["value"] = json!(10),
            "controller.functions[1].values.high-above",
            "must be more than 15",
        ),
        (
            "cooler",
            |it| drop(it["actuators"].as_array_mut().unwrap().remove(0)),
            "body[0].id",
            "no actuator moves \"expansion-valve\"",
        ),
        (
            "condensing-unit",
            |it| it["body"][3]["paths"]["air"]["from"] = json!("room"),
            "body[3].paths.air.from",
            "only works in a room",
        ),
        (
            "condensing-unit",
            |it| {
                it["body"].as_array_mut().unwrap().push(json!({
                    "id": "heater", "type": "defrost-heater", "paths": {},
                    "sizes": { "power": { "value": 1, "unit": "kW" } },
                }));
            },
            "body[4].type",
            "there must be exactly one of each",
        ),
    ];
    for (name, change, field, message) in cases {
        let problems = changed_type(name, change).expect_err("it should be refused");
        let is_there = |it: &Problem| it.field == field && it.message.contains(message);
        assert!(problems.iter().any(is_there), "{field}: {problems:#?}");
    }
}

#[test]
fn a_circuit_that_cannot_be_filled_is_refused() {
    let without_receiver = changed_type("condensing-unit", |it| {
        it["body"].as_array_mut().unwrap().remove(2);
        it["body"][1]["paths"]["refrigerant"]["to"] = json!("liquid");
    });
    let field = |index: usize| format!("equipment[{index}].sizes");
    // Behind the five of `one-room`.
    let first = field(5);
    let message = "its circuit has no receiver";
    let problems = coolers(&without_receiver.expect("a valid type"));
    assert_problem(problems, &first, message);

    let too_full = changed_type("condensing-unit", |it| {
        it["body"][2]["sizes"]["charge"]["value"] = json!(5);
    });
    let message = "\"receiver\" is impossible: the charge does not fit";
    assert_problem(coolers(&too_full.expect("a valid type")), &first, message);

    let too_warm = changed_type("cooler", |it| {
        it["body"][1]["sizes"]["refrigerant-temperature"]["value"] = json!(25);
    });
    let message = "\"evaporator\" is impossible: the refrigerant must boil colder";
    assert_problem(
        coolers(&too_warm.expect("a valid type")),
        &field(6),
        message,
    );

    let too_strong = changed_type("cooler", |it| {
        it["body"][1]["sizes"]["power"]["value"] = json!(9);
    });
    let message = "\"evaporator\" is impossible: no heat exchanger can";
    assert_problem(
        coolers(&too_strong.expect("a valid type")),
        &field(6),
        message,
    );
}
