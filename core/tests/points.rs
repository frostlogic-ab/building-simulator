//! Commanded, true and measured values, sensors, actuators, who decides, and the
//! activity list.

use std::net::SocketAddr;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, Moment, Simulated, steps_in};
use bsim_core::model::Id;
use bsim_core::model::values::{Value, ValueSpec};
use bsim_core::points::{
    Access, Activity, Actuator, Change, Decider, Kind, PointId, PointSpec, Points, Refused,
    SafePosition, Sender, Sensor, Values, What,
};
use bsim_core::random::Random;

const VALVE: &str = "ahu-1/heating-valve";
const FAN: &str = "ahu-1/supply-fan";
const SETPOINT: &str = "ahu-1/supply-air-setpoint";
const SUPPLY_AIR: &str = "ahu-1/supply-air";
const ALARM: &str = "ahu-1/frost-alarm";
const HAND_VALVE: &str = "ahu-1/hand-valve";

/// How long the valve takes for a full stroke.
const TRAVEL: Duration = Duration::from_secs(120);

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn point(text: &str) -> PointId {
    let (device, point) = text.split_once('/').expect("a device and a point");
    PointId::new(id(device), id(point))
}

fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is not a number"),
    }
}

fn percent(id: &str) -> ValueSpec {
    ValueSpec::number(id, "%", 0.0, 100.0)
}

fn celsius(id: &str, sensor: Sensor) -> PointSpec {
    let range = ValueSpec::number(id, "°C", -40.0, 100.0);
    PointSpec::new(range, Kind::Sensor(sensor))
}

fn actuator(travel_time: Duration) -> Actuator {
    Actuator {
        travel_time,
        safe_position: SafePosition::Stay,
        position_sensor: None,
        access: Access::ReadWrite,
    }
}

/// A unit with one point of each kind, and a fan that is as fast as a command.
fn unit() -> Points {
    let position = Sensor {
        delay: Duration::from_secs(4),
        offset: -0.5,
        rounding: 1.0,
        ..Sensor::default()
    };
    let valve = Actuator {
        position_sensor: Some(position),
        access: Access::Read,
        ..actuator(TRAVEL)
    };
    let specs = [
        (
            PointSpec::new(percent("heating-valve"), Kind::Actuator(valve)),
            Value::Number(0.0),
        ),
        (
            PointSpec::new(
                percent("supply-fan"),
                Kind::Actuator(actuator(Duration::ZERO)),
            ),
            Value::Number(50.0),
        ),
        (
            PointSpec::new(
                ValueSpec::number("supply-air-setpoint", "°C", 10.0, 40.0),
                Kind::Setpoint,
            ),
            Value::Number(21.0),
        ),
        (
            celsius("supply-air", Sensor::default()),
            Value::Number(20.0),
        ),
        (
            PointSpec::new(ValueSpec::switch("frost-alarm"), Kind::Status),
            Value::Switch(false),
        ),
        (
            PointSpec::new(ValueSpec::switch("hand-valve"), Kind::Physical),
            Value::Switch(true),
        ),
    ];
    let mut points = Points::default();
    for (spec, first) in specs {
        points.add(id("ahu-1"), spec, first);
    }
    points
}

/// The unit on a clock. The supply air is 20 °C, and 0.4 °C more for each percent
/// that the heating valve is open, as long as the hand valve is open too.
struct Plant(Points);

type Order = Box<dyn FnOnce(&mut Points, Moment) + Send>;

impl Simulated for Plant {
    type Command = Order;

    fn apply(&mut self, now: Moment, _: u64, order: Order) {
        order(&mut self.0, now);
    }

    fn step(&mut self, _: Moment, random: &mut Random) {
        self.0.move_actuators();
        let true_value = |id| self.0.values(&point(id)).expect("a point").true_value;
        let heat = match true_value(HAND_VALVE) {
            Some(Value::Switch(true)) => 0.4 * number(true_value(VALVE)),
            _ => 0.0,
        };
        self.0
            .set_true(&point(SUPPLY_AIR), Value::Number(20.0 + heat));
        self.0.measure(random);
    }
}

/// A run of the unit that a test can look into.
struct Run(Clock<Plant>);

impl Run {
    fn new() -> Self {
        let start = "2026-01-12T00:00:00".parse().expect("a date and time");
        let clock = Clock::new(Plant(unit()), start, 1);
        clock.control().set_mode(Mode::Batch);
        Self(clock)
    }

    /// Does this before the next step.
    fn then(&mut self, order: impl FnOnce(&mut Points, Moment) + Send + 'static) {
        self.0.control().send(Box::new(order));
    }

