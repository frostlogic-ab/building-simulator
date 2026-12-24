//! The controller of the air handling unit, with its unit in `buildings/one-room`.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{Library, library, load};
use bsim_core::model::file;
use bsim_core::model::values::Value;
use bsim_core::points::{Change, Decider, PointId, Sender, Values, What};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value as Json, json};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The building at work. Points of the unit are named without `ahu-1/`.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// At −10 °C outdoors, with everything standing still and the unit in Auto.
    fn new() -> Self {
        Self::with(&library())
    }

    fn with(library: &Library) -> Self {
        let folder = repository().join("buildings/one-room");
        let building = file::load(&folder, library).expect("one-room should be valid");
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    /// The same after `time`.
    fn after(time: Duration) -> Self {
        let mut run = Self::new();
        run.run(time);
        run
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// Looks after each second of `time`.
    fn watch(&mut self, time: Duration, mut look: impl FnMut(&Self)) {
        for _ in 0..time.as_secs() {
            self.run(SECOND);
            look(self);
        }
    }

    fn send(&self, command: Command) {
        let text = format!("{command:?}");
        let answer = Box::new(move |outcome: Result<(), _>| {
            outcome.unwrap_or_else(|refused| panic!("{text}: {refused}"));
        });
        self.clock.control().send(Request::Change(command, answer));
    }

    /// Writes as a program on the network.
    fn write(&self, id: &str, value: Value) {
        self.send(Command::Write {
            who: Sender::Address("192.0.2.7:5000".parse().expect("an address")),
            point: point(id),
            value,
        });
    }

    fn set_hand(&self, id: &str, percent: f64) {
        let value = Value::Number(percent);
        self.send(Command::SetHand {
            point: point(id),
            value,
        });
    }

    fn set_auto(&self, id: &str) {
        self.send(Command::SetAuto { point: point(id) });
    }

    fn open_heating(&self, is_open: bool) {
        self.send(Command::ChangePhysically {
            point: "shut-off-valve-1/open".parse().expect("a point"),
            value: Value::Switch(is_open),
        });
    }

    fn set_outdoors(&self, temperature: f64) {
        self.send(Command::ChangePhysically {
            point: "outdoor/temperature".parse().expect("a point"),
            value: Value::Number(temperature),
        });
    }

    /// Shuts the heating and stops the wheel, and waits until the unit has tripped
    /// and stopped.
    fn trip(&mut self) {
        self.open_heating(false);
        self.set_hand("wheel", 0.0);
        self.run(10 * MINUTE);
        assert!(self.is_on("frost-alarm"));
        self.assert_stopped();
    }

    fn values(&self, id: &str) -> Values {
        let values = self.clock.simulated().points().values(&point(id));
        values.unwrap_or_else(|| panic!("no {id}"))
    }

    fn true_value(&self, id: &str) -> f64 {
        number(self.values(id).true_value)
    }

    fn commanded(&self, id: &str) -> f64 {
        number(self.values(id).commanded)
    }

    /// What a status or a setpoint says.
    fn is_on(&self, id: &str) -> bool {
        let Values {
            measured,
            commanded,
            ..
        } = self.values(id);
        match measured.or(commanded) {
            Some(Value::Switch(is_on)) => is_on,
            other => panic!("{id} is {other:?}"),
        }
    }

    #[track_caller]
    fn assert_stopped(&self) {
        assert!(!self.is_on("running"));
        for motor in ["supply-fan", "extract-fan", "dampers"] {
            assert_eq!(self.true_value(motor), 0.0, "{motor}");
        }
    }

    #[track_caller]
    fn assert_runs(&self) {
        assert!(self.is_on("running"));
        for motor in ["supply-fan", "extract-fan", "dampers"] {
            assert_eq!(self.true_value(motor), 100.0, "{motor}");
        }
    }
}

fn point(id: &str) -> PointId {
    format!("ahu-1/{id}").parse().expect("a point")
}

#[track_caller]
fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is not a number"),
    }
}

const ON: Value = Value::Switch(true);
const OFF: Value = Value::Switch(false);

// Start, stop and fan speed.

