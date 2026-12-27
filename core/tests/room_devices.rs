//! The room unit and the electric heater, in `buildings/one-room`.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{library, load};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Problem, file};
use bsim_core::physics::balance::Balanced;
use bsim_core::points::{Access, PointId, Refused, Sender, Values};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const ON: Value = Value::Switch(true);
const OFF: Value = Value::Switch(false);

const ROOM: &str = "room-unit-1/room-temperature";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(path: &Path) -> Json {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

/// `one-room` with more rooms and equipment, which has electricity.
fn one_room_with(rooms: &[Json], equipment: &[Json]) -> Result<Building, Vec<Problem>> {
    let from = repository().join("buildings/one-room");
    let folder = TempDir::new().expect("a temporary folder");
    for name in ["building", "constructions"] {
        let name = format!("{name}.json");
        fs::copy(from.join(&name), folder.path().join(&name)).expect("a copy");
    }
    // Everything here needs electricity.
    let cables = equipment.iter().map(|it| {
        json!({
            "id": format!("{}-cable", it["id"].as_str().expect("an id")),
            "medium": "electricity",
            "from": { "id": "electricity-supply-1", "port": "out" },
            "to": { "id": it["id"], "port": "power" },
            "sizes": {
                "length": { "value": 10, "unit": "m" },
                "cross-section": { "value": 2.5, "unit": "mm²" },
            },
        })
    });
    let cables: Vec<_> = cables.collect();
    for (list, more) in [
        ("rooms", rooms),
        ("equipment", equipment),
        ("connections", cables.as_slice()),
    ] {
        let name = format!("{list}.json");
        let mut json = read_json(&from.join(&name));
        json[list].as_array_mut().unwrap().extend_from_slice(more);
        fs::write(folder.path().join(&name), json.to_string()).expect("a file");
    }
    file::load(folder.path(), &library())
}

/// `heater-1` as it comes from the library, with this setpoint in °C.
fn heater(setpoint: f64) -> Json {
    let heater = &library()["electric-heater"];
    let mut settings = json!(heater.defaults.settings);
    settings["setpoint"]["value"] = json!(setpoint);
    json!({
        "id": "heater-1",
        "name": "Heater",
        "type": "electric-heater",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 1, "z_m": 0 },
        "sizes": heater.defaults.sizes,
        "settings": settings,
    })
}

fn heater_of(kilowatts: f64, setpoint: f64) -> Json {
    let mut heater = heater(setpoint);
    heater["sizes"]["power"]["value"] = json!(kilowatts);
    heater
}

/// The building at work, at −10 °C outdoors. The room starts at 21 °C.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// With the air handling unit switched off.
    fn new(equipment: &[Json]) -> Self {
        Self::with(&[], equipment)
    }

    fn with(rooms: &[Json], equipment: &[Json]) -> Self {
        let building = one_room_with(rooms, equipment);
        let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        let run = Self { clock };
        run.write("ahu-1/auto", OFF);
        run
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// The minutes until `is_so`, or a panic after `most`.
    #[track_caller]
    fn minutes_until(&mut self, most: u32, is_so: impl Fn(&Self) -> bool) -> u32 {
        for minute in 1..=most {
            self.run(MINUTE);
            if is_so(self) {
                return minute;
            }
        }
        panic!("not after {most} minutes: {}", self.true_value(ROOM));
    }

    fn write(&self, id: &str, value: Value) {
        self.write_expecting(id, value, |outcome| *outcome == Ok(()));
    }

    fn write_expecting(&self, id: &str, value: Value, fits: fn(&Result<(), Refused>) -> bool) {
        let command = Command::Write {
            who: Sender::Bms,
            point: point(id),
            value,
        };
        let text = format!("{command:?}");
        let answer = Box::new(move |outcome| assert!(fits(&outcome), "{text}: {outcome:?}"));
        self.clock.control().send(Request::Change(command, answer));
    }

    fn values(&self, id: &str) -> Values {
        let values = self.clock.simulated().points().values(&point(id));
        values.unwrap_or_else(|| panic!("no {id}"))
    }

    fn true_value(&self, id: &str) -> f64 {
        number(self.values(id).true_value)
    }

    fn measured(&self, id: &str) -> f64 {
        number(self.values(id).measured)
    }

    /// The electricity of the heater, in W.
    fn heater_power(&self) -> f64 {
        let reports = self.clock.simulated().heat_reports();
        let mut heaters = reports.iter().filter(|it| it.part() == "heater-1/element");
        heaters.next().expect("a heater").electricity()
    }

    /// The points of a device that the network has this access to.
    fn offered(&self, device: &str, access: Access) -> BTreeSet<String> {
        let readings = self.clock.simulated().points().readings();
        let readings = readings.iter();
        let readings = readings.filter(|(id, it)| id.as_str() == device && it.access == access);
        readings.map(|(_, it)| it.spec.id.to_string()).collect()
    }
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

#[track_caller]
fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is not a number"),
    }
}

#[track_caller]
fn assert_near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected} ± {tolerance}"
    );
}

