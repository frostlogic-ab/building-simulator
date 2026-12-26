//! The chiller with its cold water tank and its dry cooler, and a cooling load of the tests.
//!
//! ```text
//!   dry-cooler-1 ══ brine ══ chiller-1 ══ buffer-tank-1 ══ load-1 ══ warm-water-1
//!        │                       │              │
//!     group 10                group 3        group 3        of main-board-1
//! ```

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{library, load};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Problem, file};
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(path: &Path) -> Json {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).expect("JSON")
}

fn quantity(value: f64, unit: &str) -> Json {
    json!({ "value": value, "unit": unit })
}

fn unit(id: &str, equipment_type: &str) -> Json {
    json!({
        "id": id,
        "name": id,
        "type": equipment_type,
        "position": { "x_m": 1, "y_m": 1, "z_m": 1 },
    })
}

/// A piece of equipment of a built-in type with its defaults.
fn usual(id: &str, equipment_type: &str) -> Json {
    let file = format!("equipment/{equipment_type}/equipment.json");
    let defaults = read_json(&repository().join(file))["defaults"].take();
    let mut unit = unit(id, equipment_type);
    for values in ["sizes", "settings"] {
        if defaults[values].is_object() {
            unit[values] = defaults[values].clone();
        }
    }
    unit
}

/// The main switchboard of the office, with 16 A in its groups 3 and 10.
fn main_board() -> Json {
    let office = read_json(&repository().join("templates/office/equipment.json"));
    let mut equipment = office["equipment"].as_array().expect("a list").iter();
    let board = equipment.find(|it| it["id"] == "main-board-1");
    let mut board = board.expect("a switchboard").clone();
    board.as_object_mut().expect("an object").remove("room");
    board
}

fn connection(id: &str, medium: &str, from: &str, to: &str, sizes: Json) -> Json {
    let end = |it: &str| {
        let (id, port) = it.split_once('/').expect("an end");
        json!({ "id": id, "port": port })
    };
    json!({ "id": id, "medium": medium, "from": end(from), "to": end(to), "sizes": sizes })
}

