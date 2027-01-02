//! Boreholes that cool the refrigerant of a plant further: the heat in the rock compared with a
//! published solution, and the supermarket with its option for them.
//!
//! One test runs the store for a day, which takes ten minutes. To see its numbers:
//!
//! ```text
//! cargo test -p bsim-core --release --test borehole -- --nocapture
//! ```

mod common;

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::commands::Edit;
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::template::{Chosen, Limits, Template};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::physics::borehole::{BoreholeSize, Boreholes, Field, Rock, step_response};
use bsim_core::physics::media::{WATER_HEAT_CAPACITY, Water};
use bsim_core::physics::refrigerant::{BranchId, Place};
use bsim_core::points::PointId;
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const OPTION: &str = "borehole-cooling";
/// What the option adds to the store.
const FIELD: &str = "bf-1";

// The rock. Criterion: within 5% of a published solution.

const TOLERANCE: f64 = 0.05;

/// The rock and the boreholes of the published numbers.
const ROCK: Rock = Rock {
    conductivity: 2.0,
    heat_capacity: 2e6,
    temperature: 10.0,
};

/// Fields with the same heat in each metre, after 0.1, 1 and 10 times `H² / 9a`.
///
/// Cimmino (2018), *pygfunction: an open-source toolbox for the evaluation of thermal response
/// factors for geothermal borehole fields*, eSim 2018. These are the values that version 2.2.2 of
/// it compares itself with, in `tests/gfunction_test.py`, for boreholes that begin 4 m below the
/// ground and are 150 mm wide. It also divides each borehole in pieces along its depth, which
/// this project does not.
const PUBLISHED: [(&str, Field, [f64; 3]); 3] = [
    (
        "one of 150 m",
        field(1, 1, 150.0),
        [5.618_557_89, 6.413_367_58, 6.669_336_82],
    ),
    (
        "one of 35 m",
        field(1, 1, 35.0),
        [4.182_767_33, 5.036_715_62, 5.343_697_72],
    ),
    (
        "two rows of five, 7.5 m apart",
        field(10, 2, 150.0),
        [11.278_318_04, 18.480_757_62, 21.006_692_37],
    ),
];

const fn field(count: usize, rows: usize, length: f64) -> Field {
    Field {
        count,
        rows,
        spacing: 7.5,
        length,
        top: 4.0,
        radius: 0.075,
    }
}

/// `H² / 9a`, the time after which a borehole of this length comes to rest, in s.
fn time_to_rest(length: f64) -> f64 {
    length * length / (9.0 * ROCK.conductivity / ROCK.heat_capacity)
}

#[test]
fn the_rock_gets_as_warm_as_in_the_published_solution() {
    for (name, field, published) in PUBLISHED {
        let times = [0.1, 1.0, 10.0].map(|it| it * time_to_rest(field.length));
        let found = step_response(&field, &ROCK, &times);
        for ((time, found), published) in times.iter().zip(found).zip(published) {
            let years = time / (365.0 * 86_400.0);
            let off = found / published - 1.0;
            println!(
                "{name}, {years:.1} years: {found:.3}, published {published:.3} ({:+.2}%)",
                off * 100.0
            );
            assert!(off.abs() < TOLERANCE, "{name} after {years} years");
        }
    }
}

/// The same when the boreholes run step by step, as in a building: water gives them the same
/// heat for five months.
#[test]
fn the_rock_gets_as_warm_when_water_warms_it_step_by_step() {
    /// W for each metre, and l/s.
    const HEAT: f64 = 30.0;
    const FLOW: f64 = 0.5;

    let (_, field, [published, ..]) = PUBLISHED[1];
    let mut boreholes = Boreholes::new(BoreholeSize {
        field,
        rock: ROCK,
        resistance: 0.1,
        water_mass: 60.0,
    });
    let warmer = HEAT * field.length / (FLOW * WATER_HEAT_CAPACITY);
    let mut returns = ROCK.temperature;
    let steps = 0.1 * time_to_rest(field.length) / STEP.as_secs_f64();
    for _ in 0..steps as u64 {
        returns = boreholes.step(Water {
            temperature: returns + warmer,
            flow: FLOW,
        });
    }
    let risen = boreholes.rock_temperature() - ROCK.temperature;
    let published = published * HEAT / (std::f64::consts::TAU * ROCK.conductivity);
    println!("after five months: {risen:.2} K, published {published:.2} K");
    assert!((risen / published - 1.0).abs() < TOLERANCE);
}