fn set<const N: usize>(ids: [&str; N]) -> BTreeSet<String> {
    ids.map(str::to_owned).into()
}

// The room unit.

#[test]
fn the_room_unit_offers_what_it_measures_and_its_setpoint() {
    let mut run = Run::new(&[]);
    let id = "room-unit-1";
    let read = set([
        "co2",
        "condensation-risk",
        "cooling-valve",
        "dew-point",
        "humidity",
        "radiator-valve",
        "room-temperature",
    ]);
    assert_eq!(run.offered(id, Access::Read), read);
    let write = set(["cold-water-temperature", "cooling-setpoint", "setpoint"]);
    assert_eq!(run.offered(id, Access::ReadWrite), write);

    let setpoint = |run: &Run| number(run.values("room-unit-1/setpoint").commanded);
    assert_eq!(setpoint(&run), 21.0);
    run.write("room-unit-1/setpoint", Value::Number(19.5));
    run.write_expecting(ROOM, Value::Number(25.0), |outcome| {
        *outcome == Err(Refused::ReadOnly)
    });
    run.write_expecting("room-unit-1/setpoint", Value::Number(50.0), |outcome| {
        matches!(outcome, Err(Refused::BadValue(_)))
    });
    run.run(STEP);
    assert_eq!(setpoint(&run), 19.5);
}

#[test]
fn the_room_unit_feels_the_air_of_its_room() {
    let mut run = Run::new(&[]);
    run.write("ahu-1/auto", ON);
    run.run(6 * HOUR);
    // What the unit takes out is air from the room, as it was one step before.
    let extract = run.true_value("ahu-1/extract-air");
    assert_near(run.true_value(ROOM), extract, 0.001);
}

/// The test follows the true temperature with the delay itself. What is left must
/// be the offset, the noise and the rounding.
#[test]
fn the_measured_temperature_follows_the_true_one() {
    let sensor = &library()["room-unit"].sensors[0].accuracy;
    assert!(sensor.delay_s > 0.0 && sensor.noise > 0.0 && sensor.rounding > 0.0);
    let kept = (-STEP.as_secs_f64() / sensor.delay_s).exp();

    // A large heater, so that the room warms fast.
    let mut run = Run::new(&[heater_of(6.0, 35.0)]);
    let mut felt = run.true_value(ROOM);
    let mut most_behind: f64 = 0.0;
    let mut errors = Vec::new();
    for _ in 0..steps_in(2 * HOUR) {
        run.run(STEP);
        let (now, measured) = (run.true_value(ROOM), run.measured(ROOM));
        felt = now + (felt - now) * kept;
        most_behind = most_behind.max(now - felt);
        errors.push(measured - felt - sensor.offset);
        let steps = measured / sensor.rounding;
        assert_near(steps, steps.round(), 1e-6);
    }
    // Without the delay, this is what would be wrong.
    assert!(most_behind > 0.5, "{most_behind} K");

    let count = errors.len() as f64;
    let mean = errors.iter().sum::<f64>() / count;
    assert_near(mean, 0.0, 0.005);
    let spread = errors.iter().map(|it| (it - mean).powi(2)).sum::<f64>() / count;
    // Rounding adds the spread of an even distribution over one step.
    let expected = sensor.noise.powi(2) + sensor.rounding.powi(2) / 12.0;
    assert_near(spread.sqrt(), expected.sqrt(), 0.005);
}

// The electric heater.

#[test]
fn the_heater_offers_the_points_of_a_thermostat() {
    let run = Run::new(&[heater(21.0)]);
    let read = set(["power", "room-temperature"]);
    assert_eq!(run.offered("heater-1", Access::Read), read);
    let write = set(["on", "setpoint"]);
    assert_eq!(run.offered("heater-1", Access::ReadWrite), write);
}

#[test]
fn a_heater_gives_2_kw_by_default_and_can_have_from_half_a_kw_to_6() {
    for (heater, watts) in [
        (heater(25.0), 2000.0),
        (heater_of(0.5, 25.0), 500.0),
        (heater_of(6.0, 25.0), 6000.0),
    ] {
        let mut run = Run::new(&[heater]);
        run.run(MINUTE);
        assert_eq!(run.heater_power(), watts);
        assert_eq!(run.measured("heater-1/power"), watts / 1000.0);
    }
    for kilowatts in [0.4, 6.1] {
        let wrong = one_room_with(&[], &[heater_of(kilowatts, 21.0)]);
        let wrong = wrong.expect_err("the size is out of range");
        assert_eq!(wrong.len(), 1, "{wrong:#?}");
        assert_eq!(wrong[0].field, "equipment[5].sizes.power.value");
    }
}

