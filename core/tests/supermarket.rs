//! The supermarket template, `templates/supermarket`: one open hall, the cold rooms and the back
//! rooms east of it, and the machines on the floor above. Nobody runs a BMS here.
//!
//! ```text
//!   floor above                                           ┌────────────────────────┐   N
//!                                                         │       staff-room       │   ↑
//!                                                         ├────────────┬───────────┤
//!                                                         │ plant-room │ electrical│
//!   ground      ┌──────────┬──────────────────────────────┼────────────┴─┬─────────┤
//!               │          │          cold-aisle          │    bakery    │         │
//!               │          │                              ├──────────────┤         │
//!               │          ├──────────────────────────────┤ freezer-room │  goods- │
//!               │ entrance │                              ├──────────────┤reception│
//!               │          │                              │ dry-storage  │         │
//!               │          │          shop-floor          ├──────────────┤         │
//!               │          │                              │  cold-room   │         │
//!               │          │                              ├──────────────┤         │
//!               │          │                              │ meat-storage │         │
//!               └──────────┴──────────────────────────────┴──────────────┴─────────┘
//! ```
//!
//! The runs of a week are `#[ignore]`d. To run all of them:
//!
//! ```text
//! cargo test -p bsim-core --release --test supermarket -- --include-ignored --nocapture
//! ```

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{RoomState, library};
use bsim_core::model::equipment::Equipment;
use bsim_core::model::file::{self, save};
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::template::{Chosen, Template};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id};
use bsim_core::physics::goods::GoodsLimits;
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// The winter design temperature of Stockholm, in °C.
const COLD: f64 = -13.3;

/// The parts of the hall where customers are.
const HALL: [&str; 3] = ["entrance", "shop-floor", "cold-aisle"];

/// One of each type, and one with another front or other goods.
const ONE_OF_EACH: [&str; 9] = [
    "mc-1", "mc-8", "mc-14", "dc-1", "fi-1", "fc-1", "ev-1", "ev-2", "ev-3",
];

/// A plug-in cabinet has its own circuit, so it is not part of the plant and its gateway.
const PLUG_IN: &str = "plug-in-cabinet";

/// The state of a defrost when there is none.
const NONE: f64 = 1.0;

/// How long the goods may still be as warm as in a defrost after it, in minutes: until the air is
/// cold again.
const RECOVERY: u32 = 30;

/// How long a cabinet may say that a sensor is broken, in minutes. A plug-in cabinet says so for
/// about three when a defrost begins just after its compressor has started: the valve is shut then,
/// the compressor goes on for its shortest run, and the coil gets colder than its sensor can show.
const LONGEST_FAULT: u32 = 5;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/supermarket")
}