#[test]
fn the_dampers_open_before_the_fans_start_and_close_after_they_stop() {
    let mut run = Run::new();
    // Nothing has been written, so it starts by itself.
    let assert_order = |run: &Run| {
        let fans = [run.commanded("supply-fan"), run.commanded("extract-fan")];
        let dampers = run.true_value("dampers");
        assert!(fans == [0.0; 2] || dampers >= 89.0, "{fans:?} {dampers}");
        let fan = run.true_value("supply-fan");
        assert!(run.commanded("dampers") == 100.0 || fan < 6.0, "{fan}");
    };
    run.watch(3 * MINUTE, assert_order);
    run.assert_runs();

    run.write("auto", OFF);
    run.watch(3 * MINUTE, assert_order);
    run.assert_stopped();
    assert_eq!(run.commanded("wheel"), 0.0);
    assert_eq!(run.commanded("heating-valve"), 0.0);
    assert!(!run.is_on("low-air-flow-alarm"));

    run.write("auto", ON);
    run.watch(3 * MINUTE, assert_order);
    run.assert_runs();
}

#[test]
fn both_fans_follow_the_fan_speed_setpoint() {
    let mut run = Run::after(5 * MINUTE);
    run.write("fan-speed-setpoint", Value::Number(60.0));
    run.run(MINUTE);
    assert_eq!(run.true_value("supply-fan"), 60.0);
    assert_eq!(run.true_value("extract-fan"), 60.0);
}

#[test]
fn hand_wins_over_the_controller_until_it_is_back_in_auto() {
    let mut run = Run::after(5 * MINUTE);
    run.set_hand("supply-fan", 30.0);
    run.write("fan-speed-setpoint", Value::Number(80.0));
    run.run(2 * MINUTE);
    assert_eq!(run.true_value("supply-fan"), 30.0);
    assert_eq!(run.true_value("extract-fan"), 80.0);
    // A fan that a person keeps going does not blow against closed dampers.
    run.write("auto", OFF);
    run.run(5 * MINUTE);
    assert_eq!(run.true_value("supply-fan"), 30.0);
    assert_eq!(run.true_value("extract-fan"), 0.0);
    assert_eq!(run.true_value("dampers"), 100.0);

    run.set_auto("supply-fan");
    run.run(3 * MINUTE);
    run.assert_stopped();
}

#[test]
fn the_controller_works_at_its_interval() {
    let mut run = Run::after(5 * MINUTE);
    let half = SECOND / 2;
    // In every second step a round begins, and this step is not one.
    run.run(half);
    run.write("fan-speed-setpoint", Value::Number(50.0));
    run.run(half);
    assert_eq!(run.commanded("supply-fan"), 100.0);
    run.run(half);
    assert_eq!(run.commanded("supply-fan"), 50.0);
}

// Supply air temperature.

/// Steps the setpoint, and checks that the supply air is within 0.3 K of it after
/// `settled` and stays there for an hour, with hardly any movement at the end.
#[track_caller]
fn assert_step(run: &mut Run, setpoint: f64, settled: Duration) {
    run.write("supply-air-setpoint", Value::Number(setpoint));
    run.run(settled);
    let mut last = Vec::new();
    run.watch(HOUR, |run| {
        let supply = run.true_value("supply-air");
        assert!((supply - setpoint).abs() <= 0.3, "{supply} for {setpoint}");
        last.push([
            supply,
            run.true_value("wheel"),
            run.true_value("heating-valve"),
        ]);
    });
    let last = &last[last.len() / 2..];
    for (index, limit) in [(0, 0.1), (1, 6.0), (2, 3.0)] {
        let values = last.iter().map(|it| it[index]);
        let low = values.clone().fold(f64::INFINITY, f64::min);
        let high = values.fold(f64::NEG_INFINITY, f64::max);
        assert!(high - low < limit, "{index}: from {low} to {high}");
    }
}

fn at_18_degrees(outdoors: f64) -> Run {
    let mut run = Run::new();
    run.set_outdoors(outdoors);
    run.write("supply-air-setpoint", Value::Number(18.0));
    run.run(2 * HOUR);
    run
}

