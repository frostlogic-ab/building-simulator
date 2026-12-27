//! The radiator, by itself and in `buildings/radiator-room`, where the room unit
//! moves its valve.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::values::Value;
use bsim_core::model::{Id, file};
use bsim_core::physics::balance::{Balanced, HeatReport};
use bsim_core::physics::media::{WATER_DENSITY, WATER_HEAT_CAPACITY, Water};
use bsim_core::physics::radiator::{ImpossibleRadiator, Radiator, RadiatorSize, mean_difference};
use bsim_core::points::{Access, Sender, Values};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const ROOM: &str = "room-unit-1/room-temperature";
const SETPOINT: &str = "room-unit-1/setpoint";
/// The position that the room unit asks for.
const ASKED: &str = "room-unit-1/radiator-valve";
/// The motor of the radiator.
const VALVE: &str = "radiator-1/heating-valve";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(path: &Path) -> Json {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

#[track_caller]
fn assert_near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected} ± {tolerance}"
    );
}

// The radiator by itself, in a room that always has the same temperature.

/// The radiator of the library with this power in W. The numbers come from its file.
fn size(power: f64) -> RadiatorSize {
    let file = read_json(&repository().join("equipment/radiator/equipment.json"));
    let parts = file["body"].as_array().expect("parts");
    let part = parts.iter().find(|it| it["type"] == "radiator");
    let sizes = &part.expect("a radiator")["sizes"];
    let value = |name: &str| {
        let value = sizes[name]["value"].as_f64();
        value.unwrap_or_else(|| panic!("no {name}"))
    };
    RadiatorSize {
        power,
        water_in: value("water-in"),
        water_out: value("water-out"),
        room: value("room"),
        exponent: value("exponent"),
        radiant_share: value("radiation") / 100.0,
        // From l/kW and kg/kW.
        water_content: value("water-content") / 1000.0 * WATER_DENSITY / 1000.0,
        metal_content: value("metal-content") / 1000.0,
    }
}

/// Lets water with this flow in kg/s pass until nothing changes. Returns the
/// radiator and the water that leaves.
fn settled(size: RadiatorSize, flow: f64, water_in: f64) -> (Radiator, Water) {
    let mut radiator = Radiator::new(size, size.room).expect("a possible radiator");
    let water = Water {
        flow,
        temperature: water_in,
    };
    let mut leaving = water;
    for _ in 0..steps_in(12 * HOUR) {
        leaving = radiator.step(water, size.room, size.room);
    }
    (radiator, leaving)
}

/// The card asks for 3%. The radiator is fitted to these temperatures, so it is
/// much closer.
#[test]
fn it_gives_its_rated_heat_at_55_45_in_a_room_of_20() {
    for power in [100.0, 750.0, 1500.0, 5000.0] {
        let size = size(power);
        assert_eq!(
            (size.water_in, size.water_out, size.room),
            (55.0, 45.0, 20.0)
        );
        // Power over the heat capacity of water and 10 K, by hand.
        let flow = power / (WATER_HEAT_CAPACITY * 10.0);
        let (radiator, leaving) = settled(size, flow, 55.0);
        assert_near(radiator.heat_to_room().total(), power, 0.001 * power);
        assert_near(leaving.temperature, 45.0, 0.01);
    }
}

/// The usual rule: the heat follows the logarithmic mean of the temperature
/// differences to the power 1.3 (EN 442).
///
/// Tolerances: 1.5% at the full flow, and 4% at half the flow. The rule is itself an
/// approximation there, because the water cools more on its way.
#[test]
fn the_heat_at_part_load_follows_the_radiator_exponent() {
    let size = size(1500.0);
    assert_eq!(size.exponent, 1.3);
    let rated = mean_difference(55.0, 45.0, 20.0);
    assert_near(rated, 29.72, 0.01);
    for (share, tolerance) in [(1.0, 0.015), (0.5, 0.04)] {
        let mut last = 0.0;
        for water_in in [25.0, 30.0, 35.0, 45.0, 55.0, 65.0, 75.0] {
            let (radiator, leaving) = settled(size, share * size.water_flow(), water_in);
            let heat = radiator.heat_to_room().total();
            let difference = mean_difference(water_in, leaving.temperature, 20.0);
            let expected = 1500.0 * (difference / rated).powf(1.3);
            assert_near(heat, expected, tolerance * expected);
            assert!(heat > last, "{heat} W at {water_in} °C");
            last = heat;
        }
    }
}

