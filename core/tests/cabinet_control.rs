//! The cabinets, freezers and coolers of the library with their own controller, in
//! `buildings/cabinets` and in the office. Nobody runs a BMS here.
//!
//! The runs of a week are `#[ignore]`d. To run all of them:
//!
//! ```text
//! cargo test -p bsim-core --release --test cabinet_control -- --include-ignored --nocapture
//! ```

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{CaseState, Library, library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::connection::{End, Medium};
use bsim_core::model::equipment::Equipment;
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::template::{Chosen, Template};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::physics::balance::Balanced;
use bsim_core::physics::goods::GoodsLimits;
use bsim_core::physics::media::AIR_HEAT_CAPACITY;
use bsim_core::physics::network::BranchId;
use bsim_core::points::{PointId, Refused, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// The cabinets of `buildings/cabinets`, by their ids.
const DAIRY: &str = "dairy-cabinet";
const MEAT: &str = "meat-cabinet";
const DRINKS: &str = "drinks-cabinet";
const DELI: &str = "deli-counter-1";
const FREEZER: &str = "tall-freezer-1";
const ISLAND: &str = "freezer-island-1";
const PLUG_IN: &str = "plug-in-cabinet-1";
/// The coolers of its cold rooms.
const COOLERS: [&str; 3] = ["chilled-cooler", "meat-cooler", "frozen-cooler"];

/// The types that this is about.
const TYPES: [&str; 6] = [
    "chilled-cabinet",
    "deli-counter",
    "tall-freezer",
    "freezer-island",
    "ceiling-cooler",
    "plug-in-cabinet",
];

/// The states of a defrost.
const NONE: f64 = 1.0;
const MELTING: f64 = 2.0;
const DRIPPING: f64 = 3.0;
const CHILLING: f64 = 4.0;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

/// `buildings/cabinets` with only these of its cabinets and coolers, which then need no
/// more time than they must. The plant only works with something chilled and something frozen.
fn building_with(cabinets: &[&str], library: &Library) -> Building {
    let copy = TempDir::new().expect("a temporary folder");
    let from = repository().join("buildings/cabinets");
    let read = |name: &str| -> Json {
        let text = fs::read_to_string(from.join(name)).expect("a file");
        serde_json::from_str(&text).expect("JSON")
    };
    let mut equipment = read("equipment.json");
    let list = equipment["equipment"].as_array_mut().expect("a list");
    let is_left_out = |it: &Json| {
        let is_cabinet = TYPES.iter().any(|name| it["type"] == *name);
        is_cabinet && !cabinets.iter().any(|id| it["id"] == *id)
    };
    // A cabinet with its own circuit needs no plant.
    let needs_plant = cabinets.iter().any(|it| *it != PLUG_IN);
    let is_plant = |it: &Json| it["type"] == "co2-plant" || it["type"] == "gas-cooler";
    list.retain(|it| !is_left_out(it) && (needs_plant || !is_plant(it)));
    let ids: BTreeSet<String> = list
        .iter()
        .map(|it| it["id"].as_str().expect("an id").to_owned())
        .collect();
    let mut rooms = read("rooms.json");
    // Few cabinets take little heat from the store, and nothing else cools it.
    let floor = &mut rooms["rooms"][0];
    assert_eq!(floor["id"], "sales-floor");
    floor["settings"]["lighting-and-equipment-in-use"]["value"] = json!(1);
    floor["settings"]["heat-per-person"]["value"] = json!(20);
    let is_there = |end: &Json| {
        let id = end["id"].as_str().expect("an id");
        let mut rooms = rooms["rooms"].as_array().expect("a list").iter();
        id == "outdoor" || ids.contains(id) || rooms.any(|it| it["id"] == id)
    };
    let mut connections = read("connections.json");
    let pipes = connections["connections"].as_array_mut().expect("a list");
    pipes.retain(|it| is_there(&it["from"]) && is_there(&it["to"]));
    for (name, json) in [
        ("building.json", &read("building.json")),
        ("constructions.json", &read("constructions.json")),
        ("rooms.json", &rooms),
        ("equipment.json", &equipment),
        ("connections.json", &connections),
    ] {
        fs::write(copy.path().join(name), json.to_string()).expect("a file");
    }
    file::load(copy.path(), library).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

/// The library with a change to the file of one type.
fn with_changed(name: &str, change: impl FnOnce(&mut Json)) -> Library {
    let mut library = library();
    let (id, changed) = changed(name, change).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    library.insert(id, changed);
    library
}

type Loaded = Result<
    (Id, std::sync::Arc<bsim_core::equipment::EquipmentType>),
    Vec<bsim_core::model::Problem>,
>;

fn changed(name: &str, change: impl FnOnce(&mut Json)) -> Loaded {
    let file = repository()
        .join("equipment")
        .join(name)
        .join("equipment.json");
    let text = fs::read_to_string(file).expect("a file");
    let mut json = serde_json::from_str(&text).expect("JSON");
    change(&mut json);
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join(name);
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    load(&folder)
}

struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn new(building: Building) -> Self {
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    fn with(cabinets: &[&str]) -> Self {
        Self::new(building_with(cabinets, &library()))
    }

    /// A copy of `templates/office`, from its saved moment of this season.
    fn office(season: &str) -> Self {
        let folder = TempDir::new().expect("a temporary folder");
        let template = Template::load(&repository().join("templates/office"));
        let template = template.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let options = BTreeMap::from([(id("season"), Chosen::Text(season.to_owned()))]);
        let copied = template.copy(&folder.path().join("office"), &options, &library());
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

    /// Runs until this is so, and gives the seconds that it took. It looks every second.
    #[track_caller]
    fn run_until(&mut self, most: Duration, is_so: impl Fn(&Self) -> bool) -> u64 {
        for second in 0..=most.as_secs() {
            if is_so(self) {
                return second;
            }
            self.run(2 * STEP);
        }
        panic!("it was never so in {most:?}");
    }

    /// Asks for something, and takes a step.
    fn ask(&mut self, command: Command) -> Result<(), Refused> {
        let (answer, answered) = channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("someone listens"));
        self.clock.control().send(Request::Change(command, answer));
        self.run(STEP);
        answered.recv().expect("an answer")
    }

    /// A write by a program on the network.
    #[track_caller]
    fn write(&mut self, to: &str, value: Value) {
        let done = self.ask(Command::Write {
            who: Sender::Address("127.0.0.1:50000".parse().expect("an address")),
            point: point(to),
            value,
        });
        assert_eq!(done, Ok(()), "{to}");
    }

    #[track_caller]
    fn switch(&mut self, to: &str, is_on: bool) {
        self.write(to, Value::Switch(is_on));
    }

    #[track_caller]
    fn set(&mut self, equipment: &str, setting: &str, value: Value) {
        let done = self.ask(Command::Edit(Edit::ChangeSetting {
            equipment: id(equipment),
            setting: id(setting),
            value,
        }));
        assert_eq!(done, Ok(()), "{equipment}/{setting}");
    }

    fn building(&self) -> &Building {
        self.clock.simulated().building()
    }

    /// What is measured, or else what is reported or asked for.
    #[track_caller]
    fn value(&self, at: &str) -> Value {
        let values = self.clock.simulated().points().values(&point(at));
        let values = values.unwrap_or_else(|| panic!("there is no point {at}"));
        values.measured.or(values.commanded).expect("a value")
    }

    #[track_caller]
    fn number(&self, at: &str) -> f64 {
        match self.value(at) {
            Value::Number(number) => number,
            Value::Switch(_) => panic!("{at} is a switch"),
        }
    }

    #[track_caller]
    fn is_on(&self, at: &str) -> bool {
        match self.value(at) {
            Value::Switch(is_on) => is_on,
            Value::Number(_) => panic!("{at} is a number"),
        }
    }

    fn defrost(&self, cabinet: &str) -> f64 {
        self.number(&format!("{cabinet}/defrost"))
    }

    fn case(&self, cabinet: &str) -> CaseState<'_> {
        let mut cases = self.clock.simulated().cases();
        let case = cases.find(|it| it.id.equipment.as_str() == cabinet);
        case.unwrap_or_else(|| panic!("{cabinet} has no case"))
    }

    /// On its coil, in kg.
    fn frost(&self, cabinet: &str) -> f64 {
        let mut coils = self.clock.simulated().coils();
        let coil = coils.find(|it| it.id.equipment.as_str() == cabinet);
        coil.expect("it has a coil").frost
    }

    /// The true temperature of its goods, and what that may be. The goods of a cooler are those
    /// in its room.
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
        let mut rooms = self.clock.simulated().rooms();
        let state = rooms.find(|it| *it.id == room).expect("the room");
        (state.goods.expect("goods"), limits)
    }

    fn room(&self, room: &str) -> f64 {
        let mut rooms = self.clock.simulated().rooms();
        rooms
            .find(|it| it.id.as_str() == room)
            .expect("a room")
            .temperature
    }
}

/// What happened to a cabinet in a week.
#[derive(Clone, Debug)]
struct Week {
    /// The warmest goods in °C, and the same in a defrost and right after it.
    goods: f64,
    goods_in_defrost: f64,
    warmest_air: f64,
    coldest_air: f64,
    defrosts: u64,
    /// The most frost, and the most that a defrost left, in kg.
    most: f64,
    left: f64,
    was: f64,
    /// The minutes since the last defrost.
    since: u32,
}

/// How long the goods may still be as warm as in a defrost after it, in minutes: until the air
/// is cold again.
const RECOVERY: u32 = 30;

/// Criterion: each type holds its goods within the limits for a week with defrosts, without a
/// BMS.
fn hold_for_a_week(cabinets: &[&str]) {
    let mut run = Run::with(cabinets);
    let mut weeks = vec![
        Week {
            goods: f64::NEG_INFINITY,
            goods_in_defrost: f64::NEG_INFINITY,
            warmest_air: f64::NEG_INFINITY,
            coldest_air: f64::INFINITY,
            defrosts: 0,
            most: 0.0,
            left: 0.0,
            was: NONE,
            since: u32::MAX,
        };
        cabinets.len()
    ];
    // A plug-in cabinet is filled with warm drinks.
    let warm = |cabinet: &str| cabinet == PLUG_IN;
    let days = 7;
    for minute in 0..days * 24 * 60_u64 {
        run.run(MINUTE);
        for (cabinet, week) in cabinets.iter().zip(&mut weeks) {
            let now = run.defrost(cabinet);
            if now != NONE && week.was == NONE {
                week.defrosts += 1;
            }
            let frost = run.frost(cabinet);
            week.most = week.most.max(frost);
            // From here on the coil gets cold again.
            if now != MELTING && week.was == MELTING {
                week.left = week.left.max(frost);
            }
            week.since = if now == NONE {
                week.since.saturating_add(1)
            } else {
                0
            };
            week.was = now;
            let air = run.number(&format!("{cabinet}/air"));
            week.warmest_air = week.warmest_air.max(air);
            week.coldest_air = week.coldest_air.min(air);
            if warm(cabinet) && minute < 24 * 60 {
                continue;
            }
            let (goods, _) = run.goods(cabinet);
            if week.since < RECOVERY {
                week.goods_in_defrost = week.goods_in_defrost.max(goods);
            } else {
                week.goods = week.goods.max(goods);
            }
            // The plant and all coils and pipes are as warm as the store when the run begins.
            if minute < 60 {
                continue;
            }
            for alarm in ["high-temperature-alarm", "sensor-alarm"] {
                let alarm = format!("{cabinet}/{alarm}");
                assert!(!run.is_on(&alarm), "{alarm} in minute {minute}");
            }
        }
    }
    for (cabinet, week) in cabinets.iter().zip(weeks) {
        println!("{cabinet}: {week:.2?}");
        let (_, limits) = run.goods(cabinet);
        assert!(week.goods <= limits.at_most, "{cabinet}: {week:?}");
        let in_defrost = week.goods_in_defrost <= limits.at_most_in_defrost;
        assert!(in_defrost, "{cabinet}: {week:?}");
        // The first one comes after a whole interval.
        let interval = run.number(&format!("{cabinet}/defrost-interval"));
        let expected = days as f64 * 24.0 / interval;
        assert!((week.defrosts as f64 - expected).abs() <= 1.0, "{week:?}");
        assert!(week.most > 0.0, "{cabinet}: {week:?}");
        assert!(week.left <= 0.05 * week.most, "{cabinet}: {week:?}");
    }
}

#[test]
#[ignore = "it takes minutes: a week of three cabinets and their plant"]
fn cabinets_with_doors_hold_their_goods_for_a_week() {
    hold_for_a_week(&[DAIRY, MEAT, FREEZER]);
}

#[test]
#[ignore = "it takes minutes: a week of three cabinets and their plant"]
fn open_and_low_cabinets_hold_their_goods_for_a_week() {
    hold_for_a_week(&[DRINKS, DELI, ISLAND]);
}

#[test]
#[ignore = "it takes minutes: a week of three cold rooms and their plant"]
fn the_coolers_of_cold_rooms_hold_the_goods_for_a_week() {
    hold_for_a_week(&COOLERS);
}

#[test]
#[ignore = "it takes a minute: a week of a cabinet"]
fn a_plug_in_cabinet_holds_its_goods_for_a_week() {
    hold_for_a_week(&[PLUG_IN]);
}

/// Every second of a defrost of the first of `cabinets` that is asked for, until it is over and `after` that. With
/// `is_asked_again`, someone goes on asking for another one as long as it lasts.
fn defrost_of(cabinets: &[&str], is_asked_again: bool, after: Duration) -> Vec<f64> {
    let mut run = Run::with(cabinets);
    let cabinet = cabinets[0];
    run.run(HOUR);
    let start = format!("{cabinet}/start-defrost");
    run.switch(&start, true);
    // The next round of the controller sees it.
    run.run(3 * STEP);
    assert_eq!(run.defrost(cabinet), MELTING);
    let mut states = Vec::new();
    let mut calm = 0;
    while calm < after.as_secs() {
        let now = run.defrost(cabinet);
        states.push(now);
        calm = if now == NONE { calm + 1 } else { 0 };
        if is_asked_again && now != NONE {
            run.switch(&start, true);
        } else {
            run.run(STEP);
        }
        run.run(STEP);
        assert!(states.len() < 3 * 3600, "it must end");
    }
    states
}

/// Criterion: a defrost request while one is running or dripping changes nothing: the running
/// defrost ends as planned, and no second one follows.
#[track_caller]
fn asking_again_changes_nothing(cabinets: &[&str], phases: &[f64]) {
    let after = 20 * MINUTE;
    let once = defrost_of(cabinets, false, after);
    let again = defrost_of(cabinets, true, after);
    let cabinet = cabinets[0];
    let mut seen = once.clone();
    seen.dedup();
    assert_eq!(seen, phases, "{cabinet}");
    let lasted = |states: &[f64]| states.iter().filter(|it| **it != NONE).count();
    println!("{cabinet}: {} s, also when asked again", lasted(&once));
    let is_same = once == again;
    let (once, again) = (lasted(&once), lasted(&again));
    assert!(
        is_same,
        "{cabinet}: {once} s, and {again} s when asked again"
    );
}

#[test]
fn asking_again_in_a_defrost_with_air_changes_nothing() {
    asking_again_changes_nothing(&[PLUG_IN], &[MELTING, DRIPPING, NONE]);
}

#[test]
fn asking_again_in_an_electric_defrost_changes_nothing() {
    asking_again_changes_nothing(&[FREEZER, COOLERS[0]], &[MELTING, DRIPPING, CHILLING, NONE]);
}

/// By the clock it defrosts after a time, and by need after it has cooled for long enough.
#[test]
fn a_defrost_comes_by_time_or_by_need() {
    let library = with_changed("plug-in-cabinet", |json| {
        let cabinet = &mut json["controller"]["functions"][0];
        cabinet["values"]["full-cooling"] = json!({ "value": 0.25, "unit": "h" });
    });
    let mut run = Run::new(building_with(&[PLUG_IN], &library));
    run.write("plug-in-cabinet-1/defrost-interval", Value::Number(1.0));
    let seconds = run.run_until(2 * HOUR, |it| it.defrost(PLUG_IN) == MELTING);
    assert!(seconds.abs_diff(3600) <= 2, "after {seconds} s");
    run.run_until(HOUR, |it| it.defrost(PLUG_IN) == NONE);

    // Now the clock does not count, only how long the valve has been open.
    run.switch("plug-in-cabinet-1/defrost-by-need", true);
    let mut open = 0.0;
    let mut seconds = 0;
    while run.defrost(PLUG_IN) == NONE {
        open += run.number("plug-in-cabinet-1/expansion-valve") / 100.0;
        run.run(2 * STEP);
        seconds += 1;
        assert!(seconds < 8 * 3600, "it must come");
    }
    println!("by need after {seconds} s, with the valve open for {open:.0} s");
    assert!((open - 900.0).abs() < 20.0, "{open} s");
    run.run_until(HOUR, |it| it.defrost(PLUG_IN) == NONE);

    // One that is switched off does not cool, so it gets no frost and needs no defrost.
    run.switch("plug-in-cabinet-1/on", false);
    run.run(2 * HOUR);
    assert_eq!(run.defrost(PLUG_IN), NONE);
}

/// The alarm comes long before the food is lost, also when someone has switched the cabinet off.
#[test]
fn warm_air_gives_an_alarm_long_before_the_goods_are_warm() {
    let alarm = "dairy-cabinet/high-temperature-alarm";
    let mut run = Run::with(&[DAIRY, ISLAND]);
    run.run(2 * HOUR);
    assert!(!run.is_on(alarm));
    run.switch("dairy-cabinet/on", false);
    let seconds = run.run_until(3 * HOUR, |it| it.is_on(alarm));
    let (goods, limits) = run.goods(DAIRY);
    println!(
        "the alarm after {} minutes, with goods at {goods:.1} °C",
        seconds / 60
    );
    assert!(goods < limits.at_most - 2.0, "{goods} °C");
    assert_eq!(run.number("dairy-cabinet/fan"), 0.0);
    assert_eq!(run.number("dairy-cabinet/expansion-valve"), 0.0);

    run.switch("dairy-cabinet/on", true);
    run.run_until(2 * HOUR, |it| !it.is_on(alarm));
}

/// A door that a person holds open lets the cold out, and the controller sees which are open.
#[test]
fn doors_that_stand_open_make_the_cabinet_work_harder() {
    let mut run = Run::with(&[DAIRY, ISLAND]);
    run.run(2 * HOUR);
    run.set(DAIRY, "doors-held-open", Value::Switch(true));
    run.run(10 * MINUTE);
    assert_eq!(run.number("dairy-cabinet/door"), 3.0);
    let open = run.case(DAIRY).taken;
    run.set(DAIRY, "doors-held-open", Value::Switch(false));
    // Nobody has a door open then.
    run.run_until(HOUR, |it| it.number("dairy-cabinet/door") == 0.0);
    run.run(MINUTE);
    let shut = run.case(DAIRY).taken;
    assert!(open.heat > 4.0 * shut.heat, "{open:?} and {shut:?}");
    assert!(open.air > 20.0 * shut.air, "{open:?} and {shut:?}");
}

/// Without its lights, an open cabinet pulls down its night blind.
#[test]
fn the_night_blind_comes_down_when_the_lights_go_out() {
    let mut run = Run::with(&[DRINKS, ISLAND]);
    run.run(HOUR);
    let lit = run.case(DRINKS);
    assert_eq!(lit.blind, 0.0);
    let before = lit.taken;
    run.switch("drinks-cabinet/lights-on", false);
    run.run(5 * MINUTE);
    assert_eq!(run.number("drinks-cabinet/lights"), 0.0);
    let dark = run.case(DRINKS);
    assert_eq!(dark.blind, 1.0);
    let after = dark.taken;
    assert!(after.heat < 0.75 * before.heat, "{after:?} and {before:?}");
    run.switch("drinks-cabinet/lights-on", true);
    run.run(MINUTE);
    assert_eq!(run.case(DRINKS).blind, 0.0);
}

/// A broken wire gives an alarm. Without the air sensor, the cabinet goes on cooling as much
/// of the time as before, and without the coil sensor a defrost ends by the time.
#[test]
fn a_cabinet_goes_on_with_a_broken_sensor() {
    let alarm = "plug-in-cabinet-1/sensor-alarm";
    let mut run = Run::with(&[PLUG_IN]);
    run.run(12 * HOUR);
    assert!(!run.is_on(alarm));
    run.set(PLUG_IN, "air-sensor-broken", Value::Switch(true));
    run.run_until(5 * MINUTE, |it| it.is_on(alarm));
    let before = run.case(PLUG_IN).air;
    let mut cools = 0;
    let minutes = 6 * 60;
    for _ in 0..minutes {
        run.run(MINUTE);
        cools += u32::from(run.is_on("plug-in-cabinet-1/cooling"));
    }
    let share = f64::from(cools) / f64::from(minutes);
    let case = run.case(PLUG_IN);
    println!(
        "it cools {:.0}% of the time: {before:.1} °C before, and {:.1} °C after 6 hours",
        share * 100.0,
        case.air
    );
    assert!((0.1..0.9).contains(&share), "{share}");
    assert!((-3.0..8.0).contains(&case.air), "{} °C", case.air);
    run.set(PLUG_IN, "air-sensor-broken", Value::Switch(false));
    run.run_until(5 * MINUTE, |it| !it.is_on(alarm));

    run.set(PLUG_IN, "coil-sensor-broken", Value::Switch(true));
    run.run_until(5 * MINUTE, |it| it.is_on(alarm));
    run.switch("plug-in-cabinet-1/start-defrost", true);
    run.run_until(MINUTE, |it| it.defrost(PLUG_IN) == MELTING);
    let seconds = run.run_until(2 * HOUR, |it| it.defrost(PLUG_IN) != MELTING);
    assert!(seconds.abs_diff(2700) <= 3, "{seconds} s");
}

/// From before a defrost until after it. The heat of the frost, the goods, the doors, the lamps
/// and the heater must be somewhere, and so must the water.
#[test]
fn the_heat_and_the_water_add_up() {
    let mut run = Run::with(&[DRINKS, FREEZER]);
    run.run(HOUR);
    let water = |run: &Run| {
        let coils = run.clock.simulated().coils();
        let coils: f64 = coils.map(|it| it.frost + it.drained).sum();
        let cases: f64 = run.clock.simulated().cases().map(|it| it.water).sum();
        coils + cases
    };
    let before = water(&run);
    let mut came_in = 0.0;
    for _ in 0..steps_in(20 * MINUTE) {
        run.run(STEP);
        let taken = run.clock.simulated().cases().map(|it| it.taken.water);
        came_in += taken.sum::<f64>() * STEP.as_secs_f64();
    }
    let missing = water(&run) - before - came_in;
    println!("{came_in:.3} kg came in, {missing:.6} kg are missing");
    assert!(came_in > 0.05, "{came_in} kg");
    assert!(missing.abs() < 0.001 * came_in, "{missing} kg");

    run.switch("tall-freezer-1/start-defrost", true);
    run.switch("drinks-cabinet/start-defrost", true);
    assert_balance(&mut run.clock, 40 * MINUTE);
    assert_eq!(run.defrost(FREEZER), NONE);
}

/// Through a file, in the middle of a defrost.
#[test]
fn a_cabinet_goes_on_from_a_saved_moment() {
    let mut run = Run::with(&[PLUG_IN]);
    run.run(HOUR);
    run.switch("plug-in-cabinet-1/start-defrost", true);
    run.run(MINUTE / 2);
    assert_eq!(run.defrost(PLUG_IN), MELTING);
    let folder = TempDir::new().expect("a temporary folder");
    let file = folder.path().join("now.json");
    let now = run.clock.control().status().now;
    let moment = run.clock.simulated().save_moment(now);
    moment.save(&file).expect("a file");
    let moment = SavedMoment::load(&file).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let clock = Simulation::start_from(run.building().clone(), &moment).expect("its own moment");
    clock.control().set_mode(Mode::Batch);
    assert_eq!(clock.simulated().differences().map(|it| it.len()), Some(0));
    let mut other = Run { clock };
    for it in [&mut run, &mut other] {
        it.run(HOUR);
    }
    assert_eq!(run.defrost(PLUG_IN), NONE);
    for at in ["air", "goods", "coil", "compressor-power"] {
        let at = format!("plug-in-cabinet-1/{at}");
        assert_eq!(run.value(&at), other.value(&at), "{at}");
    }
    assert_eq!(run.case(PLUG_IN).goods, other.case(PLUG_IN).goods);
}

/// Of this type as the library offers it, in the middle of a room.
fn from_library(
    building: &Building,
    name: &str,
    type_id: &str,
    version: &str,
    room: &str,
) -> Equipment {
    let its_type = &building.types()[&id(type_id)];
    let version = its_type
        .versions
        .iter()
        .find(|it| it.id.as_str() == version);
    let version = version.expect("a version");
    let mut rooms = building.rooms().iter();
    let room = rooms.find(|it| it.id.as_str() == room).expect("the room");
    let mut position = room.position;
    position.x_m += room.size.width_m / 2.0;
    position.y_m += room.size.depth_m / 2.0;
    position.z_m += its_type.look.height_in(room.size.height_m);
    serde_json::from_value(json!({
        "id": name, "name": version.name, "type": type_id, "room": room.id,
        "position": position, "sizes": version.sizes, "settings": version.settings,
    }))
    .expect("equipment")
}

/// Criterion: a plug-in cabinet placed in a copy of `templates/office` cools its goods and warms
/// the room by its power use.
///
/// In the same office without it, the restaurant is colder.
#[test]
#[ignore = "it takes minutes: two days of two whole offices"]
fn a_plug_in_cabinet_cools_its_goods_and_warms_the_room_in_the_office() {
    /// Until the middle of the goods is cold too. Before that, their heat warms the room as well.
    const COOLING_DOWN: Duration = Duration::from_secs(40 * 3600);
    const COUNTED: Duration = Duration::from_secs(6 * 3600);

    // How warm the restaurant is in each minute that counts, without the cabinet.
    let without = thread::spawn(|| {
        let mut run = Run::office("winter");
        run.run(STEP + COOLING_DOWN);
        let minutes = 0..COUNTED.as_secs() / 60;
        let temperatures = minutes.map(|_| {
            run.run(MINUTE);
            run.room("restaurant")
        });
        temperatures.collect::<Vec<_>>()
    });
    let mut run = Run::office("winter");
    let equipment = from_library(
        run.building(),
        PLUG_IN,
        "plug-in-cabinet",
        "doors-3",
        "restaurant",
    );
    let done = run.ask(Command::Edit(Edit::Add {
        equipment,
        connections: vec![],
    }));
    assert_eq!(done, Ok(()));
    // The office has an electricity supply, and the cabinet was plugged in by itself.
    let cable = run
        .building()
        .connections()
        .iter()
        .find(|it| it.medium == Medium::Electricity && it.to.id.as_str() == PLUG_IN)
        .expect("a cable")
        .id
        .clone();
    let at_first = run.case(PLUG_IN).goods;
    assert!(at_first > 19.0, "{at_first} °C");

    run.run(COOLING_DOWN);
    let cold = run.case(PLUG_IN).goods;
    let limits = run.case(PLUG_IN).limits;
    assert!(cold < limits.at_most, "{cold} °C");

    // From then on, what it takes from the room is what it gives back, and its electricity on
    // top. It is counted from whole cycles of the compressor.
    let fan = BranchId::Inside {
        equipment: id(PLUG_IN),
        part: id("condenser-fan"),
        path: id("air"),
    };
    let (mut electricity, mut to_room, mut hours) = (0.0, 0.0, 0.0);
    let mut with = Vec::new();
    let starts = |it: &Run| it.is_on("plug-in-cabinet-1/cooling");
    let mut was = starts(&run);
    let mut is_counting = false;
    for step in 1..=steps_in(COUNTED) {
        run.run(STEP);
        if step % steps_in(MINUTE) == 0 {
            with.push(run.room("restaurant"));
        }
        let is = starts(&run);
        if is && !was {
            // The last whole cycle ends here.
            is_counting = step < steps_in(COUNTED - HOUR);
        }
        was = is;
        if !is_counting {
            continue;
        }
        let simulated = run.clock.simulated();
        let mut cables = simulated.electricity_passing();
        let flow = cables.find(|(it, _)| it.to_string() == cable.as_str());
        let power = flow.expect("the cable").1.power;
        let mut air = simulated.air_passing();
        let (_, passed) = air.find(|(it, _)| **it == fan).expect("the fan");
        // The fan adds its electricity to the air that comes from the condenser.
        let reports = simulated.heat_reports();
        let of_fan = reports
            .iter()
            .find(|it| it.part() == "plug-in-cabinet-1/condenser-fan");
        let from_condenser =
            passed.flow * AIR_HEAT_CAPACITY * (passed.start - run.room("restaurant"))
                + of_fan.expect("the fan").electricity();
        electricity += power * STEP.as_secs_f64();
        to_room += (from_condenser - run.case(PLUG_IN).taken.heat + 5.0) * STEP.as_secs_f64();
        hours += STEP.as_secs_f64() / 3600.0;
    }
    let without = without.join().expect("the other office");
    assert_eq!(with.len(), without.len());
    let warmer = with
        .iter()
        .zip(&without)
        .map(|(with, without)| with - without);
    let warmer = warmer.sum::<f64>() / with.len() as f64;
    println!(
        "in {hours:.1} h it used {:.0} W and warmed the room by {:.0} W. The room was {:.2} K warmer",
        electricity / hours / 3600.0,
        to_room / hours / 3600.0,
        warmer
    );
    assert!(electricity / hours / 3600.0 > 100.0);
    assert!((to_room / electricity - 1.0).abs() < 0.05);
    assert!(warmer > 0.1, "{warmer} K");
    assert!(run.case(PLUG_IN).goods < limits.at_most);
}

/// Criterion: a chilled cabinet can be connected to the office's refrigeration plant. It has the
/// propane of that then, which its valve and its coil take as well as CO₂.
#[test]
#[ignore = "it takes minutes: a day of the whole office"]
fn a_chilled_cabinet_works_with_the_plant_of_the_office() {
    let cabinet = "chilled-cabinet-1";
    let plant = "refrigeration-plant-1";
    let mut run = Run::office("summer");
    let equipment = from_library(
        run.building(),
        cabinet,
        "chilled-cabinet",
        "doors-125",
        "restaurant",
    );
    let done = run.ask(Command::Edit(Edit::Add {
        equipment,
        connections: vec![],
    }));
    assert_eq!(done, Ok(()));
    let ports = run
        .building()
        .connection_points(&id(cabinet))
        .expect("it is there");
    let best = |port: &str| {
        let port = ports.iter().find(|it| it.port.as_str() == port);
        port.expect("the port")
            .points
            .first()
            .expect("a place")
            .at
            .clone()
    };
    // The app connects it to these places. The plant has a pipe for chilled and one for frozen
    // goods, and only the first one suits it.
    let end = |port: &str| End {
        id: id(plant),
        port: id(port),
    };
    assert_eq!(best("gas"), end("chilled-gas"));
    assert_eq!(best("drain").port.as_str(), "drain");
    let ends = [
        ("liquid", end("liquid")),
        ("gas", end("chilled-gas")),
        ("drain", best("drain")),
    ];
    let ends = ends.map(|(port, to)| (id(port), to)).into();
    let done = run.ask(Command::Edit(Edit::ConnectTo {
        equipment: id(cabinet),
        ends,
    }));
    assert_eq!(done, Ok(()));
    let mut warmest = f64::NEG_INFINITY;
    for _ in 0..24 * 60 {
        run.run(MINUTE);
        let (goods, limits) = run.goods(cabinet);
        warmest = warmest.max(goods);
        assert!(goods <= limits.at_most, "{goods} °C");
        assert!(!run.is_on(&format!("{cabinet}/high-temperature-alarm")));
    }
    println!("the goods were {warmest:.1} °C at most");
    assert!(run.goods(cabinet).0 < 3.5, "{} °C", run.goods(cabinet).0);
    for alarm in ["chilled-high", "chilled-low", "frozen-high", "frozen-low"] {
        assert!(
            !run.is_on(&format!("{plant}/{alarm}-pressure-alarm")),
            "{alarm}"
        );
    }
}

/// The other half of the same criterion: what would mix two refrigerants is refused, and the
/// reason names both.
#[test]
fn a_cabinet_between_two_refrigerants_is_refused() {
    let mut run = Run::with(&[DAIRY, ISLAND]);
    let plant: Equipment = serde_json::from_value(json!({
        "id": "propane-plant", "name": "Propane plant", "type": "refrigeration-plant",
        "position": { "x_m": 30, "y_m": 20, "z_m": 0 },
        "sizes": {
            "chilled-displacement": { "value": 7.5, "unit": "m³/h" },
            "frozen-displacement": { "value": 14, "unit": "m³/h" },
            "condenser-power": { "value": 8, "unit": "kW" },
            "condenser-air-flow": { "value": 1000, "unit": "l/s" },
            "receiver-volume": { "value": 10, "unit": "l" },
            "charge": { "value": 3, "unit": "kg" },
        },
        "settings": {
            "chilled-setpoint": { "value": 2.7, "unit": "bar" },
            "frozen-setpoint": { "value": 0.8, "unit": "bar" },
            "high-setpoint": { "value": 8.8, "unit": "bar" },
        },
    }))
    .expect("equipment");
    let done = run.ask(Command::Edit(Edit::Add {
        equipment: plant,
        connections: vec![],
    }));
    assert_eq!(done, Ok(()));
    let air = |port: &str| {
        let to = End {
            id: id("outdoor"),
            port: id("air"),
        };
        (id(port), to)
    };
    let of_cabinet = |port: &str| End {
        id: id(DAIRY),
        port: id(port),
    };
    let done = run.ask(Command::Edit(Edit::ConnectTo {
        equipment: id("propane-plant"),
        ends: [
            air("outdoor-air"),
            air("exhaust-air"),
            (id("chilled-gas"), of_cabinet("gas")),
            (id("frozen-gas"), of_cabinet("gas")),
            (id("liquid"), of_cabinet("liquid")),
        ]
        .into(),
    }));
    let reason = done.expect_err("two refrigerants").to_string();
    println!("{reason}");
    for name in ["propane (R290)", "carbon dioxide (R744)"] {
        assert!(
            reason.to_lowercase().contains(&name.to_lowercase()),
            "{reason}"
        );
    }
    // Nothing has changed.
    run.run(MINUTE);
    assert!(run.clock.simulated().refrigerant_circuits().len() == 1);
}

/// The library offers each type in several lengths or kinds, and all of them can be built.
#[test]
fn every_version_can_be_placed() {
    let building = building_with(&[PLUG_IN], &library());
    for name in TYPES {
        let its_type = &building.types()[&id(name)];
        assert!(its_type.versions.len() >= 3, "{name}");
        for version in &its_type.versions {
            let mut run = Run::new(building.clone());
            let room = if name == "ceiling-cooler" {
                "chilled-storage"
            } else {
                "sales-floor"
            };
            let equipment = from_library(&building, "new-one", name, version.id.as_str(), room);
            let done = run.ask(Command::Edit(Edit::Add {
                equipment,
                connections: vec![],
            }));
            assert_eq!(done, Ok(()), "{}", version.name);
        }
    }
}

/// Criterion: all types are data and shared parts, without code for one type. The program knows
/// their files, and nothing else of them.
#[test]
fn no_code_names_a_type() {
    fn files(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                files(&path, found);
            } else if path.extension().is_some_and(|it| it == "rs") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    files(&repository().join("core/src"), &mut found);
    assert!(found.len() > 50);
    // This one has the list of the files.
    found.retain(|it| !it.ends_with("src/equipment.rs"));
    for path in found {
        let text = fs::read_to_string(&path).expect("a file");
        for name in TYPES {
            assert!(
                !text.contains(&format!("\"{name}\"")),
                "{}: {name}",
                path.display()
            );
        }
    }
    // They all have the same controller.
    let library = library();
    for name in TYPES {
        let controller = library[&id(name)]
            .controller
            .as_ref()
            .expect("a controller");
        let first = serde_json::to_value(controller.functions[0].function_type).expect("a name");
        assert_eq!(first, "cabinet", "{name}");
    }
}

/// Mistakes in the new parts of the format are found, and say where they are.
#[test]
fn mistakes_in_a_description_are_found() {
    type Change = fn(&mut Json);
    let mistakes: [(&str, Change, &str); 9] = [
        (
            "two cases",
            |json| {
                let mut case = json["body"][3].clone();
                assert_eq!(case["type"], "display-case");
                case["id"] = json!("other");
                json["body"].as_array_mut().expect("a list").push(case);
            },
            "body[3].type",
        ),
        (
            "a blind without a case",
            |json| {
                json["body"][3] =
                    json!({ "id": "case", "type": "night-blind", "paths": {}, "sizes": {} });
            },
            "body[3].type",
        ),
        (
            "nothing times a length",
            |json| json["body"][0]["sizes"]["kvs"]["times"] = json!(0),
            "body[0].sizes.kvs.times",
        ),
        (
            "too much for the longest one",
            |json| json["body"][0]["sizes"]["kvs"]["times"] = json!(1000),
            "body[0].sizes.kvs.size",
        ),
        (
            "a version with a size that nobody knows",
            |json| json["versions"][0]["sizes"]["colour"] = json!({ "value": 1 }),
            "versions[0].sizes.colour",
        ),
        (
            "a version that is too long",
            |json| json["versions"][0]["sizes"]["length"]["value"] = json!(99),
            "versions[0].sizes.length.value",
        ),
        (
            "a sensor that a number breaks",
            |json| json["sensors"][0]["broken_when"] = json!("air-setpoint"),
            "sensors[0].broken_when.setting",
        ),
        (
            "a defrost status with two states",
            |json| {
                for it in json["points"].as_array_mut().expect("a list") {
                    if it["status"]["id"] == "defrost" {
                        it["status"]["kind"]["number"]["states"] = json!(["Off", "On"]);
                        it["status"]["kind"]["number"]["max"] = json!(2);
                    }
                }
            },
            "controller.functions[0].writes.defrost",
        ),
        (
            "the doors of a fan",
            |json| json["sensors"][5]["measures"]["case-doors"]["part"] = json!("fan"),
            "sensors[5].measures.case-doors.part",
        ),
    ];
    assert!(changed("chilled-cabinet", |_| ()).is_ok());
    for (what, change, field) in mistakes {
        let problems = changed("chilled-cabinet", change).expect_err(what);
        let fields: Vec<_> = problems.iter().map(|it| it.field.as_str()).collect();
        assert!(fields.contains(&field), "{what}: {problems:#?}");
    }
}