#[test]
fn a_setpoint_step_settles_without_lasting_oscillation() {
    let mut run = at_18_degrees(-10.0);
    assert_step(&mut run, 22.0, 10 * MINUTE);
    assert_step(&mut run, 18.0, 10 * MINUTE);
}

#[test]
fn the_wheel_comes_first_and_the_heating_valve_when_it_is_not_enough() {
    let mut run = at_18_degrees(12.0);
    let wheel = run.true_value("wheel");
    assert!((10.0..95.0).contains(&wheel), "{wheel}");
    assert_eq!(run.commanded("heating-valve"), 0.0);

    // Over the border between the two, and back.
    assert_step(&mut run, 22.0, 30 * MINUTE);
    assert_eq!(run.true_value("wheel"), 100.0);
    assert!(run.true_value("heating-valve") > 5.0);
    assert_step(&mut run, 18.0, 30 * MINUTE);
    assert_eq!(run.commanded("heating-valve"), 0.0);
}

#[test]
fn a_stopped_wheel_does_not_trip_the_unit_while_the_coil_has_heat() {
    let mut run = Run::after(HOUR);
    run.set_hand("wheel", 0.0);
    run.run(HOUR);
    run.assert_runs();
    assert!(!run.is_on("frost-alarm"));
    assert!(run.true_value("heating-valve") > 95.0);
}

/// Spec section 12: with the heating closed, the unit keeps running.
#[test]
fn shut_heating_alone_does_not_trip_the_unit() {
    let mut run = Run::after(HOUR);
    run.open_heating(false);
    run.run(48 * HOUR);
    run.assert_runs();
    assert!(!run.is_on("frost-alarm"));
}

// Frost protection.

#[test]
fn frost_protection_stops_the_unit_before_the_water_freezes() {
    let mut run = Run::after(HOUR);
    run.open_heating(false);
    run.set_hand("wheel", 0.0);
    let mut trips = 0;
    let mut was_tripped = false;
    run.watch(HOUR, |run| {
        let water = run.true_value("coil-return-water");
        assert!(water > 0.0, "{water} °C");
        let is_tripped = run.is_on("frost-alarm");
        trips += u32::from(is_tripped && !was_tripped);
        was_tripped = is_tripped;
    });
    assert_eq!(trips, 1);
    assert!(was_tripped);
    run.assert_stopped();
    assert_eq!(run.true_value("heating-valve"), 100.0);
    for motor in ["heating-valve", "supply-fan", "extract-fan", "dampers"] {
        assert_eq!(run.values(motor).decider, Some(Decider::Protection));
    }
    // Each is listed once, as a change by the device.
    let activity = run.clock.simulated().points().activity();
    let taken = activity.iter().filter_map(|it| match &it.what {
        What::Point { point, change, .. } if *change == Change::Protection => {
            Some((it.who, point.point.as_str()))
        }
        _ => None,
    });
    let taken: Vec<_> = taken.collect();
    let by_device = |motor| (Sender::Device, motor);
    let motors = ["heating-valve", "dampers", "supply-fan", "extract-fan"];
    assert_eq!(taken, motors.map(by_device));
}

#[test]
fn a_tripped_unit_starts_for_nobody() {
    let mut run = Run::after(HOUR);
    run.trip();
    for _ in 0..5 {
        run.write("auto", OFF);
        run.run(MINUTE);
        run.write("auto", ON);
        run.write("supply-air-setpoint", Value::Number(30.0));
        run.write("fan-speed-setpoint", Value::Number(50.0));
        run.run(MINUTE);
        run.write("fan-speed-setpoint", Value::Number(100.0));
        run.set_hand("supply-fan", 100.0);
        run.set_hand("dampers", 100.0);
        run.set_hand("heating-valve", 0.0);
        run.watch(5 * MINUTE, Run::assert_stopped);
        assert_eq!(run.true_value("heating-valve"), 100.0);
    }
    assert!(run.is_on("frost-alarm"));
}

