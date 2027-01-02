//! The entrance and the ventilation of a store: the outdoor air that customers let in, where its
//! moisture goes, how cool the aisle by the cabinets is, and that air, water and heat add up.
//!
//! The doors and the air curtain alone stand in `buildings/radiator-room`, where people come and go
//! as the test says. The rest is the supermarket template, from its saved moments and without its
//! BMS. Its hours are changed to the whole day there, so that a test need not wait for the morning.
//!
//! The runs of a whole day are `#[ignore]`d. To run them too:
//!
//! ```text
//! cargo test -p bsim-core --release --test entrance -- --include-ignored --nocapture
//! ```

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::commands::Edit;
use bsim_core::model::connection::{End, Medium};
use bsim_core::model::file;
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id};
use bsim_core::physics::network::BranchId;
use bsim_core::points::PointId;
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// kg/m³ of air, which the engine reckons with.
const AIR_DENSITY: f64 = 1.2;

/// How much of the outdoor air the air curtain holds back while its fan runs at full speed, in %.
/// It is that of the linked design (`js/store-sim.js`). The ASHRAE Handbook, HVAC Systems and
/// Equipment, gives 60 to 80%: read as a quotation, not in the book itself.
const CURTAIN_HOLDS: f64 = 62.0;
/// How far the mean of an hour may be from that, in points. The fan needs 10 s to get to full
/// speed when the doors open after a pause.
const CURTAIN_MARGIN: f64 = 3.0;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn load(folder: &Path) -> Building {
    file::load(folder, &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    #[track_caller]
    fn change(&mut self, command: Command) {
        let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
        self.run(STEP);
    }

    #[track_caller]
    fn write(&mut self, to: &str, value: Value) {
        self.change(Command::Write {
            who: bsim_core::points::Sender::You,
            point: point(to),
            value,
        });
    }

    #[track_caller]
    fn set(&mut self, physical: &str, value: f64) {
        self.change(Command::ChangePhysically {
            point: point(physical),
            value: Value::Number(value),
        });
    }

    fn now(&self) -> &Simulation {
        self.clock.simulated()
    }

    #[track_caller]
    fn room(&self, id: &str) -> f64 {
        let mut rooms = self.now().rooms();
        let room = rooms.find(|it| it.id.as_str() == id);
        room.expect("the room").temperature
    }

    /// Runs for `time` and gives the mean of `look` over all steps.
    fn mean<const N: usize>(
        &mut self,
        time: Duration,
        look: impl Fn(&Self) -> [f64; N],
    ) -> [f64; N] {
        let steps = steps_in(time);
        let mut sum = [0.0; N];
        for _ in 0..steps {
            self.run(STEP);
            for (sum, now) in sum.iter_mut().zip(look(self)) {
                *sum += now;
            }
        }
        sum.map(|it| it / steps as f64)
    }
}

// The doors and the air curtain alone.

/// The entrance in a room with heating water, at −10 °C. `people` in the room use it, and each of
/// them passes the doors four times an hour.
fn entrance(people: f64) -> Run {
    let building = load(&repository().join("buildings/radiator-room"));
    let clock = Simulation::start(building);
    clock.control().set_mode(Mode::Batch);
    let mut run = Run { clock };
    let equipment = json!({
        "id": "entrance-1", "name": "Entrance", "type": "entrance", "room": "room-1",
        "position": { "x_m": 2, "y_m": 7.6, "z_m": 2.4 },
    });
    run.change(Command::Edit(Edit::Add {
        equipment: serde_json::from_value(equipment).expect("equipment"),
        connections: vec![],
    }));
    let to = |port: &str| End {
        id: id("heat-source-1"),
        port: id(port),
    };
    run.change(Command::Edit(Edit::ConnectTo {
        equipment: id("entrance-1"),
        ends: BTreeMap::from([
            (id("heating-supply"), to("supply")),
            (id("heating-return"), to("return")),
        ]),
    }));
    // The air curtain needs more water than the radiator there.
    run.change(Command::Edit(Edit::ChangeSetting {
        equipment: id("heat-source-1"),
        setting: id("pressure"),
        value: Value::Number(60.0),
    }));
    run.set("room-1/people", people);
    run
}

/// The outdoor air that came in over an hour, in l/s, and how many people passed the doors.
fn outdoor_air(run: &mut Run) -> (f64, f64) {
    let passed = |run: &Run| run.now().entrances().next().expect("the entrance").passed;
    let before = passed(run);
    let [flow] = run.mean(HOUR, |it| {
        let entrance = it.now().entrances().next();
        [entrance.expect("the entrance").air_flow]
    });
    (flow / AIR_DENSITY * 1000.0, passed(run) - before)
}

/// Criterion: more customers per hour bring in more outdoor air.
///
/// People who come by chance share some of the openings, so twice as many bring less than twice as
/// much. The doors are open for `1 − e^(−n·8 s)` of the time, when `n` people pass in each second.
#[test]
fn more_customers_bring_in_more_outdoor_air() {
    let mut last = (0.0, 0.0);
    for people in [0.0, 12.0, 25.0, 50.0, 100.0] {
        let mut run = entrance(people);
        run.write("entrance-1/on", Value::Switch(false));
        run.run(10 * MINUTE);
        let (air, passed) = outdoor_air(&mut run);
        println!("{passed:.0} people pass in an hour: {air:.0} l/s of outdoor air");
        assert!((passed - 4.0 * people).abs() <= 0.05 * 4.0 * people + 1.0);
        if people == 0.0 {
            assert_eq!(air, 0.0, "nobody opens the doors");
        } else {
            assert!(air > 1.2 * last.0, "{air} l/s after {} l/s", last.0);
            let twice = last.1 > 0.0 && air / last.0 > passed / last.1;
            assert!(!twice, "{air} l/s is more than those people can bring");
        }
        last = (air, passed);
    }
}

/// The nozzle blows warm air while the room is no warmer than it should be, and unheated air when
/// it is. The controller settles although the doors open and shut all the time.
#[test]
fn the_air_curtain_is_warm_only_while_the_room_needs_heat() {
    let mut run = entrance(12.0);
    run.set("outdoor/temperature", 0.0);
    run.write("entrance-1/room-setpoint", Value::Number(26.0));
    run.run(HOUR);
    let air = |run: &Run| {
        let values = run.now().points().values(&point("entrance-1/curtain-air"));
        match values.and_then(|it| it.true_value) {
            Some(Value::Number(number)) => number,
            other => panic!("the air is {other:?}"),
        }
    };
    let mut lowest = f64::INFINITY;
    let mut highest = f64::NEG_INFINITY;
    for _ in 0..30 {
        run.run(MINUTE);
        lowest = lowest.min(air(&run));
        highest = highest.max(air(&run));
    }
    println!("the air curtain has {lowest:.1} to {highest:.1} °C");
    assert!(lowest > 28.0 && highest < 36.0, "{lowest} to {highest} °C");

    run.set("outdoor/temperature", 28.0);
    run.write("entrance-1/room-setpoint", Value::Number(15.0));
    run.run(20 * MINUTE);
    let warmer = air(&run) - run.room("room-1");
    println!("and {warmer:.1} K more than the room when that is too warm");
    assert!(warmer < 1.5, "{warmer} K");

    // At night it asks for no warm air, so that the BMS does not miss any.
    run.set("outdoor/temperature", 0.0);
    run.write("entrance-1/room-setpoint", Value::Number(26.0));
    run.write("entrance-1/on", Value::Switch(false));
    run.run(10 * MINUTE);
    let values = run.now().points().values(&point("entrance-1/air-setpoint"));
    let Some(Value::Number(asked)) = values.and_then(|it| it.measured) else {
        panic!("it says nothing: {values:?}");
    };
    assert!((asked - run.room("room-1")).abs() < 1.0, "{asked} °C");
}

#[test]
fn the_heat_of_the_entrance_adds_up() {
    let mut run = entrance(50.0);
    assert_balance(&mut run.clock, 6 * HOUR);
}

// The store.

const HALL: [&str; 3] = ["entrance", "shop-floor", "cold-aisle"];

/// The weather of a day, without any change from hour to hour.
#[derive(Clone, Copy)]
struct Day {
    season: &'static str,
    /// When the building and its weather begin. They belong to the saved moment of the season.
    start: &'static str,
    weather: &'static str,
}

const WINTER: Day = Day {
    season: "winter",
    start: "2026-01-12T00:00:00",
    weather: "2019-01-14",
};
const SUMMER: Day = Day {
    season: "summer",
    start: "2026-07-13T00:00:00",
    weather: "2019-07-15",
};

/// The supermarket from its saved moment, open all day and all night.
fn store(day: Day) -> Run {
    let from = repository().join("templates/supermarket");
    let to = TempDir::new().expect("a folder");
    let text = |name: &str| fs::read_to_string(from.join(name)).expect("a file");
    for name in [
        "building.json",
        "rooms.json",
        "equipment.json",
        "connections.json",
        "constructions.json",
    ] {
        let mut json: Json = serde_json::from_str(&text(name)).expect("JSON");
        match name {
            "building.json" => {
                json["start"] = day.start.into();
                json["weather"]["from"] = day.weather.into();
            }
            "rooms.json" => {
                for room in json["rooms"].as_array_mut().expect("rooms") {
                    let days = room.get_mut("in_use").and_then(Json::as_object_mut);
                    for hours in days.into_iter().flat_map(|it| it.values_mut()) {
                        *hours = json!({ "start": "00:00", "end": "24:00" });
                    }
                }
            }
            _ => {}
        }
        fs::write(to.path().join(name), json.to_string()).expect("a file");
    }
    let moment = from.join(format!("moments/{}.json", day.season));
    let moment = SavedMoment::load(&moment).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let clock = Simulation::start_from(load(to.path()), &moment).expect("its own moment");
    clock.control().set_mode(Mode::Batch);
    Run { clock }
}

/// All water that has settled on the coils of the cabinets so far, in kg: what is there as frost,
/// and what has run off as it melted.
fn settled_in_cabinets(run: &Run) -> f64 {
    let simulation = run.now();
    let cabinets: Vec<_> = simulation.cases().map(|it| &it.id.equipment).collect();
    let coils = simulation.coils();
    let coils = coils.filter(|it| cabinets.contains(&&it.id.equipment));
    coils.map(|it| it.frost + it.drained).sum()
}

/// What settles in the cabinets in `time`, in kg/h, after an hour in which the store gets used to
/// being open.
fn frost_in(day: Day, time: Duration) -> f64 {
    let mut run = store(day);
    run.run(HOUR);
    let before = settled_in_cabinets(&run);
    run.run(time);
    let hours = time.as_secs_f64() / 3600.0;
    let frost = (settled_in_cabinets(&run) - before) / hours;
    println!(
        "{}: {frost:.2} kg of frost an hour in the cabinets",
        day.season
    );
    frost
}

/// Criterion: a humid summer day gives more frost in the cabinets than a dry winter day. Here it is
/// an hour of each.
#[test]
fn a_humid_summer_gives_more_frost_than_a_dry_winter() {
    let [winter, summer] = at_once([WINTER, SUMMER], |day| frost_in(day, HOUR));
    assert!(summer > 2.0 * winter, "{summer} and {winter} kg/h");
}

/// Criterion: the air curtain reduces the outdoor air by [`CURTAIN_HOLDS`], within
/// [`CURTAIN_MARGIN`]. This is in the store, which is as warm without the curtain for that long.
#[test]
fn the_air_curtain_holds_back_most_of_the_outdoor_air() {
    let [without, with] = at_once([false, true], |has_curtain| {
        let mut run = store(WINTER);
        run.write("entrance-1/on", Value::Switch(has_curtain));
        run.run(10 * MINUTE);
        let (air, passed) = outdoor_air(&mut run);
        println!(
            "{passed:.0} people pass in an hour: {air:.0} l/s, with the curtain: {has_curtain}"
        );
        air
    });
    let held = (1.0 - with / without) * 100.0;
    println!("the air curtain holds back {held:.1}%");
    assert!((held - CURTAIN_HOLDS).abs() <= CURTAIN_MARGIN, "{held}%");
}

/// The same for a whole day of each, with its weather.
#[test]
#[ignore = "it takes minutes: two days of the whole store"]
fn a_humid_summer_day_gives_more_frost_than_a_dry_winter_day() {
    let [winter, summer] = at_once([WINTER, SUMMER], |day| frost_in(day, 24 * HOUR));
    assert!(summer > 2.0 * winter, "{summer} and {winter} kg/h");
}

/// How much cooler the cold aisle is than the rest of the floor, in K, on average over `time`.
fn aisle_is_cooler(run: &mut Run, time: Duration) -> f64 {
    let areas = [432.0, 1111.35];
    let [entrance, floor, aisle] = run.mean(time, |it| HALL.map(|room| it.room(room)));
    let rest = (areas[0] * entrance + areas[1] * floor) / (areas[0] + areas[1]);
    println!(
        "entrance {entrance:.1} °C, shop floor {floor:.1} °C, cold aisle {aisle:.1} °C: {:.1} K cooler",
        rest - aisle
    );
    rest - aisle
}

/// Runs the same for two cases, each on a processor of its own.
fn at_once<T: Copy + Send, R: Send>(cases: [T; 2], run: impl Fn(T) -> R + Sync) -> [R; 2] {
    std::thread::scope(|scope| {
        let run = &run;
        let runs = cases.map(|it| scope.spawn(move || run(it)));
        runs.map(|it| it.join().expect("the run"))
    })
}

/// Opens all doors of the cabinets in the aisle, as a hand would.
fn hold_cabinets_open(run: &mut Run) {
    let cabinets = run.now().building().equipment().iter();
    let cabinets = cabinets.filter(|it| it.type_id.as_str() == "chilled-cabinet");
    let cabinets: Vec<_> = cabinets.map(|it| it.id.clone()).collect();
    for equipment in cabinets {
        run.change(Command::Edit(Edit::ChangeSetting {
            equipment,
            setting: id("doors-held-open"),
            value: Value::Switch(true),
        }));
    }
}

/// Criterion: the aisle by the cabinets is cooler than the rest of the floor.
///
/// Nobody has published it for a store like this one, with doors on most of its cabinets. For
/// aisles with open cabinets there are two sources, both read as quotations:
///
/// - Lindberg (2009, Chalmers University of Technology and SP) measured 8 to 18 °C in front of open
///   display cabinets in Swedish stores. In a store of 20 °C that is at least [`OPEN_LEAST`] cooler.
/// - A survey of British stores (Aerofoil Energy, in an interview by Aircell, 2023) found the
///   coldest aisle [`OPEN_MOST`] below its store.
///
/// So the aisle is compared with all doors of its cabinets open: it must then be that much cooler.
/// It is at the lower end, because those values are from right before the cabinets, and the aisle
/// here is all the air up to the ceiling. As the template has it, with the doors shut, it must be
/// cooler too, but less.
#[test]
fn the_aisle_by_the_cabinets_is_cooler_than_the_rest_of_the_floor() {
    let [with_doors, open] = at_once([false, true], |is_open| {
        let mut run = store(WINTER);
        if is_open {
            hold_cabinets_open(&mut run);
        }
        run.run(2 * HOUR);
        aisle_is_cooler(&mut run, HOUR / 2)
    });
    println!("{with_doors:.1} K cooler with doors, {open:.1} K with all of them open");
    assert!(with_doors > 0.5 && with_doors < open, "{with_doors} K");
    assert!((OPEN_LEAST..=OPEN_MOST).contains(&open), "{open} K");
}

/// How much cooler an aisle with open cabinets is, in K: see the test above.
const OPEN_LEAST: f64 = 2.0;
const OPEN_MOST: f64 = 6.5;

/// Compares the heat for the ventilation on very cold hours with the 45 to 80 kW that were measured in
/// the store of the spec (section 4). The air handling unit and the air curtain count together.
///
/// It is less here. `templates/supermarket/README.md` says why, and has these numbers.
#[test]
#[ignore = "it only compares, and the numbers are in the README of the template"]
fn ventilation_heating_on_very_cold_hours() {
    const COLDEST: f64 = -13.3;
    let heat = |run: &Run, equipment: &str| -> f64 {
        let coil = |it: &BranchId| matches!(it, BranchId::Inside { equipment: its, part, .. } if its.as_str() == equipment && part.as_str() == "coil");
        let water = run.now().water_passing();
        let coils = water.filter(|(branch, _)| coil(branch));
        coils
            .map(|(_, it)| it.flow * 4184.0 * (it.start - it.end) / 1000.0)
            .sum()
    };
    let all = at_once([false, true], |is_full| {
        let mut run = store(WINTER);
        run.set("outdoor/temperature", COLDEST);
        if is_full {
            // Each room asks for all the air that it can get.
            for damper in 1..=5 {
                let setpoint = format!("supply-damper-{damper}/cooling-setpoint");
                run.write(&setpoint, Value::Number(15.0));
            }
        }
        run.run(HOUR);
        let [unit, curtain, flow] = run.mean(HOUR / 2, |it| {
            let air = it.now().outdoor_exchange().air_in;
            [heat(it, "ahu-1"), heat(it, "entrance-1"), air]
        });
        let what = if is_full {
            "all the air"
        } else {
            "the usual air"
        };
        println!(
            "{COLDEST} °C, {what}: {unit:.1} kW in the unit and {curtain:.1} in the air curtain, for \
             {flow:.1} kg/s of outdoor air"
        );
        unit + curtain
    });
    println!(
        "measured: 45 to 80 kW, and here {:.0} to {:.0}",
        all[0], all[1]
    );
    assert!(all[0] > 5.0 && all[0] < all[1] && all[1] < 80.0, "{all:?}");
}

// The balance of the store.

/// Of the air that passes, as a share. Mass is conserved by the solver, up to rounding.
const AIR_TOLERANCE: f64 = 1e-6;
/// Of the water that passes, as a share. The air in a duct has what its room had a step before, which
/// is all that is missing.
const WATER_TOLERANCE: f64 = 0.001;

/// Criterion: the heat holds within 0.5%, also in each part.
#[test]
fn the_heat_of_the_store_adds_up() {
    let mut run = store(WINTER);
    assert_balance(&mut run.clock, HOUR);
}

/// Criterion: as much air enters each room as leaves it, within [`AIR_TOLERANCE`], and the store as a
/// whole.
#[test]
fn the_air_of_the_store_adds_up() {
    let mut run = store(WINTER);
    run.run(10 * MINUTE);
    let simulation = run.now();
    let ducts = simulation.building().connections().iter();
    let ducts = ducts.filter(|it| it.medium == Medium::Air);
    let ends: BTreeMap<_, _> = ducts.map(|it| (&it.id, (&it.from.id, &it.to.id))).collect();
    let mut rooms: BTreeMap<&Id, (f64, f64)> = BTreeMap::new();
    let mut pass = |from, to, flow: f64| {
        let (from, to) = if flow < 0.0 { (to, from) } else { (from, to) };
        rooms.entry(from).or_default().1 += flow.abs();
        rooms.entry(to).or_default().0 += flow.abs();
    };
    for (branch, passing) in simulation.air_passing() {
        match branch {
            BranchId::Connection(duct) => {
                let (from, to) = ends[duct];
                pass(from, to, passing.flow);
            }
            // The ducts of cloth end in the rooms themselves.
            BranchId::Inside {
                equipment, part, ..
            } if part.as_str() == "cloth" => {
                let mut all = simulation.building().equipment().iter();
                let duct = all.find(|it| it.id == *equipment).expect("the duct");
                pass(equipment, duct.room.as_ref().expect("a room"), passing.flow);
            }
            _ => {}
        }
    }
    for opening in simulation.openings() {
        let [from, to] = opening.rooms;
        pass(from, to, opening.through);
    }
    for room in [
        "entrance",
        "shop-floor",
        "cold-aisle",
        "bakery",
        "staff-room",
    ] {
        let (enters, leaves) = rooms[&id(room)];
        println!("{room}: {enters:.3} kg/s in, {leaves:.3} out");
        assert!(enters > 0.01, "{room} gets no air");
        assert!((enters - leaves).abs() <= AIR_TOLERANCE * enters, "{room}");
    }
    // What the unit brings in, and the customers if the doors are open now, and what leaves.
    let exchange = simulation.outdoor_exchange();
    assert!(exchange.air_in > 2.0, "{exchange:?}");
    let missing = (exchange.air_in - exchange.air_out).abs();
    assert!(missing <= AIR_TOLERANCE * exchange.air_in, "{exchange:?}");
}

/// Criterion: the water that the air brings, and that people give off, leaves with the air, runs off
/// the coils, or is still there, within [`WATER_TOLERANCE`].
#[test]
fn the_water_of_the_store_adds_up() {
    let [winter, summer] = at_once([WINTER, SUMMER], |day| {
        let mut run = store(day);
        run.run(STEP);
        let before = run.now().water();
        let time = HOUR;
        let seconds = time.as_secs_f64();
        let flows = run.mean(time, |it| {
            let now = it.now().outdoor_exchange();
            [
                now.water_in,
                now.water_given_off,
                now.water_out,
                now.water_drained,
            ]
        });
        let [brought, given_off, taken, drained] = flows.map(|it| it * seconds);
        let stored = run.now().water() - before;
        let missing = brought + given_off - taken - drained - stored;
        println!(
            "{}: {brought:.1} kg with the outdoor air, {given_off:.1} from people and cleaning, \
             {taken:.1} left, {drained:.1} ran off, {stored:.1} stayed: {missing:.3} missing",
            day.season
        );
        missing.abs() / (brought + given_off)
    });
    assert!(winter.max(summer) <= WATER_TOLERANCE, "{winter}, {summer}");
}