/// Half the flow gives far more than half the heat, as in every radiator.
#[test]
fn less_water_leaves_cooler_and_still_gives_much_of_the_heat() {
    let size = size(1500.0);
    let (radiator, leaving) = settled(size, 0.5 * size.water_flow(), 55.0);
    let share = radiator.heat_to_room().total() / 1500.0;
    assert!((0.75..0.90).contains(&share), "{share}");
    assert!(leaving.temperature < 40.0, "{} °C", leaving.temperature);
}

#[test]
fn water_and_metal_grow_with_the_power() {
    let (small, large) = (size(750.0), size(1500.0));
    assert_near(large.heat_capacity(), 2.0 * small.heat_capacity(), 1e-6);
    // At 75/65 °C the difference is 49.8 K, so 1500 · (49.8 / 29.7)^1.3 W.
    assert_near(large.standard_power(), 2937.0, 5.0);
    assert_near(large.water_mass(), 3.5 * 2.937, 0.1);
    assert_near(large.metal_mass(), 20.0 * 2.937, 0.1);
}

#[test]
fn convection_follows_the_air_and_radiation_follows_the_surfaces() {
    let size = size(1500.0);
    let water = Water {
        flow: size.water_flow(),
        temperature: 55.0,
    };
    let heat = |air: f64, surfaces: f64| {
        let mut radiator = Radiator::new(size, 50.0).expect("a possible radiator");
        radiator.step(water, air, surfaces);
        radiator.heat_to_room()
    };
    let even = heat(20.0, 20.0);
    assert_near(even.radiant / even.total(), 0.3, 1e-9);
    let colder_walls = heat(20.0, 15.0);
    assert!(
        colder_walls.radiant > 1.1 * even.radiant,
        "{colder_walls:?}"
    );
    assert_near(colder_walls.convective, even.convective, 0.1);
    let colder_air = heat(15.0, 20.0);
    assert!(
        colder_air.convective > 1.1 * even.convective,
        "{colder_air:?}"
    );
    assert_near(colder_air.radiant, even.radiant, 0.1);
}

/// The time constant is the heat capacity over the heat for each kelvin: 70 kJ/K
/// over 1500 W / 29.7 K, which is 23 minutes.
///
/// The heat falls faster than the temperature because of the exponent `n`, so what
/// is left after the time `t` is `(1 + (n − 1) · t / τ)^(−1 / (n − 1))`. That is 42%
/// after one time constant, where a plain exponential has 37%. The tolerance is one
/// percentage point.
#[test]
fn after_the_water_stops_it_cools_with_a_time_constant_of_23_minutes() {
    let size = size(1500.0);
    let time_constant = size.heat_capacity() * mean_difference(55.0, 45.0, 20.0) / size.power;
    assert_near(time_constant / 60.0, 23.0, 0.5);

    let (mut radiator, _) = settled(size, size.water_flow(), 55.0);
    let still = Water {
        flow: 0.0,
        temperature: 55.0,
    };
    let at_first = radiator.temperature() - 20.0;
    for minute in 1..=120_u32 {
        for _ in 0..steps_in(MINUTE) {
            radiator.step(still, 20.0, 20.0);
        }
        let left = (radiator.temperature() - 20.0) / at_first;
        let passed = f64::from(minute) * 60.0 / time_constant;
        let expected = (1.0 + 0.3 * passed).powf(-1.0 / 0.3);
        assert_near(left, expected, 0.01);
        if minute == 23 {
            assert_near(left, 0.42, 0.01);
        }
    }
}

#[test]
fn a_radiator_that_cannot_exist_is_refused() {
    let good = size(1500.0);
    let wrong = [
        RadiatorSize { power: 0.0, ..good },
        RadiatorSize {
            water_out: 55.0,
            ..good
        },
        RadiatorSize { room: 45.0, ..good },
        RadiatorSize {
            radiant_share: 1.1,
            ..good
        },
        RadiatorSize {
            water_content: f64::NAN,
            ..good
        },
    ];
    for size in wrong {
        let outcome = Radiator::new(size, 20.0).map(|_| ());
        assert_eq!(outcome, Err(ImpossibleRadiator), "{size:?}");
    }
}