fn building() -> Building {
    let mut library = library();
    let fixture = repository().join("core/tests/fixtures/cooling-load");
    let (id, load_type) = load(&fixture).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    library.insert(id, load_type);

    let mut warm = unit("warm-water-1", "heat-source");
    warm["settings"] = json!({
        "supply-temperature": quantity(40.0, "°C"),
        "pressure": quantity(20.0, "kPa"),
    });
    let equipment = [
        main_board(),
        usual("chiller-1", "chiller"),
        usual("buffer-tank-1", "buffer-tank"),
        usual("dry-cooler-1", "dry-cooler"),
        unit("load-1", "cooling-load"),
        warm,
    ];
    let pipe = |id: &str, from: &str, to: &str, length: f64| {
        let sizes = json!({ "length": quantity(length, "m"), "diameter": quantity(50.0, "mm") });
        connection(id, "water", from, to, sizes)
    };
    let duct = |id: &str, from: &str, to: &str| {
        let sizes = json!({ "length": quantity(0.3, "m"), "diameter": quantity(1400.0, "mm") });
        connection(id, "air", from, to, sizes)
    };
    let cable = |id: &str, from: &str, to: &str| {
        let sizes = json!({
            "length": quantity(20.0, "m"),
            "cross-section": quantity(2.5, "mm²"),
        });
        connection(id, "electricity", from, to, sizes)
    };
    let connections = [
        duct("cooler-in", "outdoor/air", "dry-cooler-1/outdoor-air"),
        duct("cooler-out", "dry-cooler-1/exhaust-air", "outdoor/air"),
        pipe(
            "brine-1",
            "chiller-1/brine-out",
            "dry-cooler-1/brine-in",
            25.0,
        ),
        pipe(
            "brine-2",
            "dry-cooler-1/brine-out",
            "chiller-1/brine-back",
            25.0,
        ),
        pipe(
            "tank-1",
            "chiller-1/cold-water-out",
            "buffer-tank-1/from-chiller",
            3.0,
        ),
        pipe(
            "tank-2",
            "buffer-tank-1/to-chiller",
            "chiller-1/cold-water-back",
            3.0,
        ),
        pipe(
            "load-1",
            "buffer-tank-1/cold-water-supply",
            "load-1/cold-in",
            10.0,
        ),
        pipe(
            "load-2",
            "load-1/cold-out",
            "buffer-tank-1/cold-water-return",
            10.0,
        ),
        pipe("warm-1", "warm-water-1/supply", "load-1/warm-in", 2.0),
        pipe("warm-2", "load-1/warm-out", "warm-water-1/return", 2.0),
        cable("board", "electricity-supply-1/out", "main-board-1/supply"),
        cable("chiller", "main-board-1/group-3", "chiller-1/power"),
        cable("tank", "main-board-1/group-3", "buffer-tank-1/power"),
        cable("cooler", "main-board-1/group-10", "dry-cooler-1/power"),
    ];

    let from = repository().join("buildings/one-room");
    let folder = TempDir::new().expect("a temporary folder");
    for file in ["building.json", "constructions.json", "rooms.json"] {
        fs::copy(from.join(file), folder.path().join(file)).expect("a copy");
    }
    for (list, new) in [
        ("equipment", equipment.to_vec()),
        ("connections", connections.to_vec()),
    ] {
        let name = format!("{list}.json");
        let mut json = read_json(&from.join(&name));
        json[list].as_array_mut().expect("a list").extend(new);
        fs::write(folder.path().join(name), json.to_string()).expect("a file");
    }
    file::load(folder.path(), &library).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// The plant at `outdoors`, in °C, with a load in % of 26 kW.
    fn new(outdoors: f64, load: f64) -> Self {
        let clock = Simulation::start(building());
        clock.control().set_mode(Mode::Batch);
        let run = Self { clock };
        run.set_outdoors(outdoors);
        run.set_load(load);
        run
    }

    fn send(&self, command: Command) {
        let answer = Box::new(|outcome: Result<(), _>| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
    }

    fn set_outdoors(&self, temperature: f64) {
        self.send(Command::ChangePhysically {
            point: point("outdoor/temperature"),
            value: Value::Number(temperature),
        });
    }

    fn switch(&self, breaker: &str, on: bool) {
        self.send(Command::ChangePhysically {
            point: point(breaker),
            value: Value::Switch(on),
        });
    }

    fn write(&self, to: &str, value: Value) {
        self.send(Command::Write {
            who: Sender::You,
            point: point(to),
            value,
        });
    }

    /// The pump of the load gives a little more than its 26 kW at full speed.
    fn set_load(&self, percent: f64) {
        self.write("load-1/load", Value::Number(0.95 * percent));
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// The true value.
    fn is(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.true_value) {
            Some(Value::Number(number)) => number,
            other => panic!("{id} is {other:?}"),
        }
    }

    fn reports(&self, id: &str) -> bool {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.measured) {
            Some(Value::Switch(is_on)) => is_on,
            other => panic!("{id} is {other:?}"),
        }
    }

    /// The seconds until `is_so`, looked at once a second.
    #[track_caller]
    fn seconds_until(&mut self, most: u32, is_so: impl Fn(&Self) -> bool) -> u32 {
        for second in 0..most {
            if is_so(self) {
                return second;
            }
            self.run(SECOND);
        }
        panic!("not within {most} s");
    }

    fn turns(&self) -> bool {
        self.is("chiller-1/compressor") > 0.0
    }

    /// Runs for `time`, and looks once a second.
    fn watch(&mut self, time: Duration) -> Watched {
        let seconds = time.as_secs() as u32;
        let mut seen = Watched {
            coldest: f64::INFINITY,
            warmest: f64::NEG_INFINITY,
            warmest_back: f64::NEG_INFINITY,
            coldest_back: f64::INFINITY,
            load: 0.0,
            power: 0.0,
            condensing: 0.0,
            starts: Vec::new(),
        };
        let mut turned = self.turns();
        for second in 0..seconds {
            self.run(SECOND);
            let (supply, back) = (self.is("load-1/supply"), self.is("load-1/return"));
            seen.coldest = seen.coldest.min(supply);
            seen.warmest = seen.warmest.max(supply);
            seen.coldest_back = seen.coldest_back.min(back);
            seen.warmest_back = seen.warmest_back.max(back);
            // A litre of water, 1 K warmer, is 4.17 kJ.
            let share = 1.0 / f64::from(seconds);
            seen.load += self.is("load-1/flow") * (back - supply) * 4.17 * share;
            seen.power += self.is("chiller-1/power") * share;
            seen.condensing += self.is("chiller-1/condensing-pressure") * share;
            if self.turns() && !turned {
                seen.starts.push(second);
            }
            turned = self.turns();
            for alarm in ALARMS {
                assert!(!self.reports(alarm), "{alarm} after {second} s");
            }
        }
        seen
    }
}