    fn run(&mut self, time: Duration) {
        let taken = self.0.control().status().now.step();
        self.0.run_until(taken + steps_in(time));
    }

    fn run_steps(&mut self, steps: u32) {
        self.run(bsim_core::clock::STEP * steps);
    }

    fn points(&self) -> &Points {
        &self.0.simulated().0
    }

    fn values(&self, id: &str) -> Values {
        self.points().values(&point(id)).expect("a point")
    }

    fn commanded(&self, id: &str) -> f64 {
        number(self.values(id).commanded)
    }

    fn true_value(&self, id: &str) -> f64 {
        number(self.values(id).true_value)
    }

    fn measured(&self, id: &str) -> f64 {
        number(self.values(id).measured)
    }

    fn activity(&self) -> &[Activity] {
        self.points().activity()
    }
}

fn outside() -> Sender {
    let address: SocketAddr = "192.0.2.7:49152".parse().expect("an address");
    Sender::Address(address)
}

fn write(id: &'static str, who: Sender, value: f64) -> impl FnOnce(&mut Points, Moment) + Send {
    move |points, now| {
        let written = points.write(now, who, &point(id), Value::Number(value));
        written.expect("the write is accepted");
    }
}

fn command_valve(value: f64) -> impl FnOnce(&mut Points, Moment) + Send {
    move |points, now| {
        let ahu = id("ahu-1");
        let mut unit = points.device(now, &ahu).expect("the unit");
        let commanded = unit.command("heating-valve", Value::Number(value));
        commanded.expect("a valid command");
    }
}

// Actuators.

#[test]
fn a_valve_arrives_when_its_travel_time_says_and_the_three_values_differ_on_the_way() {
    let mut run = Run::new();
    run.then(command_valve(40.0));

    run.run(Duration::from_secs(24));
    let (commanded, true_value, measured) = (
        run.commanded(VALVE),
        run.true_value(VALVE),
        run.measured(VALVE),
    );
    assert_eq!(commanded, 40.0);
    assert!((true_value - 20.0).abs() < 1e-9, "{true_value}");
    assert!((14.0..19.0).contains(&measured), "{measured}");

    run.run_steps(47);
    assert!(run.true_value(VALVE) < 40.0);
    run.run_steps(1);
    assert_eq!(run.0.control().status().now.seconds(), 48.0);
    assert_eq!(run.true_value(VALVE), 40.0);

    run.run(Duration::from_secs(60));
    assert_eq!(run.true_value(VALVE), 40.0);
}

#[test]
fn a_valve_can_turn_back_on_the_way() {
    let mut run = Run::new();
    run.then(command_valve(100.0));
    run.run(Duration::from_secs(60));
    run.then(command_valve(25.0));
    run.run(Duration::from_secs(12));
    let position = run.true_value(VALVE);
    assert!((position - 40.0).abs() < 1e-9, "{position}");
    run.run(Duration::from_secs(18));
    assert_eq!(run.true_value(VALVE), 25.0);
}

#[test]
fn an_actuator_that_is_not_driven_goes_to_its_safe_position_or_stays() {
    let mut points = Points::default();
    let spring = Actuator {
        safe_position: SafePosition::At(Value::Number(100.0)),
        ..actuator(TRAVEL)
    };
    for (name, actuator) in [("spring", spring), ("plain", actuator(TRAVEL))] {
        let spec = PointSpec::new(percent(name), Kind::Actuator(actuator));
        points.add(id("unit"), spec, Value::Number(50.0));
    }
    let now = Run::new().0.control().status().now;
    let ids = ["unit/spring", "unit/plain"].map(point);
    let positions = |points: &Points| {
        let true_value = |id| number(points.values(id).expect("a point").true_value);
        [true_value(&ids[0]), true_value(&ids[1])]
    };

    for id in &ids {
        points
            .set_hand(now, id, Value::Number(20.0))
            .expect("an actuator");
        points.set_driven(id, false);
    }
    (0..steps_in(TRAVEL)).for_each(|_| points.move_actuators());
    assert_eq!(positions(&points), [100.0, 50.0]);
    let commanded = points.values(&ids[0]).expect("a point").commanded;
    assert_eq!(commanded, Some(Value::Number(20.0)));

    ids.iter().for_each(|id| points.set_driven(id, true));
    (0..steps_in(TRAVEL)).for_each(|_| points.move_actuators());
    assert_eq!(positions(&points), [20.0, 20.0]);
}

// Sensors.