// In a building.

/// The files of `radiator-room`, for a test to change.
struct Files {
    rooms: Json,
    equipment: Json,
    connections: Json,
}

impl Files {
    fn new() -> Self {
        let from = repository().join("buildings/radiator-room");
        let read = |name: &str| read_json(&from.join(format!("{name}.json")))[name].take();
        Self {
            rooms: read("rooms"),
            equipment: read("equipment"),
            connections: read("connections"),
        }
    }

    fn equipment(&mut self, id: &str) -> &mut Json {
        let mut all = self.equipment.as_array_mut().expect("a list").iter_mut();
        all.find(|it| it["id"] == id).expect("equipment")
    }

    fn remove(&mut self, id: &str) {
        let all = self.equipment.as_array_mut().expect("a list");
        all.retain(|it| it["id"] != id);
    }

    /// One more radiator like the first, on the same heating water.
    fn add_radiator(&mut self, id: &str, room: &str) {
        let mut radiator = self.equipment("radiator-1").clone();
        radiator["id"] = json!(id);
        radiator["room"] = json!(room);
        self.equipment.as_array_mut().unwrap().push(radiator);
        let connections = self.connections.as_array_mut().unwrap();
        connections.extend(pipes(id));
    }

    fn add_room(&mut self, id: &str) {
        let mut room = self.rooms[0].clone();
        room["id"] = json!(id);
        self.rooms.as_array_mut().unwrap().push(room);
    }

    fn start(&self) -> Run {
        let from = repository().join("buildings/radiator-room");
        let folder = TempDir::new().expect("a temporary folder");
        for name in ["building.json", "constructions.json"] {
            fs::copy(from.join(name), folder.path().join(name)).expect("a copy");
        }
        for (name, list) in [
            ("rooms", &self.rooms),
            ("equipment", &self.equipment),
            ("connections", &self.connections),
        ] {
            let json = json!({ name: list });
            let path = folder.path().join(format!("{name}.json"));
            fs::write(path, json.to_string()).expect("a file");
        }
        let building = file::load(folder.path(), &library());
        let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        Run { clock }
    }
}

/// From the heating water to a radiator and back.
fn pipes(radiator: &str) -> [Json; 2] {
    let sizes = json!({
        "diameter": { "value": 16, "unit": "mm" },
        "length": { "value": 10, "unit": "m" },
    });
    [
        json!({
            "id": format!("{radiator}-supply"),
            "medium": "water",
            "from": { "id": "heat-source-1", "port": "supply" },
            "to": { "id": radiator, "port": "heating-supply" },
            "sizes": sizes,
        }),
        json!({
            "id": format!("{radiator}-return"),
            "medium": "water",
            "from": { "id": radiator, "port": "heating-return" },
            "to": { "id": "heat-source-1", "port": "return" },
            "sizes": sizes,
        }),
    ]
}

/// The building at work, at −10 °C outdoors. The room starts at 21 °C, and the
/// radiator starts cold with its valve shut.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn new() -> Self {
        Files::new().start()
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// Applies a command, and takes one step.
    fn change(&mut self, command: Command) {
        let text = format!("{command:?}");
        let answer = Box::new(move |outcome| assert_eq!(outcome, Ok(()), "{text}"));
        self.clock.control().send(Request::Change(command, answer));
        self.run(STEP);
    }

    fn write(&mut self, point: &str, value: f64) {
        self.change(Command::Write {
            who: Sender::Bms,
            point: id(point),
            value: Value::Number(value),
        });
    }

    fn set_hand(&mut self, point: &str, value: f64) {
        self.change(Command::SetHand {
            point: id(point),
            value: Value::Number(value),
        });
    }

    fn values(&self, point: &str) -> Values {
        let values = self.clock.simulated().points().values(&id(point));
        values.unwrap_or_else(|| panic!("no {point}"))
    }

    fn true_value(&self, point: &str) -> f64 {
        number(self.values(point).true_value)
    }

    fn measured(&self, point: &str) -> f64 {
        number(self.values(point).measured)
    }

    /// The heat from outside the building into the parts whose names start like this,
    /// in W.
    fn heat_into(&self, start: &str) -> f64 {
        let reports = self.clock.simulated().heat_reports();
        let parts = reports.iter().filter(|it| it.part().starts_with(start));
        let heat: Vec<_> = parts.map(HeatReport::from_outside).collect();
        assert!(!heat.is_empty(), "no {start}");
        heat.iter().sum()
    }

    /// How much the room cools in each of the next times of 10 minutes, in K.
    fn cooling<const N: usize>(&mut self) -> [f64; N] {
        std::array::from_fn(|_| {
            let before = self.true_value(ROOM);
            self.run(10 * MINUTE);
            before - self.true_value(ROOM)
        })
    }

    /// The points of a device that the network has this access to.
    fn offered(&self, device: &str, access: Access) -> BTreeSet<String> {
        let readings = self.clock.simulated().points().readings();
        let readings = readings.iter();
        let readings = readings.filter(|(id, it)| id.as_str() == device && it.access == access);
        readings.map(|(_, it)| it.spec.id.to_string()).collect()
    }
}

