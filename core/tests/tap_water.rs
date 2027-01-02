//! Cold and hot tap water: the street, the hot water station, the circulation and the taps,
//! in `buildings/tap-water`.

mod common;

use std::fs;
use std::path::Path;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, file};
use bsim_core::physics::network::{BranchId, Passing};
use bsim_core::physics::water_network::LITRE_PER_SECOND;
use bsim_core::points::{Sender, Values};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::Value as Json;
use tempfile::TempDir;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// The building with changes to its files.
fn building(change: impl Fn(&str, &mut Json)) -> Building {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/tap-water");
    let copy = TempDir::new().expect("a temporary folder");
    for name in [
        "building.json",
        "rooms.json",
        "constructions.json",
        "equipment.json",
        "connections.json",
    ] {
        let text = fs::read_to_string(folder.join(name)).expect("a file");
        let mut json = serde_json::from_str(&text).expect("JSON");
        change(name, &mut json);
        fs::write(copy.path().join(name), json.to_string()).expect("a file");
    }
    file::load(copy.path(), &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn of_station(point: &str) -> String {
    format!("hot-water-station-1/{point}")
}

struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// At midnight on a Monday, with everything at 20 °C.
    fn new() -> Self {
        Self::with(|_, _| ())
    }

    /// The same after a change of the files of the building.
    fn with(change: impl Fn(&str, &mut Json)) -> Self {
        let clock = Simulation::start(building(change));
        clock.control().set_mode(Mode::Batch);
        Self { clock }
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
            point: point.parse().expect("a point"),
            value: Value::Number(value),
        });
    }

    /// Opens or shuts something by hand.
    fn turn(&mut self, point: &str, is_open: bool) {
        self.change(Command::ChangePhysically {
            point: point.parse().expect("a point"),
            value: Value::Switch(is_open),
        });
    }

    fn values(&self, point: &str) -> Values {
        let id = point.parse().expect("a point");
        let values = self.clock.simulated().points().values(&id);
        values.unwrap_or_else(|| panic!("no {point}"))
    }

    fn truth(&self, point: &str) -> f64 {
        number(self.values(point).true_value)
    }

    fn measured(&self, point: &str) -> f64 {
        number(self.values(point).measured)
    }

    fn passing(&self, branch: &str) -> Passing {
        let mut passing = self.clock.simulated().water_passing();
        let found = passing.find(|(id, _)| id.to_string() == branch);
        found.unwrap_or_else(|| panic!("no {branch}")).1
    }

    /// What passes a pipe or a path of a part now, in l/s.
    fn flow(&self, branch: &str) -> f64 {
        self.passing(branch).flow / LITRE_PER_SECOND
    }

    /// The water that leaves through all taps now, in l/s.
    fn leaving_taps(&self) -> f64 {
        let passing = self.clock.simulated().water_passing();
        let taps = passing.filter(|(id, _)| match id {
            BranchId::Inside { equipment, .. } => equipment.as_str().starts_with("taps-"),
            BranchId::Connection(_) | BranchId::Opening { .. } => false,
        });
        taps.map(|(_, it)| it.flow / LITRE_PER_SECOND).sum()
    }
}

#[track_caller]
fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    let off = (actual - expected).abs();
    assert!(
        off <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

#[track_caller]
fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is not a number"),
    }
}

/// How warm hot water must be at the taps and everywhere in the circulation, in °C: Boverket,
/// BFS 2024:8, chapter 8, section 6.
const HOT: f64 = 50.0;

/// The taps of the second group are 40 m of pipe away from the station, and those of the
/// first group 15 m.
const FAR: [&str; 3] = ["taps-2/kitchen", "taps-2/basin", "taps-2/toilet"];
const FARTHEST: &str = "taps-2/basin";

/// Everything that comes in from the street and runs out of the taps in a day.
#[test]
fn the_meter_agrees_with_the_water_that_leaves_the_taps() {
    // What equipment/hot-water-station says of its water meter.
    const STATED_ERROR: f64 = 0.02;
    let mut run = Run::new();
    let (mut entered, mut left) = (0.0, 0.0);
    for _ in 0..steps_in(24 * HOUR) {
        run.run(STEP);
        entered += run.flow("water-main-pipe") * STEP.as_secs_f64();
        left += run.leaving_taps() * STEP.as_secs_f64();
    }
    // The mass balance of the building: water does not take room anywhere in it.
    assert_close(entered, left, 0.005 * left);

    let metered = run.measured(&of_station("volume")) * 1000.0;
    println!("measured: {metered:.1} l at the meter, {left:.1} l at the taps");
    assert_close(metered, left, STATED_ERROR * left);
    // It measures, and does not know the truth.
    assert!((metered - left).abs() > 1e-5 * left);
    // 25 people for 12 hours: a kitchen tap once, and a basin and a toilet three times each.
    // Assumption: about 18 l for each of them, and more where the pressure is higher than the
    // one that the taps are built for.
    let each = left / 25.0;
    assert!((15.0..25.0).contains(&each), "{each} l for each person");
}