fn supermarket() -> Building {
    file::load(&folder(), &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

/// The JSON files of a building, without the folder of its BMS and what is about the template.
fn files_in(folder: &Path) -> BTreeMap<String, String> {
    let files = fs::read_dir(folder).expect("the folder");
    let files = files.map(|it| it.expect("a file").path());
    let is_data = |it: &Path| it.extension().is_some_and(|it| it == "json");
    let files = files.filter(|it| it.is_file() && is_data(it) && !it.ends_with("template.json"));
    let files = files.map(|it| {
        let name = it.file_name().expect("a name").to_string_lossy();
        let text = fs::read_to_string(&it).expect("a text");
        (name.into_owned(), text)
    });
    files.collect()
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn size(equipment: &Equipment, name: &str) -> f64 {
    match equipment.sizes.get(&id(name)).map(|it| it.value) {
        Some(Value::Number(number)) => number,
        other => panic!("{}: {name} is {other:?}", equipment.id),
    }
}

/// What the coil of a cabinet or cooler is built for, in kW, and whether it is for frozen goods.
/// The types of the library say how much that is for each metre. `None` for what the plant does
/// not cool.
fn coil(equipment: &Equipment) -> Option<(f64, bool)> {
    let length = || size(equipment, "length");
    match equipment.type_id.as_str() {
        "chilled-cabinet" => Some((2.0 * length(), false)),
        "deli-counter" => Some((0.8 * length(), false)),
        "tall-freezer" => Some((0.85 * length(), true)),
        "freezer-island" => Some((0.6 * length(), true)),
        "ceiling-cooler" => Some((
            size(equipment, "power"),
            size(equipment, "refrigerant-temperature") < -20.0,
        )),
        _ => None,
    }
}

/// The cabinets, counters, islands and coolers that the plant cools, and the plug-in cabinets.
fn cabinets(building: &Building) -> Vec<String> {
    let equipment = building.equipment().iter();
    let cabinets = equipment.filter(|it| coil(it).is_some() || it.type_id.as_str() == PLUG_IN);
    cabinets.map(|it| it.id.to_string()).collect()
}

/// The store at work, without its BMS.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// A copy of the template, from its saved moment of this season.
    fn from(season: &str) -> Self {
        let to = TempDir::new().expect("a temporary folder");
        let template = Template::load(&folder());
        let template = template.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let options = BTreeMap::from([(id("season"), Chosen::Text(season.to_owned()))]);
        let copied = template.copy(&to.path().join("store"), &options, &library());
        let copied = copied.unwrap_or_else(|wrong| panic!("{wrong}"));
        let building = file::load(&copied.folder, &library());
        let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let moment = SavedMoment::load(&copied.moment.expect("each season has one"));
        let moment = moment.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let clock = Simulation::start_from(building, &moment).expect("its own moment");
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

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
            who: Sender::You,
            point: point(to),
            value,
        });
    }

    fn building(&self) -> &Building {
        self.clock.simulated().building()
    }

    /// What is measured, or else what is reported.
    #[track_caller]
    fn number(&self, at: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(at));
        match values.and_then(|it| it.measured.or(it.commanded)) {
            Some(Value::Number(number)) => number,
            Some(Value::Switch(is_on)) => f64::from(u8::from(is_on)),
            None => panic!("there is no value of {at}"),
        }
    }

    fn room(&self, id: &str) -> RoomState<'_> {
        let mut rooms = self.clock.simulated().rooms();
        let room = rooms.find(|it| it.id.as_str() == id);
        room.unwrap_or_else(|| panic!("there is no room {id}"))
    }

    /// The true temperature of the goods of a cabinet, and what that may be. The goods of a
    /// cooler are those in its room.
    fn goods(&self, cabinet: &str) -> (f64, GoodsLimits) {
        let mut cases = self.clock.simulated().cases();
        if let Some(case) = cases.find(|it| it.id.equipment.as_str() == cabinet) {
            return (case.goods, case.limits);
        }
        let mut equipment = self.building().equipment().iter();
        let cooler = equipment.find(|it| it.id.as_str() == cabinet);
        let room = cooler.and_then(|it| it.room.clone()).expect("its room");
        let mut rooms = self.building().rooms().iter();
        let goods = rooms.find(|it| it.id == room);
        let goods = goods.and_then(|it| it.goods.clone()).expect("goods");
        let limits = GoodsLimits {
            at_most: goods.at_most_c,
            at_most_in_defrost: goods.at_most_in_defrost_c.unwrap_or(goods.at_most_c),
        };
        let state = self.room(room.as_str());
        (state.goods.expect("goods"), limits)
    }

    /// Looks each minute whether every cabinet and every cold room keeps its goods as cold as the
    /// law and the trade say, and gives how many defrosts there were.
    fn hold(&mut self, time: Duration) -> usize {
        let cabinets = cabinets(self.building());
        let mut defrosts = 0;
        let mut since = vec![u32::MAX; cabinets.len()];
        let mut broken = vec![0; cabinets.len()];
        let mut warmest = vec![(f64::NEG_INFINITY, f64::NEG_INFINITY); cabinets.len()];
        for minute in 0..time.as_secs() / 60 {
            self.run(MINUTE);
            for (index, cabinet) in cabinets.iter().enumerate() {
                let is_cooling = self.number(&format!("{cabinet}/defrost")) == NONE;
                if is_cooling {
                    since[index] = since[index].saturating_add(1);
                } else {
                    defrosts += usize::from(since[index] > 0);
                    since[index] = 0;
                }
                let (goods, limits) = self.goods(cabinet);
                let (most, warmest) = if since[index] < RECOVERY {
                    (limits.at_most_in_defrost, &mut warmest[index].1)
                } else {
                    (limits.at_most, &mut warmest[index].0)
                };
                *warmest = warmest.max(goods);
                assert!(goods <= most, "{cabinet}: {goods} °C in minute {minute}");
                let alarm = |it: &str| self.number(&format!("{cabinet}/{it}")) != 0.0;
                let is_warm = alarm("high-temperature-alarm");
                assert!(!is_warm, "{cabinet} says it is warm in minute {minute}");
                let is_broken = alarm("sensor-alarm");
                broken[index] = if is_broken { broken[index] + 1 } else { 0 };
                let is_fine = broken[index] <= LONGEST_FAULT;
                assert!(is_fine, "{cabinet}: a broken sensor in minute {minute}");
            }
        }
        for (cabinet, (goods, in_defrost)) in cabinets.iter().zip(warmest) {
            let (_, limits) = self.goods(cabinet);
            println!(
                "{cabinet}: {goods:.1} °C at most, and {in_defrost:.1} °C in a defrost (limits {} and {} °C)",
                limits.at_most, limits.at_most_in_defrost
            );
        }
        println!("{defrosts} defrosts");
        defrosts
    }

    /// Defrosts one of each kind at the same time, which is worse than what comes by itself, and
    /// runs until all of them are cold again.
    fn hold_in_defrosts(&mut self) {
        for cabinet in ONE_OF_EACH {
            self.write(&format!("{cabinet}/start-defrost"), Value::Switch(true));
        }
        let defrosts = self.hold(2 * HOUR);
        assert!(defrosts >= ONE_OF_EACH.len(), "only {defrosts} defrosts");
    }
}