fn id<T: std::str::FromStr<Err: std::fmt::Debug>>(text: &str) -> T {
    text.parse().expect("a valid id")
}

fn name(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

#[track_caller]
fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is not a number"),
    }
}

/// The room unit measures 0.1 °C too much, so the room settles 0.1 °C below the
/// setpoint. In the first three hours the cold radiator has to warm up first, and
/// the room is a little cooler for a while.
#[test]
fn the_room_unit_holds_the_room_within_half_a_degree_at_10_below_zero() {
    let mut run = Run::new();
    assert_eq!(run.true_value("outdoor/temperature"), -10.0);
    let mut coldest: f64 = 21.0;
    for _ in 0..3 * 60 {
        run.run(MINUTE);
        coldest = coldest.min(run.true_value(ROOM));
    }
    assert!(coldest > 20.0, "{coldest} °C");
    for _ in 0..48 * 60 {
        run.run(MINUTE);
        assert_near(run.true_value(ROOM), 21.0, 0.5);
    }
    // Settled, with a valve that neither is at an end nor swings.
    for _ in 0..6 * 60 {
        run.run(MINUTE);
        assert_near(run.true_value(ROOM), 20.9, 0.05);
        assert_near(run.true_value(VALVE), 40.0, 10.0);
    }
}

/// Also with a radiator that is small or large for the room.
#[test]
fn the_room_follows_its_setpoint_and_the_weather() {
    for kilowatts in [0.75, 4.0] {
        let mut files = Files::new();
        files.equipment("radiator-1")["sizes"]["power"]["value"] = json!(kilowatts);
        let mut run = files.start();
        run.run(24 * HOUR);
        run.write(SETPOINT, 19.0);
        run.run(12 * HOUR);
        assert_near(run.true_value(ROOM), 19.0, 0.5);
        run.write(SETPOINT, 21.0);
        for _ in 0..12 * 60 {
            run.run(MINUTE);
            let room = run.true_value(ROOM);
            assert!(room < 21.5, "{room} °C with {kilowatts} kW");
        }
        assert_near(run.true_value(ROOM), 21.0, 0.5);
        run.change(Command::ChangePhysically {
            point: id("outdoor/temperature"),
            value: Value::Number(5.0),
        });
        for _ in 0..12 * 60 {
            run.run(MINUTE);
            assert_near(run.true_value(ROOM), 21.0, 0.5);
        }
    }
}

/// So much water passes that it hardly cools, so the whole radiator is at 55 °C.
#[test]
fn in_a_building_the_radiator_gives_what_its_size_says() {
    let mut files = Files::new();
    files.equipment("radiator-1")["sizes"]["power"]["value"] = json!(0.75);
    files.equipment("radiator-1")["sizes"]["valve-kvs"]["value"] = json!(4);
    files.equipment("heat-source-1")["settings"]["pressure"]["value"] = json!(80);
    let mut run = files.start();
    run.set_hand(VALVE, 100.0);
    run.run(24 * HOUR);
    let difference = 55.0 - run.true_value(ROOM);
    let expected = 750.0 * (difference / mean_difference(55.0, 45.0, 20.0)).powf(1.3);
    // What the source gives and the pipes do not lose.
    let heat = run.heat_into("heat-source-1") + run.heat_into("pipe ");
    assert_near(heat, expected, 0.03 * expected);
}