#[test]
fn heat_in_and_out_add_up_over_a_day() {
    assert_balance(&mut Run::new().clock, 24 * HOUR);
}

/// How long it takes at night until warm water comes out of the farthest tap, in s.
fn wait_for_warm_water(circulates: bool) -> u64 {
    let mut run = Run::new();
    if !circulates {
        run.write(&of_station("pump-speed-setpoint"), 0.0);
    }
    run.run(5 * HOUR);
    run.turn(FARTHEST, true);
    let mut seconds = 0;
    while run.truth("taps-2/hot-water") < HOT {
        run.run(SECOND);
        seconds += 1;
        assert!(seconds < 1800, "it stays cold");
    }
    seconds
}

#[test]
fn circulation_brings_warm_water_to_the_farthest_tap_at_once() {
    // Assumption: nobody wants to wait longer. Boverket gives no number for offices.
    const AT_ONCE: u64 = 10;
    let with = wait_for_warm_water(true);
    let without = wait_for_warm_water(false);
    println!("measured: {with} s with circulation, and {without} s without");
    assert!(with <= AT_ONCE, "{with} s");
    assert!(without > 5 * AT_ONCE, "{without} s");
}

#[test]
fn the_water_is_hot_enough_all_day_and_never_scalds() {
    let mut run = Run::new();
    run.run(2 * HOUR);
    let (mut back, mut coldest, mut hottest) = (f64::INFINITY, f64::INFINITY, 0.0_f64);
    for _ in 0..24 * 3600 {
        run.run(SECOND);
        back = back.min(run.truth(&of_station("circulation")));
        // Where the short pipe to the farthest taps begins.
        let at_taps = run.passing("hot-pipe-2").end;
        coldest = coldest.min(at_taps);
        hottest = hottest.max(at_taps);
    }
    println!("measured: {coldest:.1} to {hottest:.1} °C at the taps, and {back:.1} °C back");
    assert!(back >= HOT, "{back} °C comes back");
    assert!(coldest >= HOT, "{coldest} °C at the taps");
    // Boverket allows 60 °C where it comes out, which is after some cold water is mixed in.
    assert!(hottest <= 61.0, "{hottest} °C at the taps");
}

#[test]
fn hot_water_cools_when_the_district_heating_is_shut() {
    let mut run = Run::new();
    run.run(2 * HOUR);
    assert!(run.truth(&of_station("circulation")) >= HOT);
    run.turn("district-valve/open", false);
    run.turn(FARTHEST, true);
    run.run(10 * MINUTE);
    let cold = run.truth("taps-2/hot-water");
    assert!(cold < 15.0, "{cold} °C at the taps");
    run.turn(FARTHEST, false);
    run.run(10 * MINUTE);
    // This is what the alarm of a BMS looks at.
    assert!(run.measured(&of_station("circulation")) < HOT);
    run.turn("district-valve/open", true);
    run.run(30 * MINUTE);
    assert!(run.measured(&of_station("circulation")) >= HOT);
}

#[test]
fn a_large_draw_lowers_the_pressure_at_the_other_taps() {
    let mut run = Run::new();
    run.run(2 * HOUR);
    let still = run.truth("taps-1/pressure");
    // That of the street, with nothing lost on the way.
    assert_close(still, 400.0, 0.1);
    run.turn("taps-1/basin", true);
    let (alone, flow) = (run.truth("taps-1/pressure"), run.flow("taps-1/basin/cold"));
    assert!(alone < still);
    for it in FAR {
        run.turn(it, true);
    }
    let (shared, less) = (run.truth("taps-1/pressure"), run.flow("taps-1/basin/cold"));
    println!("measured: {alone:.0} kPa alone, and {shared:.0} kPa with the others");
    assert!(shared < alone - 10.0, "{alone} to {shared} kPa");
    assert!(less < flow, "{flow} to {less} l/s");
    // The flow follows the root of the pressure at the tap.
    assert_close(less / flow, (shared / alone).sqrt(), 0.01);
}