// The size.

/// The measured store of the spec has 3,000 m², 2,100 m² of them for customers, 130 kW for
/// chilled and 25 kW for frozen goods, and about 40 controllers.
#[test]
fn the_store_is_as_large_as_the_one_in_the_spec() {
    #[track_caller]
    fn assert_near(what: &str, found: f64, spec: f64) {
        println!("{what}: {found:.1}, and {spec} in the spec");
        assert!((found - spec).abs() <= 0.01 * spec, "{what}: {found}");
    }
    let building = supermarket();
    let area = |is_part: &dyn Fn(&str) -> bool| -> f64 {
        let rooms = building.rooms().iter();
        let rooms = rooms.filter(|it| is_part(it.id.as_str()));
        rooms.map(|it| it.floor_area()).sum()
    };
    assert_near("m² in all", area(&|_| true), 3000.0);
    assert_near("m² for customers", area(&|id| HALL.contains(&id)), 2100.0);

    let coils: Vec<_> = building.equipment().iter().filter_map(coil).collect();
    let power = |frozen: bool| -> f64 {
        let these = coils.iter().filter(|it| it.1 == frozen);
        these.map(|it| it.0).sum()
    };
    assert_near("kW for chilled goods", power(false), 130.0);
    assert_near("kW for frozen goods", power(true), 25.0);
    assert_near("controllers", coils.len() as f64, 40.0);
}

// The goods. Criterion: with the BMS stopped, every cabinet keeps its temperature.

#[test]
fn every_cabinet_keeps_its_goods_cold_in_winter() {
    Run::from("winter").hold_in_defrosts();
}

#[test]
fn every_cabinet_keeps_its_goods_cold_in_summer() {
    Run::from("summer").hold_in_defrosts();
}

/// The coldest cabinets have a defrost a day, so in a week each has had several.
#[test]
#[ignore = "it takes half an hour: a week of the whole store"]
fn every_cabinet_keeps_its_goods_cold_for_a_week_in_winter() {
    Run::from("winter").hold(7 * 24 * HOUR);
}

/// With the weather of 22 to 28 July 2019, up to 31 °C and damp. The cabinets without doors get
/// the most frost on the evening of the sixth day.
#[test]
#[ignore = "it takes half an hour: a week of the whole store"]
fn every_cabinet_keeps_its_goods_cold_for_a_week_in_summer() {
    Run::from("summer").hold(7 * 24 * HOUR);
}

// The rooms.