/// This is why the radiator holds water and metal.
#[test]
fn the_room_cools_slowly_at_first_when_the_heating_stops_and_then_faster() {
    let mut run = Run::new();
    run.run(24 * HOUR);
    run.set_hand(VALVE, 0.0);
    let [first, second, third] = run.cooling();
    assert!(first > 0.0, "{first} K");
    assert!(second > 1.3 * first, "{first} K, then {second} K");
    assert!(third > first, "{first} K, then {third} K");

    // An electric heater holds next to no heat, so there the room cools fastest at
    // first.
    let mut files = Files::new();
    files.remove("radiator-1");
    files.remove("heat-source-1");
    files.connections = json!([]);
    let heater = json!({
        "id": "heater-1",
        "name": "Heater",
        "type": "electric-heater",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 1, "z_m": 0 },
        "sizes": { "power": { "value": 0.6, "unit": "kW" } },
        "settings": { "setpoint": { "value": 30, "unit": "°C" } },
    });
    files.equipment.as_array_mut().unwrap().push(heater);
    let mut run = files.start();
    run.run(24 * HOUR);
    run.change(Command::Write {
        who: Sender::Bms,
        point: id("heater-1/on"),
        value: Value::Switch(false),
    });
    let [first, second] = run.cooling();
    assert!(first > second, "{first} K, then {second} K");
}

/// While it warms, at rest, after the water stops, and with a new size.
#[test]
fn the_heat_adds_up() {
    let mut run = Run::new();
    assert_balance(&mut run.clock, HOUR);
    assert_balance(&mut run.clock, 24 * HOUR);
    run.set_hand(VALVE, 0.0);
    assert_balance(&mut run.clock, 2 * HOUR);
    assert_eq!(run.true_value(VALVE), 0.0);
    run.change(Command::SetAuto { point: id(VALVE) });
    run.change(Command::Edit(Edit::Resize {
        equipment: name("radiator-1"),
        sizes: [(name("power"), Value::Number(3.0))].into(),
    }));
    assert_balance(&mut run.clock, 6 * HOUR);
}

// Who moves the valve.

#[test]
fn the_position_is_a_point_of_the_room_unit_after_the_first_ones() {
    let run = Run::new();
    let read = [
        "co2",
        "condensation-risk",
        "cooling-valve",
        "dew-point",
        "humidity",
        "radiator-valve",
        "room-temperature",
    ]
    .map(str::to_owned);
    assert_eq!(run.offered("room-unit-1", Access::Read), read.into());
    let write = ["cold-water-temperature", "cooling-setpoint", "setpoint"].map(str::to_owned);
    assert_eq!(run.offered("room-unit-1", Access::ReadWrite), write.into());
    // A new point must not move the addresses of the points before it.
    let unit = read_json(&repository().join("equipment/room-unit/equipment.json"));
    let points = unit["points"].as_array().expect("points");
    let points: Vec<_> = points
        .iter()
        .flat_map(|it| it.as_object().expect("a point").values())
        .map(|it| it["id"].as_str().expect("an id"))
        .collect();
    let expected = ["room-temperature", "setpoint", "radiator-valve", "co2"];
    assert_eq!(points[..4], expected);
}

#[test]
fn the_room_unit_opens_the_valve_in_a_cold_room_and_shuts_it_in_a_warm_one() {
    let mut run = Run::new();
    run.write(SETPOINT, 30.0);
    run.run(5 * MINUTE);
    assert_eq!(run.measured(ASKED), 100.0);
    assert_eq!(run.true_value(VALVE), 100.0);
    run.write(SETPOINT, 10.0);
    // The motor takes 3 minutes.
    run.run(MINUTE);
    assert_eq!(run.measured(ASKED), 0.0);
    assert_near(run.true_value(VALVE), 67.0, 6.0);
    run.run(3 * MINUTE);
    assert_eq!(run.true_value(VALVE), 0.0);
}

#[test]
fn it_moves_every_radiator_in_its_room_and_none_in_another() {
    let mut files = Files::new();
    files.add_room("room-2");
    files.add_radiator("radiator-2", "room-1");
    files.add_radiator("radiator-3", "room-2");
    let mut run = files.start();
    run.write(SETPOINT, 30.0);
    run.run(5 * MINUTE);
    assert_eq!(run.true_value(VALVE), 100.0);
    assert_eq!(run.true_value("radiator-2/heating-valve"), 100.0);
    assert_eq!(run.true_value("radiator-3/heating-valve"), 0.0);
}