/// What the building got, and what the chiller did for that. Pressures and power are means.
#[derive(Debug)]
struct Watched {
    /// Of the water to the building, in °C.
    coldest: f64,
    warmest: f64,
    /// Of the water from there.
    coldest_back: f64,
    warmest_back: f64,
    /// kW.
    load: f64,
    power: f64,
    /// bar.
    condensing: f64,
    /// When the compressor started, in s.
    starts: Vec<u32>,
}

impl Watched {
    #[track_caller]
    fn assert_steady(&self) {
        let is_near = |it: f64| (it - SETPOINT).abs() <= 1.0;
        assert!(is_near(self.coldest) && is_near(self.warmest), "{self:?}");
        for pair in self.starts.windows(2) {
            assert!(pair[1] - pair[0] >= BETWEEN_STARTS, "{self:?}");
        }
    }
}

/// In °C, as the chiller has it at first.
const SETPOINT: f64 = 14.5;
/// The shortest run and the shortest rest together, in s: at most 6 starts in an hour.
const BETWEEN_STARTS: u32 = 600;
const REST: u32 = 300;
/// The chiller needs so long until its controller works, in s.
const START_TIME: u32 = 20;

const ALARMS: [&str; 2] = [
    "chiller-1/high-pressure-alarm",
    "chiller-1/low-pressure-alarm",
];

const MAIN: &str = "main-board-1/main-breaker";
const CHILLER: &str = "main-board-1/breaker-3";
const DRY_COOLER: &str = "main-board-1/breaker-10";

/// From less than 20 to 100% of the 26 kW, on a mild and on the hottest day.
#[test]
fn it_holds_the_cold_water_at_every_load() {
    let holds = |outdoors: f64, load: f64| {
        let mut run = Run::new(outdoors, load);
        // Everything has 20 °C at first.
        run.run(HOUR);
        let seen = run.watch(2 * HOUR);
        println!("{outdoors} °C, {load}%: {seen:.2?}");
        seen.assert_steady();
        let expected = 0.26 * load;
        let is_load = (seen.load / expected - 1.0).abs() < 0.1;
        assert!(is_load, "{expected} kW: {seen:?}");
        assert!(
            seen.coldest_back > 17.0 && seen.warmest_back < 18.0,
            "{seen:?}"
        );
    };
    thread::scope(|scope| {
        for (outdoors, load) in [
            (15.0, 18.0),
            (31.0, 20.0),
            (15.0, 30.0),
            (31.0, 40.0),
            (15.0, 60.0),
            (31.0, 80.0),
            (15.0, 100.0),
            (31.0, 100.0),
        ] {
            scope.spawn(move || holds(outdoors, load));
        }
    });
}

#[test]
fn it_follows_a_load_that_jumps() {
    let mut run = Run::new(20.0, 100.0);
    run.run(HOUR);
    for load in [20.0, 100.0, 40.0] {
        run.set_load(load);
        let seen = run.watch(HOUR);
        println!("{load}%: {seen:.2?}");
        seen.assert_steady();
    }
}

#[test]
fn it_runs_also_on_the_coldest_day() {
    let mut run = Run::new(-13.3, 50.0);
    run.run(HOUR);
    run.watch(HOUR).assert_steady();
    // The fans hardly turn, and keep the brine warm enough for the expansion valve.
    let brine = run.is("dry-cooler-1/brine-out");
    assert!((brine - 25.0).abs() < 1.0, "{brine} °C");
    assert!(run.is("dry-cooler-1/fans") < 20.0);
}