/// From midnight until six in the morning. No lamps, people or sun help then.
#[test]
fn every_heated_room_keeps_its_temperature_on_the_coldest_night() {
    let mut run = Run::from("winter");
    run.change(Command::ChangePhysically {
        point: point("outdoor/temperature"),
        value: Value::Number(COLD),
    });
    run.run(6 * HOUR);
    let units = run.building().equipment().iter();
    let units = units.filter(|it| it.type_id.as_str() == "room-unit");
    let units: Vec<_> = units.map(|it| (it.id.clone(), it.room.clone())).collect();
    assert_eq!(units.len(), 9);
    for (unit, room) in units {
        let setpoint = run.number(&format!("{unit}/setpoint"));
        let room = room.expect("its room");
        let temperature = run.room(room.as_str()).temperature;
        println!("{room}: {temperature:.1} °C, asked for {setpoint} °C");
        assert!(temperature > setpoint - 0.5, "{room}: {temperature} °C");
    }
}

/// Here all rooms are too warm at once, so that each asks for all the air it can get. Only the
/// goods reception is colder than the supply air, which could not cool it. It asks for what its
/// people and its floor need. The air for the cold aisle comes in over the shop floor, and leaves
/// from the aisle.
#[test]
fn each_room_can_get_the_outdoor_air_it_is_planned_for() {
    let mut run = Run::from("winter");
    let dampers = run.building().equipment().iter();
    let dampers = dampers.filter(|it| it.type_id.as_str() == "vav-damper");
    let dampers: Vec<_> = dampers.map(|it| it.id.clone()).collect();
    for damper in dampers {
        let setpoint = format!("{damper}/cooling-setpoint");
        run.write(&setpoint, Value::Number(15.0));
    }
    run.write("ahu-1/auto", Value::Switch(true));
    run.run(HOUR / 4);
    for room in run.building().rooms() {
        let air = room.settings.get(&id("outdoor-air")).map(|it| it.value);
        let planned = match air {
            Some(Value::Number(per_m2)) => per_m2 * room.floor_area(),
            _ => 0.0,
        };
        let aisle = || {
            run.building()
                .rooms()
                .iter()
                .find(|it| it.id.as_str() == "cold-aisle")
        };
        let planned = match room.id.as_str() {
            "goods-reception" => run.number("supply-damper-5/flow-setpoint"),
            "shop-floor" => planned + 1.5 * aisle().expect("the aisle").floor_area(),
            "cold-aisle" => 0.0,
            _ => planned,
        };
        let flow = run.room(room.id.as_str()).air_flow;
        println!("{}: {flow:.0} l/s, planned {planned:.0} l/s", room.id);
        assert!((flow - planned).abs() <= 0.1 * planned, "{}", room.id);
    }
}

#[test]
fn the_heat_of_the_store_adds_up() {
    assert_balance(&mut Run::from("winter").clock, HOUR);
}

// The files.

#[test]
fn saving_the_supermarket_gives_no_git_diff() {
    let copy = TempDir::new().expect("a temporary folder");
    save(&supermarket(), copy.path()).expect("the store should be saved");
    assert_eq!(files_in(copy.path()), files_in(&folder()));
}

#[test]
fn every_number_in_the_supermarket_has_a_source() {
    let building = supermarket();
    let rooms = building.rooms().iter().map(|it| (&it.id, &it.settings));
    let equipment = building.equipment().iter();
    let equipment = equipment.flat_map(|it| [(&it.id, &it.sizes), (&it.id, &it.settings)]);
    let connections = building.connections().iter();
    let connections = connections.map(|it| (&it.id, &it.sizes));
    for (owner, values) in rooms.chain(equipment).chain(connections) {
        for (id, quantity) in values {
            let is_number = matches!(quantity.value, Value::Number(_));
            let has_source = quantity.source.is_some();
            assert!(!is_number || has_source, "{owner}: {id} has no source");
        }
    }
}

/// The BMS finds the devices with these files, so they must say what the core serves.
#[test]
fn the_bms_has_the_address_of_every_device() {
    let expected = TempDir::new().expect("a folder");
    let mut addresses = process::Command::new(env!("CARGO_BIN_EXE_bsim-core"));
    addresses.arg("addresses").arg(folder());
    addresses.arg("--for-bms").arg(expected.path());
    let output = addresses.output().expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");
    let expected = files_in(expected.path());
    let mut found = files_in(&folder().join("bms/devices"));
    // Git ignores the CSV files that are written beside them.
    found.retain(|name, _| name.ends_with(".json"));
    assert!(
        found == expected,
        "templates/supermarket/bms/devices is out of date. Run: cargo run -p bsim-core -- addresses templates/supermarket --for-bms templates/supermarket/bms/devices"
    );
}