#[test]
fn hand_wins_over_the_room_unit() {
    let mut run = Run::new();
    run.write(SETPOINT, 30.0);
    run.set_hand(VALVE, 20.0);
    run.run(5 * MINUTE);
    assert_eq!(run.true_value(VALVE), 20.0);
    // The room unit does not know. Its point is what it asks for.
    assert_eq!(run.measured(ASKED), 100.0);
    run.change(Command::SetAuto { point: id(VALVE) });
    run.run(5 * MINUTE);
    assert_eq!(run.true_value(VALVE), 100.0);
}

#[test]
fn without_a_room_unit_the_valve_shuts() {
    let mut run = Run::new();
    run.write(SETPOINT, 30.0);
    run.run(5 * MINUTE);
    assert_eq!(run.true_value(VALVE), 100.0);
    run.change(Command::Edit(Edit::Remove {
        equipment: name("room-unit-1"),
    }));
    run.run(5 * MINUTE);
    assert_eq!(run.true_value(VALVE), 0.0);
    // It follows again as soon as there is one.
    run.change(Command::Undo);
    run.run(5 * MINUTE);
    assert_eq!(run.true_value(VALVE), 100.0);
}

// In the library.

/// The defaults are enough to place one: only a name, a place and pipes are added.
#[test]
fn a_radiator_from_the_library_is_placed_while_the_building_runs() {
    let radiator = &library()["radiator"];
    assert!(radiator.placeable);
    let mut run = Run::new();
    run.run(HOUR);
    let equipment = json!({
        "id": "radiator-2",
        "name": "Radiator 2",
        "type": "radiator",
        "room": "room-1",
        "position": { "x_m": 2, "y_m": 0.1, "z_m": 0.15 },
        "sizes": radiator.defaults.sizes,
        "settings": radiator.defaults.settings,
    });
    let connections = pipes("radiator-2").map(|it| serde_json::from_value(it).expect("a pipe"));
    run.change(Command::Edit(Edit::Add {
        equipment: serde_json::from_value(equipment).expect("a radiator"),
        connections: connections.into(),
    }));
    let before = run.heat_into("heat-source-1");
    run.write(SETPOINT, 30.0);
    run.run(10 * MINUTE);
    assert_eq!(run.true_value("radiator-2/heating-valve"), 100.0);
    assert!(run.heat_into("heat-source-1") > before + 1000.0);
    assert_balance(&mut run.clock, HOUR);
}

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
    let found = problems
        .iter()
        .any(|it| it.field == field && it.message.contains(message));
    assert!(found, "{problems:#?}");
}

#[test]
fn a_placeable_type_must_have_all_its_defaults() {
    assert_problem(
        "radiator",
        |json| {
            let sizes = json["defaults"]["sizes"].as_object_mut().unwrap();
            sizes.remove("valve-kvs");
        },
        "defaults.sizes.valve-kvs",
        "\"placeable\" is true",
    );
}

#[test]
fn a_motor_that_follows_the_room_is_moved_by_nobody_else() {
    let follows = "actuators[0].by.motor.follows_room";
    assert_problem(
        "radiator",
        |json| json["needs_room"] = json!(false),
        follows,
        "\"needs_room\" must be true",
    );
    assert_problem(
        "radiator",
        |json| {
            json["points"] = json!([
                { "actuator": { "id": "heating-valve", "writable": true } }
            ]);
        },
        "points[0].actuator.id",
        "follows the room, so \"writable\" must be false",
    );
    // The supply air temperature moves this one.
    assert_problem(
        "ahu",
        |json| {
            json["needs_room"] = json!(true);
            json["actuators"][4]["by"]["motor"]["follows_room"] = json!("radiator-valve");
        },
        "controller.functions[2].writes.second",
        "\"heating-valve\" already follows the room",
    );
}

#[test]
fn a_radiator_that_cannot_exist_is_refused_in_a_file() {
    assert_problem(
        "radiator",
        |json| json["needs_room"] = json!(false),
        "body[1].type",
        "\"needs_room\" must be true",
    );
}