/// What a sensor shows in each step after the true value jumped from 0 to `to`.
fn measured_after_jump(sensor: Sensor, to: f64, steps: usize, seed: u32) -> Vec<f64> {
    let mut points = Points::default();
    points.add(id("room"), celsius("air", sensor), Value::Number(0.0));
    let air = point("room/air");
    let mut random = Random::new(seed);
    points.set_true(&air, Value::Number(to));
    let mut measure = || {
        points.measure(&mut random);
        number(points.values(&air).expect("a point").measured)
    };
    (0..steps).map(|_| measure()).collect()
}

#[test]
fn a_perfect_sensor_shows_the_truth() {
    assert_eq!(measured_after_jump(Sensor::default(), 21.37, 1, 1), [21.37]);
}

#[test]
fn a_sensor_follows_with_its_delay() {
    let sensor = Sensor {
        delay: Duration::from_secs(60),
        ..Sensor::default()
    };
    let measured = measured_after_jump(sensor, 10.0, 1200, 1);
    let after_a_minute = measured[119];
    assert!((after_a_minute - 6.32).abs() < 0.01, "{after_a_minute}");
    assert!(measured.is_sorted());
    assert!((measured[1199] - 10.0).abs() < 0.01);
}

#[test]
fn a_sensor_adds_its_offset_and_rounds() {
    let sensor = Sensor {
        offset: 0.3,
        rounding: 0.1,
        ..Sensor::default()
    };
    assert_eq!(measured_after_jump(sensor, 21.04, 1, 1), [21.3]);
    let halves = Sensor {
        rounding: 0.5,
        ..Sensor::default()
    };
    assert_eq!(measured_after_jump(halves, 21.3, 1, 1), [21.5]);
}

#[test]
fn a_sensor_cannot_show_more_than_its_range() {
    let measured = measured_after_jump(Sensor::default(), 250.0, 1, 1);
    assert_eq!(measured, [100.0]);
}

#[test]
fn noise_has_the_given_size_and_follows_the_seed() {
    let sensor = Sensor {
        noise: 0.2,
        ..Sensor::default()
    };
    let measured = measured_after_jump(sensor, 20.0, 10_000, 1);
    let count = measured.len() as f64;
    let mean = measured.iter().sum::<f64>() / count;
    let variance = measured.iter().map(|it| (it - mean).powi(2)).sum::<f64>() / count;
    assert!((mean - 20.0).abs() < 0.01, "{mean}");
    assert!((variance.sqrt() - 0.2).abs() < 0.01, "{variance}");

    assert_eq!(measured, measured_after_jump(sensor, 20.0, 10_000, 1));
    assert_ne!(measured, measured_after_jump(sensor, 20.0, 10_000, 2));
}

// Who decides. One test for each row of the table in section 5 of the spec.

#[test]
fn nobody_on_the_network_can_undo_a_physical_change_and_they_only_see_its_effect() {
    let mut run = Run::new();
    run.then(command_valve(50.0));
    run.run(TRAVEL);
    assert_eq!(run.measured(SUPPLY_AIR), 40.0);

    run.then(|points, now| {
        let closed = points.change_physically(now, &point(HAND_VALVE), Value::Switch(false));
        closed.expect("a physical part");
        for who in [Sender::Bms, outside()] {
            let opened = points.write(now, who, &point(HAND_VALVE), Value::Switch(true));
            assert_eq!(opened, Err(Refused::ReadOnly));
        }
    });
    run.run_steps(1);

    assert_eq!(
        run.values(HAND_VALVE).true_value,
        Some(Value::Switch(false))
    );
    assert_eq!(run.points().readings().get(&point(HAND_VALVE)), None);
    assert_eq!(run.measured(SUPPLY_AIR), 20.0);
    // The valve in the unit still does as it is told.
    assert_eq!(run.commanded(VALVE), 50.0);
    assert_eq!(run.true_value(VALVE), 50.0);
}

#[test]
fn hand_wins_over_the_network_until_it_is_set_back_to_auto() {
    let mut run = Run::new();
    run.then(|points, now| {
        let set = points.set_hand(now, &point(FAN), Value::Number(30.0));
        set.expect("an actuator");
    });
    run.then(write(FAN, Sender::Bms, 80.0));
    run.then(write(FAN, outside(), 90.0));
    run.run_steps(1);
    assert_eq!(run.values(FAN).decider, Some(Decider::Hand));
    assert_eq!(run.commanded(FAN), 30.0);
    assert_eq!(run.true_value(FAN), 30.0);

    run.then(|points, now| points.set_auto(now, &point(FAN)).expect("an actuator"));
    run.run_steps(1);
    assert_eq!(run.values(FAN).decider, Some(Decider::Auto));
    assert_eq!(run.commanded(FAN), 90.0);
    assert_eq!(run.true_value(FAN), 90.0);
}