#[test]
fn a_warmer_day_takes_more_power_for_the_same_cooling() {
    let [mild, warm, hot] = [20.0, 26.0, 31.0].map(|outdoors| {
        let mut run = Run::new(outdoors, 80.0);
        run.run(HOUR);
        let seen = run.watch(HOUR);
        println!("{outdoors} °C: {seen:.2?}");
        seen
    });
    for (colder, warmer) in [(&mild, &warm), (&warm, &hot)] {
        assert!((warmer.load / colder.load - 1.0).abs() < 0.01);
        assert!(warmer.condensing > colder.condensing + 1.0);
        assert!(warmer.power > 1.1 * colder.power);
    }
    // Between a good and a poor machine of this size.
    let factor = hot.load / hot.power;
    assert!((2.5..4.5).contains(&factor), "{factor}");
}

#[test]
fn the_high_pressure_protection_stops_it_when_the_dry_cooler_has_no_power() {
    let mut run = Run::new(25.0, 100.0);
    run.run(HOUR);
    run.switch(DRY_COOLER, false);
    let tripped = |it: &Run| it.reports("chiller-1/high-pressure-alarm");
    let seconds = run.seconds_until(1800, tripped);
    println!("tripped after {seconds} s");
    assert!(run.is("chiller-1/condensing-pressure") > 19.0);
    // It has a travel time of 10 s.
    run.run(10 * SECOND);
    assert!(!run.turns());
    let highest = run.is("chiller-1/condensing-pressure");
    assert!(highest < 22.0, "{highest} bar");
    // It stays off, also with power, until someone has seen it.
    run.switch(DRY_COOLER, true);
    run.run(HOUR / 2);
    assert!(tripped(&run) && !run.turns());
    assert!(run.is("load-1/supply") > 17.0);

    run.write("chiller-1/alarm-acknowledge", Value::Switch(true));
    run.run(MINUTE);
    assert!(!tripped(&run) && run.turns());
    run.run(HOUR);
    run.watch(HOUR).assert_steady();
}

/// Of the whole building, and only of the chiller.
#[test]
fn it_starts_by_itself_when_the_power_comes_back() {
    let comes_back = |breaker: &str, load: f64, outage: Duration| {
        let mut run = Run::new(28.0, load);
        run.run(HOUR);
        run.seconds_until(1800, Run::turns);
        run.switch(breaker, false);
        run.run(outage);
        assert!(!run.turns());
        assert_eq!(run.is("chiller-1/power"), 0.0);

        run.switch(breaker, true);
        // `watch` sees to it that no protection trips.
        let seen = run.watch(2 * HOUR);
        let start = seen.starts[0];
        println!("{breaker}, {load}%, {outage:?}: starts after {start} s");
        let rested = START_TIME + REST;
        assert!((rested - 2..rested + 5).contains(&start), "{start} s");
        for pair in seen.starts.windows(2) {
            assert!(pair[1] - pair[0] >= BETWEEN_STARTS, "{seen:?}");
        }
        run.watch(HOUR).assert_steady();
    };
    thread::scope(|scope| {
        scope.spawn(|| comes_back(MAIN, 100.0, 15 * SECOND));
        scope.spawn(|| comes_back(MAIN, 60.0, 2 * HOUR));
        scope.spawn(|| comes_back(CHILLER, 100.0, 10 * MINUTE));
    });
}

#[test]
fn it_loads_its_breaker() {
    let mut run = Run::new(31.0, 100.0);
    run.run(HOUR);
    let current = |run: &Run| run.is("main-board-1/current-l1");
    let power = |run: &Run| run.is("main-board-1/power");
    let (current_before, power_before) = (current(&run), power(&run));
    let compressor = run.is("chiller-1/power");
    run.switch(CHILLER, false);
    run.run(SECOND);
    let (less_current, less_power) = (current_before - current(&run), power_before - power(&run));
    println!("{less_power:.2} kW and {less_current:.1} A, of which {compressor:.2} kW compressor");
    // The rest is for the two pumps and the electronics.
    assert!(
        (0.2..1.0).contains(&(less_power - compressor)),
        "{less_power} kW"
    );
    // 3 · 230 V · 0.95
    let expected = less_power * 1000.0 / 655.5;
    assert!((less_current - expected).abs() < 1.0, "{less_current} A");
    // It has not tripped the breaker of 16 A, so it was at its limit at most.
    assert!((10.0..16.0).contains(&less_current), "{less_current} A");
}