#[test]
fn it_starts_again_when_it_is_acknowledged_and_warm() {
    let mut run = Run::after(HOUR);
    run.trip();
    run.open_heating(true);
    run.watch(HOUR, Run::assert_stopped);
    assert!(run.true_value("coil-return-water") > 60.0);
    assert!(run.is_on("frost-alarm"));

    run.write("alarm-acknowledge", ON);
    run.run(5 * MINUTE);
    run.assert_runs();
    assert!(!run.is_on("frost-alarm"));
    // It is ready for the next time.
    assert!(!run.is_on("alarm-acknowledge"));
    assert_eq!(run.values("supply-fan").decider, Some(Decider::Auto));
    // Also with the wheel still standing, now that the coil has heat.
    run.run(HOUR);
    run.assert_runs();
}

#[test]
fn an_acknowledge_waits_for_the_water_to_get_warm() {
    let mut run = Run::after(HOUR);
    run.trip();
    run.write("alarm-acknowledge", ON);
    run.watch(HOUR, Run::assert_stopped);
    assert!(run.is_on("frost-alarm"));
    run.open_heating(true);
    run.run(10 * MINUTE);
    run.assert_runs();
}

#[test]
fn an_acknowledge_from_before_the_trip_does_not_count() {
    let mut run = Run::after(HOUR);
    run.write("alarm-acknowledge", ON);
    run.run(MINUTE);
    assert!(!run.is_on("alarm-acknowledge"));
    run.trip();
    run.open_heating(true);
    run.watch(HOUR, Run::assert_stopped);
}

// Alarms that stop nothing.

/// The seconds until an alarm changes, or a panic after `most`.
#[track_caller]
fn seconds_until(run: &mut Run, alarm: &str, is_on: bool, most: u32) -> u32 {
    for second in 1..=most {
        run.run(SECOND);
        if run.is_on(alarm) == is_on {
            return second;
        }
    }
    panic!("{alarm} is not {is_on} after {most} s");
}

#[track_caller]
fn assert_in(seconds: u32, range: RangeInclusive<u32>) {
    assert!(range.contains(&seconds), "{seconds} s");
}

#[test]
fn low_air_flow_raises_an_alarm_after_its_delay() {
    let mut run = Run::new();
    run.watch(HOUR, |run| assert!(!run.is_on("low-air-flow-alarm")));
    // The dampers need a minute, and hold back little before the end.
    run.set_hand("dampers", 0.0);
    let seconds = seconds_until(&mut run, "low-air-flow-alarm", true, 300);
    assert_in(seconds, 150..=200);
    assert!(run.is_on("running"));
    run.set_auto("dampers");
    let seconds = seconds_until(&mut run, "low-air-flow-alarm", false, 300);
    assert_in(seconds, 120..=200);

    // A unit that is meant to stand still has no alarm.
    run.write("auto", OFF);
    run.watch(HOUR, |run| assert!(!run.is_on("low-air-flow-alarm")));
}

/// The unit with a change made to its type.
fn changed(change: impl FnOnce(&mut Json)) -> Library {
    let path = repository().join("equipment/ahu/equipment.json");
    let text = std::fs::read_to_string(path).expect("the unit");
    let mut json = serde_json::from_str(&text).expect("JSON");
    change(&mut json);
    let folder = tempfile::TempDir::new().expect("a temporary folder");
    let folder = folder.path().join("ahu");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    let (id, unit) = load(&folder).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let mut library = library();
    library.insert(id, unit);
    library
}

#[test]
fn a_dirty_filter_raises_an_alarm() {
    let mut clean = Run::new();
    clean.watch(HOUR, |run| assert!(!run.is_on("filter-alarm")));

    // Dust takes four times the pressure, and with it some of the air flow.
    let dirty = changed(|json| {
        let filter = &mut json["body"][1];
        assert_eq!(filter["id"], "supply-filter");
        filter["sizes"]["pressure-drop"]["value"] = json!(800);
    });
    let mut run = Run::with(&dirty);
    let seconds = seconds_until(&mut run, "filter-alarm", true, 600);
    // One minute for the dampers, some for the fans, and two of delay.
    assert_in(seconds, 180..=270);
    assert!(run.is_on("running"));
    run.write("fan-speed-setpoint", Value::Number(50.0));
    seconds_until(&mut run, "filter-alarm", false, 300);
}