#[test]
fn the_last_network_write_wins() {
    let mut run = Run::new();
    for (who, value) in [
        (Sender::Bms, 22.0),
        (outside(), 25.0),
        (Sender::You, 19.0),
        (Sender::Bms, 23.0),
    ] {
        run.then(write(SETPOINT, who, value));
        run.run_steps(1);
        assert_eq!(run.commanded(SETPOINT), value);
    }
}

#[test]
fn the_protection_of_the_equipment_wins_over_hand_and_network() {
    let mut run = Run::new();
    run.then(|points, now| {
        let ahu = id("ahu-1");
        let mut unit = points.device(now, &ahu).expect("the unit");
        let stopped = unit.protect("supply-fan", Value::Number(0.0));
        stopped.expect("an actuator");
    });
    run.then(write(FAN, Sender::Bms, 80.0));
    run.then(|points, now| {
        let set = points.set_hand(now, &point(FAN), Value::Number(60.0));
        set.expect("an actuator");
    });
    run.then(write(FAN, outside(), 90.0));
    run.run_steps(1);
    assert_eq!(run.values(FAN).decider, Some(Decider::Protection));
    assert_eq!(run.commanded(FAN), 0.0);
    assert_eq!(run.true_value(FAN), 0.0);

    // When it lets go, Hand decides again, and after that the last write.
    run.then(|points, now| {
        let ahu = id("ahu-1");
        let mut unit = points.device(now, &ahu).expect("the unit");
        unit.end_protection("supply-fan").expect("an actuator");
    });
    run.run_steps(1);
    assert_eq!(run.values(FAN).decider, Some(Decider::Hand));
    assert_eq!(run.true_value(FAN), 60.0);
    run.then(|points, now| points.set_auto(now, &point(FAN)).expect("an actuator"));
    run.run_steps(1);
    assert_eq!(run.true_value(FAN), 90.0);
}

// What controllers and protocol servers see.

#[test]
fn readings_show_the_measured_value_and_leave_out_physical_parts() {
    let mut points = Points::default();
    let sensor = Sensor {
        offset: 2.0,
        ..Sensor::default()
    };
    points.add(id("room"), celsius("air", sensor), Value::Number(20.0));
    let hand_valve = PointSpec::new(ValueSpec::switch("hand-valve"), Kind::Physical);
    points.add(id("room"), hand_valve, Value::Switch(true));

    let readings: Vec<_> = points.readings().iter().collect();
    let [(device, air)] = readings[..] else {
        panic!("{readings:?}");
    };
    assert_eq!((device.as_str(), air.spec.id.as_str()), ("room", "air"));
    assert_eq!(air.access, Access::Read);
    assert_eq!(air.measured, Some(Value::Number(22.0)));
    assert_eq!((air.commanded, air.decider), (None, None));

    let now = Run::new().0.control().status().now;
    let room = id("room");
    let device = points.device(now, &room).expect("the room");
    assert_eq!(
        device.get("air").and_then(|it| it.measured),
        Some(Value::Number(22.0))
    );
    assert_eq!(device.get("hand-valve"), None);
}

#[test]
fn a_controller_reports_what_it_knows() {
    let mut run = Run::new();
    run.then(|points, now| {
        let ahu = id("ahu-1");
        let mut unit = points.device(now, &ahu).expect("the unit");
        let reported = unit.report("frost-alarm", Value::Switch(true));
        reported.expect("a status");
        assert_eq!(
            unit.report("supply-air", Value::Number(20.0)),
            Err(Refused::NotAStatus)
        );
    });
    run.run_steps(1);
    let alarm = run.points().readings().get(&point(ALARM));
    let alarm = alarm.expect("the alarm is on the network");
    assert_eq!(alarm.measured, Some(Value::Switch(true)));
}

// Refused changes.

#[test]
fn a_refused_write_says_why_and_changes_nothing() {
    let mut points = unit();
    let before: Vec<_> = points.iter().map(|(_, _, values)| values).collect();
    let now = Run::new().0.control().status().now;
    let mut refused = |id: &str, value: Value| {
        let written = points.write(now, Sender::Bms, &point(id), value);
        written.expect_err("the write is refused").to_string()
    };

    let too_warm = refused(SETPOINT, Value::Number(41.0));
    assert_eq!(too_warm, "41 °C is outside the range 10 to 40 °C");
    let not_a_number = refused(SETPOINT, Value::Number(f64::NAN));
    assert_eq!(not_a_number, "NaN °C is outside the range 10 to 40 °C");
    let switch = refused(SETPOINT, Value::Switch(true));
    assert_eq!(switch, "must be a number, not true");
    for read_only in [SUPPLY_AIR, VALVE] {
        let text = refused(read_only, Value::Number(20.0));
        assert_eq!(text, "the point can only be read");
    }
    let unknown = refused("ahu-1/nothing", Value::Number(20.0));
    assert_eq!(unknown, "there is no such point");

    let hand = points.set_hand(now, &point(SETPOINT), Value::Number(20.0));
    assert_eq!(hand, Err(Refused::NotAnActuator));
    let after: Vec<_> = points.iter().map(|(_, _, values)| values).collect();
    assert_eq!(before, after);
    assert_eq!(points.activity(), []);
}