#[test]
fn the_network_sets_the_cold_water_and_switches_it_off() {
    let mut run = Run::new(20.0, 50.0);
    run.write("chiller-1/cold-water-setpoint", Value::Number(12.0));
    run.run(2 * HOUR);
    let supply = run.is("load-1/supply");
    assert!((supply - 12.0).abs() < 1.0, "{supply} °C");

    run.write("chiller-1/auto", Value::Switch(false));
    run.run(MINUTE);
    for motor in [
        "compressor",
        "expansion-valve",
        "cold-water-pump",
        "brine-pump",
    ] {
        assert_eq!(run.is(&format!("chiller-1/{motor}")), 0.0, "{motor}");
    }
    // No brine flows any more, so the fans stop too.
    run.run(MINUTE);
    assert_eq!(run.is("dry-cooler-1/fans"), 0.0);
    // The cold water at the bottom of the tank is used up first.
    let layers = run.is("buffer-tank-1/top") - run.is("buffer-tank-1/bottom");
    assert!(layers > 1.0, "{layers} K");
}

#[test]
fn the_heat_of_the_plant_adds_up() {
    let mut run = Run::new(25.0, 40.0);
    run.run(10 * MINUTE);
    assert_balance(&mut run.clock, HOUR);
}

/// All of it: the layers of the tank, the propane and what the controllers remember.
#[test]
fn it_goes_on_from_a_saved_moment() {
    let mut whole = Run::new(25.0, 30.0);
    whole.run(HOUR + 20 * MINUTE);
    let now = whole.clock.control().status().now;
    let moment = whole.clock.simulated().save_moment(now);
    let clock = Simulation::start_from(building(), &moment).expect("the same building");
    clock.control().set_mode(Mode::Batch);
    let mut again = Run { clock };
    whole.run(HOUR);
    again.run(HOUR);
    for id in [
        "load-1/supply",
        "buffer-tank-1/top",
        "chiller-1/compressor",
        "chiller-1/condensing-pressure",
        "dry-cooler-1/fans",
    ] {
        assert_eq!(whole.is(id), again.is(id), "{id}");
    }
}

#[test]
fn a_description_with_mistakes_is_refused() {
    type Change = fn(&mut Json);
    let cases: [(&str, Change, &str, &str); 4] = [
        (
            "buffer-tank",
            |it| it["sensors"][0]["measures"]["tank-temperature"]["height_percent"] = json!(120),
            "sensors[0].measures.tank-temperature.height_percent",
            "must be from 0, the bottom, to 100, the top",
        ),
        (
            "buffer-tank",
            |it| it["body"][0]["type"] = json!("tank"),
            "sensors[0].measures.tank-temperature.part",
            "\"tank\" is not a tank with layers",
        ),
        (
            "dry-cooler",
            |it| {
                let reads = &mut it["controller"]["functions"][0]["reads"];
                drop(reads.as_object_mut().expect("an object").remove("flow"));
            },
            "controller.functions[0].values.least-flow",
            "\"flow\" and \"least-flow\" only work together",
        ),
        (
            "chiller",
            |it| {
                let values = &mut it["controller"]["functions"][3]["values"];
                drop(
                    values
                        .as_object_mut()
                        .expect("an object")
                        .remove("stopped-below"),
                );
            },
            "controller.functions[3].values.stopped-below",
            "\"compressor\" and \"stopped-below\" only work together",
        ),
    ];
    for (name, change, field, message) in cases {
        let file = format!("equipment/{name}/equipment.json");
        let mut json = read_json(&repository().join(file));
        change(&mut json);
        let folder = TempDir::new().expect("a temporary folder");
        let folder = folder.path().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
        let problems = load(&folder).expect_err("it should be refused");
        let is_there = |it: &Problem| it.field == field && it.message.contains(message);
        assert!(problems.iter().any(is_there), "{field}: {problems:#?}");
    }
}