#[test]
fn a_shut_supply_valve_stops_the_water() {
    let mut run = Run::new();
    run.run(2 * HOUR);
    run.turn(&of_station("supply-valve"), false);
    run.turn("taps-1/kitchen", true);
    run.run(MINUTE);
    assert_close(run.leaving_taps(), 0.0, 1e-9);
    assert_close(run.truth("taps-2/pressure"), 0.0, 1e-3);
    assert_eq!(run.measured(&of_station("flow")), 0.0);
    // What is in the pipes still goes round.
    assert!(run.flow("circulation-pipe") > 0.05);
    run.turn(&of_station("supply-valve"), true);
    assert!(run.leaving_taps() > 0.1);
}

/// Without its check valve, cold water would take the short way through the pump.
#[test]
fn no_cold_water_comes_the_wrong_way_through_the_circulation() {
    let mut run = Run::new();
    run.write(&of_station("pump-speed-setpoint"), 0.0);
    run.run(MINUTE);
    for it in FAR {
        run.turn(it, true);
    }
    let taken = run.flow("taps-2/basin/hot") + run.flow("taps-2/kitchen/hot");
    assert!(taken > 0.1);
    let back = -run.flow("circulation-pipe");
    assert!((0.0..1e-3 * taken).contains(&back), "{back} l/s");
}

#[test]
fn people_use_the_taps_while_they_are_there() {
    let mut run = Run::new();
    let mut litres = |hours: u32| {
        let mut sum = 0.0;
        for _ in 0..steps_in(hours * HOUR) {
            run.run(STEP);
            sum += run.leaving_taps() * STEP.as_secs_f64();
        }
        sum
    };
    // From midnight on a Monday. The room is in use from 7 to 19.
    let (night, morning, afternoon, evening) = (litres(7), litres(6), litres(6), litres(5));
    assert_eq!(night, 0.0);
    assert!(morning > 100.0, "{morning} l");
    assert!((afternoon / morning - 1.0).abs() < 0.1, "{afternoon} l");
    // Who is at a tap at 19 only finishes.
    assert!(evening < 10.0, "{evening} l");
}

/// The network gives from 100 to 600 kPa, and is hottest in the coldest weather.
#[test]
fn the_hot_water_settles_after_a_draw_whatever_the_district_heating_gives() {
    // With the least pressure and in summer, it gives what it is built for, which is 55 °C.
    let cases = [
        (100.0, 20.0, 54.5),
        (200.0, -5.0, 57.0),
        (600.0, -15.0, 57.0),
    ];
    for (pressure, outdoor, coldest) in cases {
        let mut run = Run::with(|name, json| match name {
            "equipment.json" => {
                let heating = &mut json["equipment"][1]["settings"];
                heating["pressure"]["value"] = pressure.into();
            }
            "building.json" => json["settings"]["outdoor-temperature"]["value"] = outdoor.into(),
            _ => {}
        });
        run.run(2 * HOUR);
        let draws = ["taps-1/kitchen", "taps-2/kitchen", "taps-1/basin"];
        for is_open in [true, false] {
            for it in draws {
                run.turn(it, is_open);
            }
            run.run(4 * MINUTE);
            for _ in 0..120 {
                run.run(SECOND);
                let hot = run.truth(&of_station("hot-water"));
                assert!((coldest..61.0).contains(&hot), "{hot} °C at {pressure} kPa");
            }
        }
    }
}

#[test]
fn a_saved_moment_goes_on_in_the_middle_of_a_draw() {
    let mut run = Run::new();
    run.run(9 * HOUR);
    while run.leaving_taps() == 0.0 {
        run.run(STEP);
    }
    let now = run.clock.control().status().now;
    let moment = run.clock.simulated().save_moment(now);
    let clock = Simulation::start_from(building(|_, _| ()), &moment).expect("a moment that fits");
    clock.control().set_mode(Mode::Batch);
    let mut again = Run { clock };
    for _ in 0..steps_in(20 * MINUTE) {
        run.run(STEP);
        again.run(STEP);
        assert_eq!(run.leaving_taps(), again.leaving_taps());
    }
    for point in ["hot-water", "circulation", "control-valve", "volume"] {
        let point = of_station(point);
        assert_eq!(run.measured(&point), again.measured(&point), "{point}");
    }
}