#[test]
fn a_heater_warms_the_room_and_stops_at_its_setpoint() {
    let mut without = Run::new(&[]);
    let mut run = Run::new(&[heater(22.0)]);
    without.run(5 * MINUTE);
    run.run(5 * MINUTE);
    let warmer = run.true_value(ROOM) - without.true_value(ROOM);
    assert!(warmer > 0.5, "{warmer} K");
    assert_eq!(run.heater_power(), 2000.0);

    run.minutes_until(60, |run| run.heater_power() == 0.0);
    assert_near(run.true_value(ROOM), 22.0, 0.5);
    assert_near(run.measured("heater-1/room-temperature"), 22.0, 0.25);
    // It goes on by itself when the room has cooled, and not before.
    run.minutes_until(60, |run| run.heater_power() == 2000.0);
    assert_near(run.measured("heater-1/room-temperature"), 21.5, 0.25);

    // It holds the room there, and does not turn on and off all the time.
    let mut starts = 0;
    let mut was_on = true;
    for _ in 0..24 * 60 {
        run.run(MINUTE);
        assert_near(run.true_value(ROOM), 21.75, 0.8);
        let is_on = run.heater_power() > 0.0;
        starts += u32::from(is_on && !was_on);
        was_on = is_on;
    }
    assert!((24..=96).contains(&starts), "{starts} times in a day");
}

/// Over times when it is on, when it is off, and when it changes between them.
#[test]
fn the_heat_of_the_heater_adds_up() {
    let mut run = Run::new(&[heater(22.0)]);
    assert_balance(&mut run.clock, 5 * MINUTE);
    assert_eq!(run.heater_power(), 2000.0);
    assert_balance(&mut run.clock, 24 * HOUR);
    run.write("heater-1/on", OFF);
    assert_balance(&mut run.clock, HOUR);
    assert_eq!(run.heater_power(), 0.0);
    // Together with the air handling unit.
    run.write("heater-1/on", ON);
    run.write("ahu-1/auto", ON);
    assert_balance(&mut run.clock, 6 * HOUR);
}

#[test]
fn the_network_turns_the_heater_off_and_moves_its_setpoint() {
    let mut run = Run::new(&[heater(25.0)]);
    run.run(MINUTE);
    assert_eq!(run.heater_power(), 2000.0);
    run.write("heater-1/on", OFF);
    run.run(MINUTE);
    assert_eq!(run.heater_power(), 0.0);
    run.write("heater-1/on", ON);
    run.run(MINUTE);
    assert_eq!(run.heater_power(), 2000.0);
    run.write("heater-1/setpoint", Value::Number(15.0));
    run.run(MINUTE);
    assert_eq!(run.heater_power(), 0.0);
}

#[test]
fn a_heater_warms_only_the_room_it_stands_in() {
    let rooms = read_json(&repository().join("buildings/one-room/rooms.json"));
    let mut second = rooms["rooms"][0].clone();
    second["id"] = json!("room-2");
    let rooms = [second];
    let mut heater = heater(25.0);
    heater["room"] = json!("room-2");
    let mut without = Run::with(&rooms, &[]);
    let mut run = Run::with(&rooms, &[heater]);
    without.run(HOUR);
    run.run(HOUR);
    assert_eq!(run.true_value(ROOM), without.true_value(ROOM));
    let warm = run.true_value("heater-1/room-temperature");
    assert!(warm > run.true_value(ROOM) + 0.5, "{warm} °C");
}

// Broken equipment files.

/// Checks what is wrong with a type of the library after a change to its file.
#[track_caller]
fn assert_problem(id: &str, change: impl FnOnce(&mut Json), field: &str, message: &str) {
    let mut json = read_json(&repository().join(format!("equipment/{id}/equipment.json")));
    change(&mut json);
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join("changed");
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    let problems = load(&folder).expect_err("the file is broken");
    assert_eq!(problems[0].field, field, "{problems:#?}");
    assert!(problems[0].message.contains(message), "{problems:#?}");
}

#[test]
fn what_needs_a_room_is_refused_without_one() {
    let without = |json: &mut Json| json["needs_room"] = json!(false);
    let message = "\"needs_room\" must be true";
    assert_problem("room-unit", without, "sensors[0].measures", message);
    assert_problem("electric-heater", without, "body[0].type", message);
}

#[test]
fn a_power_sensor_without_a_heater_is_refused() {
    let field = "sensors[0].measures.power.part";
    assert_problem(
        "electric-heater",
        |json| json["sensors"][0]["measures"]["power"]["part"] = json!("fan"),
        field,
        "there is no part with the id \"fan\"",
    );
    assert_problem(
        "ahu",
        |json| {
            json["sensors"][0]["measures"] = json!({ "power": { "part": "coil" } });
            json["sensors"][0]["range"]["unit"] = json!("kW");
        },
        field,
        "\"coil\" is not a fan, an electric heater",
    );
}

#[test]
fn defaults_that_no_building_could_have_are_refused() {
    assert_problem(
        "electric-heater",
        |json| json["defaults"]["sizes"]["power"]["value"] = json!(7),
        "defaults.sizes.power.value",
        "7 kW is outside the range 0.5 to 6 kW",
    );
    assert_problem(
        "electric-heater",
        |json| json["defaults"]["settings"]["colour"] = json!({ "value": 1 }),
        "defaults.settings.colour",
        "Known: setpoint",
    );
}