// The store.

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/supermarket")
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn template() -> Template {
    Template::load(&folder()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

/// A copy of the supermarket from its saved moment in summer, at work without its BMS.
struct Store {
    clock: Clock<Simulation>,
}

impl Store {
    fn new(has_boreholes: bool) -> Self {
        let to = TempDir::new().expect("a temporary folder");
        let options = BTreeMap::from([
            (id("season"), Chosen::Text("summer".to_owned())),
            (id(OPTION), Chosen::Switch(has_boreholes)),
        ]);
        let copied = template().copy(&to.path().join("store"), &options, &library());
        let copied = copied.unwrap_or_else(|wrong| panic!("{wrong}"));
        let building = file::load(&copied.folder, &library());
        let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let moment = SavedMoment::load(&copied.moment.expect("each season has one"));
        let moment = moment.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        Self::start(building, &moment)
    }

    fn start(building: Building, moment: &SavedMoment) -> Self {
        let clock = Simulation::start_from(building, moment).expect("its own moment");
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    /// The same store, started again from a saved moment of now.
    fn started_again(&self) -> Self {
        let now = self.clock.control().status().now;
        let moment = self.now().save_moment(now);
        Self::start(Building::clone(self.now().building()), &moment)
    }

    fn now(&self) -> &Simulation {
        self.clock.simulated()
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// Holds the air outside at this temperature in °C.
    fn set_outdoors(&mut self, temperature: f64) {
        self.change(Command::ChangePhysically {
            point: point("outdoor/temperature"),
            value: Value::Number(temperature),
        });
    }

    #[track_caller]
    fn change(&mut self, command: Command) {
        let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
        self.run(STEP);
    }

    #[track_caller]
    fn number(&self, at: &str) -> f64 {
        let values = self.now().points().values(&point(at));
        match values.and_then(|it| it.measured.or(it.commanded)) {
            Some(Value::Number(number)) => number,
            Some(Value::Switch(is_on)) => f64::from(u8::from(is_on)),
            None => panic!("there is no value of {at}"),
        }
    }

    /// The true temperature of the rock at the boreholes, in °C.
    fn rock(&self) -> f64 {
        let at = point(&format!("{FIELD}/rock-temperature"));
        let values = self.now().points().values(&at).expect("a sensor");
        match values.true_value {
            Some(Value::Number(number)) => number,
            other => panic!("the rock is {other:?}"),
        }
    }

    /// The electricity of everything that belongs to the plant, in kW: compressors, fans, the
    /// pump for the boreholes, and all controllers.
    fn electricity(&self) -> f64 {
        let cables = ["cr-1-cable", "gc-1-cable", "bf-1-cable"];
        let passing = self.now().electricity_passing();
        let these = passing.filter(|(part, _)| cables.contains(&part.to_string().as_str()));
        these.map(|(_, it)| it.power / 1000.0).sum()
    }

    /// The heat that the refrigerant takes up in the cabinets and the cold rooms, in kW.
    fn cooling(&self) -> f64 {
        let circuits = self.now().refrigerant_circuits().iter();
        let plant = circuits.max_by_key(|it| it.branches().len());
        let plant = plant.expect("the plant");
        let coils = plant.branches().iter().filter(|it| match &it.id {
            BranchId::Inside { equipment, .. } => {
                !["cr-1", "gc-1", FIELD].contains(&equipment.as_str())
            }
            BranchId::Connection(_) | BranchId::Opening { .. } => false,
        });
        let heat = coils.map(|it| {
            let enthalpy = |end: &_| {
                let place = Place::Between(Clone::clone(end));
                plant.state(&place).expect("a place").enthalpy
            };
            let flow = plant.flow(&it.id).expect("a flow");
            flow * (enthalpy(&it.to) - enthalpy(&it.from))
        });
        heat.sum::<f64>() / 1000.0
    }
}

/// What the plant did in a while, in kWh.
#[derive(Clone, Copy, Debug, Default)]
struct Used {
    electricity: f64,
    cooling: f64,
}

/// Criteria: on a warm day the plant uses less electricity at the same cooling. The rock changes
/// slowly, and is as warm again after a start from a saved moment.
#[test]
fn on_a_warm_day_the_plant_uses_less_electricity_at_the_same_cooling() {
    /// The air outside, in °C.
    const WARM: f64 = 28.0;
    /// How far the cooling may differ. The valves do not open at the same moments in both.
    const SAME: f64 = 0.02;

    let run = |has_boreholes: bool| {
        move || {
            let mut store = Store::new(has_boreholes);
            store.set_outdoors(WARM);
            store.run(HOUR);
            let mut used = Used::default();
            for _ in 0..HOUR.as_secs() / 10 {
                store.run(MINUTE / 6);
                used.electricity += store.electricity() / 360.0;
                used.cooling += store.cooling() / 360.0;
            }
            (store, used)
        }
    };
    let (without, with) = (thread::spawn(run(false)), thread::spawn(run(true)));
    let (_, without) = without.join().expect("a store without boreholes");
    let (mut store, with) = with.join().expect("a store with boreholes");
    println!("without boreholes {without:.1?}, and with them {with:.1?}");
    println!(
        "{:.1}% less electricity, {:+.1}% cooling",
        (1.0 - with.electricity / without.electricity) * 100.0,
        (with.cooling / without.cooling - 1.0) * 100.0
    );
    assert!(without.cooling > 20.0, "{without:?}");
    assert!((with.cooling / without.cooling - 1.0).abs() < SAME);
    assert!(with.electricity < 0.95 * without.electricity);

    // The refrigerant gave its heat to the rock, and every part of that adds up.
    assert!(store.number(&format!("{FIELD}/heat")) > 5.0);
    let first = store.rock();
    assert_balance(&mut store.clock, 2 * MINUTE);

    let mut again = store.started_again();
    assert_eq!(again.rock(), store.rock());
    for _ in 0..5 {
        for it in [&mut store, &mut again] {
            it.run(MINUTE);
        }
        assert_eq!(again.rock(), store.rock());
    }
    let last = store.rock();
    println!("the rock went from {first:.3} to {last:.3} °C in 7 minutes");
    let undisturbed = ROCK_OF_THE_STORE;
    assert!(
        last > undisturbed + 0.1,
        "the rock remembers the first hour"
    );
    assert!((last - first).abs() < 0.1, "the rock changes slowly");
}

/// A pump that moves brine through rock that is warmer than the refrigerant only costs money.
#[test]
fn the_pump_rests_while_the_rock_cannot_help() {
    let mut store = Store::new(true);
    let mut cools_with = |rock: f64| {
        store.change(Command::Edit(Edit::Resize {
            equipment: id(FIELD),
            sizes: BTreeMap::from([(id("rock-temperature"), Value::Number(rock))]),
        }));
        // For at least five minutes it goes on with what it does.
        store.run(8 * MINUTE);
        let is_cooling = store.number(&format!("{FIELD}/cooling")) == 1.0;
        let flow = store.number(&format!("{FIELD}/brine-flow"));
        let refrigerant = store.number(&format!("{FIELD}/refrigerant-in"));
        println!("rock at {rock} °C, refrigerant at {refrigerant} °C: {flow} l/s");
        assert_eq!(is_cooling, flow > 1.0);
        is_cooling
    };
    assert!(cools_with(ROCK_OF_THE_STORE));
    assert!(!cools_with(25.0));
    assert!(cools_with(ROCK_OF_THE_STORE));
}

/// Far from the boreholes, in °C: `rock-temperature` in the option.
const ROCK_OF_THE_STORE: f64 = 8.5;

/// How warm something was at most, and how cold.
#[derive(Clone, Copy, Debug)]
struct Range {
    least: f64,
    most: f64,
}

impl Range {
    const NOTHING: Self = Self {
        least: f64::INFINITY,
        most: f64::NEG_INFINITY,
    };

    fn look(&mut self, value: f64) {
        self.least = self.least.min(value);
        self.most = self.most.max(value);
    }
}

/// Criteria: a copy with the option on stays within its limits for a day, rooms and goods alike,
/// and the rock changes slowly.
///
/// `cargo test` runs this file as a part of `whole_office.rs`, and leaves this test out there: it
/// takes as long as all others together. `--test borehole` runs it, and so does
/// `node scripts/check.mjs templates`.
#[test]
fn a_store_with_boreholes_stays_within_its_limits_for_a_day() {
    /// For so many minutes after a defrost, goods may still be as warm as in it.
    const RECOVERY: u32 = 30;
    /// K, from the warmest to the coldest in the day, and in any minute.
    const SLOWLY: (f64, f64) = (1.0, 0.05);

    if module_path!() != "borehole" {
        println!("left out here: run it with `--test borehole`");
        return;
    }
    let template = template();
    let mut normal = template.normal_temperatures().iter();
    let normal = normal.find(|it| it.moment == "moments/summer.json");
    let limits: &BTreeMap<Id, Limits> = &normal.expect("limits in summer").rooms;

    let mut store = Store::new(true);
    let coolers: Vec<(String, Id)> = store
        .now()
        .building()
        .equipment()
        .iter()
        .filter(|it| it.type_id.as_str() == "ceiling-cooler")
        .map(|it| (it.id.to_string(), it.room.clone().expect("its room")))
        .collect();
    assert!(!coolers.is_empty());

    let mut since: BTreeMap<String, u32> = BTreeMap::new();
    let mut goods: BTreeMap<String, Range> = BTreeMap::new();
    let mut air: BTreeMap<Id, (VecDeque<f64>, Range)> = BTreeMap::new();
    let mut rock = Range::NOTHING;
    let mut before = store.rock();
    for minute in 0..24 * 60 {
        store.run(MINUTE);

        // The goods, in the cabinets and in the cold rooms
        let mut all: Vec<(String, f64, f64, f64)> = Vec::new();
        for it in store.now().cases() {
            let limits = it.limits;
            all.push((
                it.id.equipment.to_string(),
                it.goods,
                limits.at_most,
                limits.at_most_in_defrost,
            ));
        }
        for (cooler, room) in &coolers {
            let mut rooms = store.now().building().rooms().iter();
            let kept = rooms.find(|it| it.id == *room);
            let kept = kept.and_then(|it| it.goods.clone()).expect("goods");
            let mut rooms = store.now().rooms();
            let state = rooms.find(|it| it.id == room).expect("the room");
            all.push((
                cooler.clone(),
                state.goods.expect("goods"),
                kept.at_most_c,
                kept.at_most_in_defrost_c.unwrap_or(kept.at_most_c),
            ));
        }
        assert!(all.len() > 40, "only {} places with goods", all.len());
        for (cabinet, temperature, at_most, in_defrost) in all {
            // 1 is a cabinet that cools.
            let is_cooling = store.number(&format!("{cabinet}/defrost")) == 1.0;
            let since = since.entry(cabinet.clone()).or_insert(RECOVERY);
            *since = if is_cooling { *since + 1 } else { 0 };
            let limit = if *since < RECOVERY {
                in_defrost
            } else {
                at_most
            };
            assert!(
                temperature <= limit,
                "{cabinet}: {temperature} °C in minute {minute}, {limit} °C at most"
            );
            let range = goods.entry(cabinet).or_insert(Range::NOTHING);
            range.look(temperature);
        }

        // The air of the rooms, as a mean over each hour
        for room in store.now().rooms() {
            let (hour, range) = air
                .entry(room.id.clone())
                .or_insert((VecDeque::new(), Range::NOTHING));
            hour.push_back(room.temperature);
            if hour.len() > 60 {
                hour.pop_front();
            }
            if hour.len() == 60 {
                range.look(hour.iter().sum::<f64>() / 60.0);
            }
        }

        let now = store.rock();
        assert!((now - before).abs() < SLOWLY.1, "{before} to {now} °C");
        before = now;
        rock.look(now);
    }

    for (cabinet, range) in goods {
        println!("{cabinet}: goods at {range:.1?} °C");
    }
    for (room, (_, range)) in air {
        let Limits { min_c, max_c, .. } = limits[&room];
        println!("{room}: {range:.1?} °C, from {min_c} to {max_c} °C");
        assert!(
            range.least >= min_c && range.most <= max_c,
            "{room}: {range:?}"
        );
    }
    println!("the rock: {rock:.2?} °C");
    assert!(rock.most - rock.least < SLOWLY.0);
    assert!(rock.most > ROCK_OF_THE_STORE + 0.1);
}

/// The files of a copy made with these options, by their names.
fn copied(options: &BTreeMap<Id, Chosen>) -> BTreeMap<String, String> {
    let to = TempDir::new().expect("a temporary folder");
    let made = template().copy(&to.path().join("store"), options, &library());
    let made = made.unwrap_or_else(|wrong| panic!("{wrong}"));
    let files = fs::read_dir(made.folder).expect("the folder");
    let files = files.map(|it| it.expect("a file").path());
    let files = files.filter(|it| it.extension().is_some_and(|it| it == "json"));
    let read = files.map(|it| {
        let name = it.file_name().expect("a name").to_string_lossy();
        let text = fs::read_to_string(&it).expect("a text");
        (name.into_owned(), text)
    });
    read.collect()
}

#[test]
fn the_option_is_off_by_default() {
    let usual = copied(&BTreeMap::new());
    let off = copied(&BTreeMap::from([(id(OPTION), Chosen::Switch(false))]));
    let on = copied(&BTreeMap::from([(id(OPTION), Chosen::Switch(true))]));
    assert!(usual == off, "off is the default");
    let has_field = |files: &BTreeMap<String, String>| files["equipment.json"].contains(FIELD);
    assert!(!has_field(&usual) && has_field(&on));
}