// The activity list.

#[track_caller]
fn point_change(activity: &Activity) -> (PointId, Change, Value, Value) {
    match &activity.what {
        What::Point {
            point,
            change,
            old,
            new,
        } => (point.clone(), *change, *old, *new),
        other => panic!("{other:?} is not a change of a point"),
    }
}

#[test]
fn every_accepted_write_makes_one_entry_and_the_same_value_makes_none() {
    let mut run = Run::new();
    run.run(Duration::from_secs(10));
    for (who, value) in [
        (Sender::You, 21.0), // as it was
        (Sender::Bms, 22.0),
        (Sender::Bms, 22.0),
        (outside(), 22.0),
        (outside(), 24.0),
        (Sender::You, 20.0),
        (Sender::Device, 21.0),
    ] {
        run.then(write(SETPOINT, who, value));
        run.run(Duration::from_secs(1));
    }

    let list = run.activity().iter().map(|it| {
        let (id, change, old, new) = point_change(it);
        assert_eq!(id, point(SETPOINT));
        assert_eq!(change, Change::Write);
        let values = (number(Some(old)), number(Some(new)));
        (it.at.seconds(), it.who.to_string(), values)
    });
    let expected = [
        (11.0, "BMS", (21.0, 22.0)),
        (14.0, "192.0.2.7:49152", (22.0, 24.0)),
        (15.0, "You", (24.0, 20.0)),
        (16.0, "The device itself", (20.0, 21.0)),
    ];
    let expected = expected.map(|(at, who, values)| (at, who.to_owned(), values));
    assert_eq!(list.collect::<Vec<_>>(), expected);
}

#[test]
fn physical_changes_hand_and_protection_are_listed_once_each() {
    let mut run = Run::new();
    run.then(|points, now| {
        let (fan, hand_valve, ahu) = (point(FAN), point(HAND_VALVE), id("ahu-1"));
        // Everything twice: the second time changes nothing.
        for _ in 0..2 {
            let closed = points.change_physically(now, &hand_valve, Value::Switch(false));
            closed.expect("a physical part");
        }
        for _ in 0..2 {
            let set = points.set_hand(now, &fan, Value::Number(30.0));
            set.expect("an actuator");
        }
        let written = points.write(now, Sender::Bms, &fan, Value::Number(80.0));
        written.expect("the write is accepted");
        let mut unit = points.device(now, &ahu).expect("the unit");
        for _ in 0..2 {
            let stopped = unit.protect("supply-fan", Value::Number(0.0));
            stopped.expect("an actuator");
        }
        for _ in 0..2 {
            unit.end_protection("supply-fan").expect("an actuator");
        }
        for _ in 0..2 {
            points.set_auto(now, &fan).expect("an actuator");
        }
    });
    run.run_steps(1);

    let list = run.activity().iter();
    let list = list.map(|it| {
        let (_, change, old, new) = point_change(it);
        (it.who.clone(), change, old, new)
    });
    let list: Vec<_> = list.collect();
    let (off, on) = (Value::Switch(false), Value::Switch(true));
    let fan = Value::Number;
    assert_eq!(
        list,
        [
            (Sender::You, Change::Physical, on, off),
            (Sender::You, Change::Hand, fan(50.0), fan(30.0)),
            (Sender::Bms, Change::Write, fan(50.0), fan(80.0)),
            (Sender::Device, Change::Protection, fan(30.0), fan(0.0)),
            (Sender::Device, Change::ProtectionEnded, fan(0.0), fan(30.0)),
            (Sender::You, Change::Auto, fan(30.0), fan(80.0)),
        ]
    );
}

#[test]
fn a_controller_that_steers_in_auto_is_not_listed() {
    let mut run = Run::new();
    run.then(command_valve(40.0));
    run.run_steps(1);
    assert_eq!(run.commanded(VALVE), 40.0);
    assert_eq!(run.activity(), []);
}
