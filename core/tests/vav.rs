//! Dampers that give each room the air it needs, and fans that hold the pressure in the
//! ducts, on the office template: `templates/office`.
//!
//! ```text
//!   unit ─── supply damper ─── room ─── extract damper ─── unit
//!            measures and decides       follows the other
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{RoomState, library};
use bsim_core::model::Building;
use bsim_core::model::file;
use bsim_core::model::values::Value;
use bsim_core::points::{PointId, Sender, Values};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::Value as Json;
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);

/// Each room with dampers. Its number is that of its dampers.
const ROOMS: [&str; 10] = [
    "open-office-2",
    "meeting-room",
    "quiet-room",
    "district-heating-room",
    "restaurant",
    "kitchen",
    "reception",
    "open-office-3",
    "boardroom",
    "project-studio",
];

/// The rooms where people work or eat.
const OCCUPIED: [&str; 9] = [
    ROOMS[0], ROOMS[1], ROOMS[2], ROOMS[4], ROOMS[5], ROOMS[6], ROOMS[7], ROOMS[8], ROOMS[9],
];

/// The people that each room is made for, and its floor, in m².
const PEOPLE_AND_FLOOR: [(f64, f64); 10] = [
    (8.4, 168.0),
    (7.2, 72.0),
    (3.0, 60.0),
    (0.0, 108.0),
    (12.0, 120.0),
    (2.0, 48.0),
    (4.0, 108.0),
    (15.0, 204.0),
    (6.0, 84.0),
    (5.0, 73.2),
];

/// The least outdoor air for each person and for each m², in l/s.
const PER_PERSON: f64 = 7.0;
const PER_M2: f64 = 0.35;

/// What the BMS may set the pressure in the ducts to, in Pa.
const PRESSURES: [f64; 2] = [20.0, 50.0];

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// A building of the repository, with changes to its files.
fn changed(folder: &str, change: impl Fn(&str, &mut Json)) -> Building {
    let copy = TempDir::new().expect("a temporary folder");
    for name in [
        "building.json",
        "rooms.json",
        "constructions.json",
        "equipment.json",
        "connections.json",
    ] {
        let text = fs::read_to_string(repository().join(folder).join(name)).expect("a file");
        let mut json: Json = serde_json::from_str(&text).expect("JSON");
        change(name, &mut json);
        fs::write(copy.path().join(name), json.to_string()).expect("a file");
    }
    file::load(copy.path(), &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

/// The office, which starts at this time on a Monday in January.
fn office(time: &str) -> Building {
    changed("templates/office", |name, json| {
        if name == "building.json" {
            json["start"] = format!("2026-01-12T{time}:00").into();
        }
    })
}

/// A building at work, without its BMS.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn new(building: Building) -> Self {
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    /// At nine o'clock, when nobody has come. The dampers have found their places.
    fn of_an_empty_office() -> Self {
        let mut run = Self::new(office("09:00"));
        for room in OCCUPIED {
            run.set_people(room, 0.0);
        }
        run.run(20 * MINUTE);
        run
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
    fn write(&mut self, id: &str, value: Value) {
        self.change(Command::Write {
            who: Sender::You,
            point: point(id),
            value,
        });
    }

    #[track_caller]
    fn set_hand(&mut self, id: &str, percent: f64) {
        self.change(Command::SetHand {
            point: point(id),
            value: Value::Number(percent),
        });
    }

    #[track_caller]
    fn set_people(&mut self, room: &str, people: f64) {
        self.change(Command::ChangePhysically {
            point: point(&format!("{room}/people")),
            value: Value::Number(people),
        });
    }

    fn room(&self, id: &str) -> RoomState<'_> {
        let mut rooms = self.clock.simulated().rooms();
        let room = rooms.find(|it| it.id.as_str() == id);
        room.unwrap_or_else(|| panic!("there is no room {id}"))
    }

    fn values(&self, id: &str) -> Values {
        let values = self.clock.simulated().points().values(&point(id));
        values.unwrap_or_else(|| panic!("no {id}"))
    }

    /// What the physics says of a sensor or an actuator.
    fn is(&self, id: &str) -> f64 {
        number(self.values(id).true_value)
    }

    /// What the equipment reports.
    fn reports(&self, id: &str) -> f64 {
        number(self.values(id).measured)
    }

    /// The air to each room, in l/s.
    fn flows(&self) -> [f64; 10] {
        ROOMS.map(|it| self.room(it).air_flow)
    }

    /// Both fans together, in W.
    fn fan_power(&self) -> f64 {
        self.is("ahu-1/supply-fan-power") + self.is("ahu-1/extract-fan-power")
    }
}

#[track_caller]
fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is no number"),
    }
}

/// Beside an office where nobody comes, so that only what these people do counts. The sun and
/// the lamps slowly warm both.
#[test]
fn seven_people_raise_the_co2_then_open_the_damper_and_then_the_fans_work_harder() {
    let mut run = Run::of_an_empty_office();
    let mut empty = Run::of_an_empty_office();
    let measured = |run: &Run| {
        [
            run.room("meeting-room").co2,
            run.is("supply-damper-2/damper"),
            run.fan_power(),
        ]
    };
    run.set_people("meeting-room", 7.0);
    empty.run(STEP);

    // When each begins to rise: until then, it is exactly as in the other office.
    let mut reached = [None; 3];
    for second in 1..=3600 {
        for run in [&mut run, &mut empty] {
            run.run(Duration::from_secs(1));
        }
        let (with, without) = (measured(&run), measured(&empty));
        for (at, i) in reached.iter_mut().zip(0..) {
            if at.is_none() && with[i] > 1.002 * without[i] {
                *at = Some(second);
            }
        }
    }
    let [co2, damper, fans] = reached.map(|it| it.expect("everything should have risen"));
    println!("more CO₂ after {co2} s, the damper after {damper} s, the fans after {fans} s");
    assert!(co2 < damper && damper < fans, "{reached:?}");

    // It holds the CO₂.
    for run in [&mut run, &mut empty] {
        run.run(60 * MINUTE);
    }
    let (with, without) = (measured(&run), measured(&empty));
    println!("with the people {with:.1?}, without them {without:.1?}");
    assert!((700.0..920.0).contains(&with[0]), "{} ppm", with[0]);
    assert!(with[1] > without[1] + 3.0, "{}%", with[1]);
    // This is one room of ten, and the unit gives air to all of them.
    assert!(with[2] > without[2] * 1.03, "{} W", with[2]);
    // The BMS sees it too: a register has whole W.
    let [with, without] = [&run, &empty].map(|it| it.reports("ahu-1/supply-fan-power"));
    assert!(
        with.round() >= without.round() + 3.0,
        "{with} W and {without} W"
    );
}

/// From seven in the morning, with as many people as each room is planned for, all day. By three
/// in the afternoon, the CO₂ has long stopped rising. The BMS would let the pressure down as far as this, but no further.
#[test]
fn co2_stays_below_1000_ppm_in_every_occupied_room_on_a_normal_day() {
    let mut run = Run::new(office("07:00"));
    run.write("ahu-1/duct-pressure-setpoint", Value::Number(PRESSURES[0]));
    let mut most = [0.0_f64; 9];
    for _ in 0..8 * 60 {
        run.run(MINUTE);
        for (most, id) in most.iter_mut().zip(OCCUPIED) {
            let room = run.room(id);
            *most = most.max(room.co2);
        }
    }
    println!("the most CO₂ of the day: {most:.0?} ppm");
    for (most, id) in most.iter().zip(OCCUPIED) {
        assert!(*most > 600.0, "{id}: only {most} ppm, so nobody was there");
        assert!(*most < 1000.0, "{id}: {most} ppm");
    }
}

/// Also in the first seconds, before the fans have followed.
#[test]
fn a_damper_that_opens_leaves_the_other_rooms_their_air() {
    for pressure in PRESSURES {
        for opened in 1..=ROOMS.len() {
            let mut run = Run::of_an_empty_office();
            run.write("ahu-1/duct-pressure-setpoint", Value::Number(pressure));
            run.run(10 * MINUTE);
            let before = run.flows();
            run.set_hand(&format!("supply-damper-{opened}/damper"), 100.0);
            let mut least = before;
            for _ in 0..5 * 60 {
                run.run(Duration::from_secs(1));
                for (least, now) in least.iter_mut().zip(run.flows()) {
                    *least = least.min(now);
                }
            }
            for (number, (least, before)) in (1..).zip(least.iter().zip(before)) {
                if number != opened {
                    let kept = least / before;
                    println!("{pressure} Pa, damper {opened}: room {number} keeps {kept:.3}");
                    assert!(kept > 0.9, "room {number}: {before} l/s became {least} l/s");
                }
            }
        }
    }
}

#[test]
fn a_room_in_use_gets_at_least_the_air_for_its_people_and_its_floor() {
    let run = Run::of_an_empty_office();
    for ((room, flow), (people, floor)) in ROOMS.iter().zip(run.flows()).zip(PEOPLE_AND_FLOOR) {
        let least = people * PER_PERSON + floor * PER_M2;
        println!("{room}: {flow:.1} l/s, and at least {least:.1} l/s");
        assert!((flow - least).abs() < 0.03 * least, "{room}: {flow} l/s");
    }
}

/// Also when it is too warm there, or the people have left CO₂ behind. At night, the unit stands
/// still, and a damper that asked it for air would stay wide open.
#[test]
fn a_room_that_is_not_in_use_gets_no_air() {
    let mut run = Run::of_an_empty_office();
    run.write("supply-damper-2/cooling-setpoint", Value::Number(15.0));
    run.run(5 * MINUTE);
    assert!(run.room("meeting-room").air_flow > 100.0);
    run.write("supply-damper-2/in-use", Value::Switch(false));
    run.run(5 * MINUTE);
    assert_eq!(run.is("supply-damper-2/damper"), 0.0);
    assert!(run.room("meeting-room").air_flow < 2.0);
    run.write("supply-damper-2/in-use", Value::Switch(true));
    run.run(10 * MINUTE);
    assert!(run.room("meeting-room").air_flow > 100.0);
}

#[test]
fn a_warm_room_gets_more_air_when_that_is_colder() {
    let mut run = Run::of_an_empty_office();
    let before = run.room("quiet-room").air_flow;
    run.write("supply-damper-3/cooling-setpoint", Value::Number(18.0));
    run.run(10 * MINUTE);
    let after = run.room("quiet-room").air_flow;
    assert!(
        before < 45.0 && after > 85.0,
        "{before} l/s, then {after} l/s"
    );

    // Warm air would only make it warmer.
    run.write("ahu-1/supply-air-setpoint", Value::Number(30.0));
    run.run(20 * MINUTE);
    assert!(run.is("supply-damper-3/supply-air") > 24.0);
    let with_warm_air = run.room("quiet-room").air_flow;
    assert!(with_warm_air < 45.0, "{with_warm_air} l/s");
}

#[test]
fn the_extract_air_damper_stands_as_the_supply_air_damper_does() {
    let mut run = Run::of_an_empty_office();
    let both = |run: &Run| ["supply", "extract"].map(|it| run.is(&format!("{it}-damper-1/damper")));
    let [supply, extract] = both(&run);
    assert!((supply - extract).abs() < 3.0, "{supply}% and {extract}%");
    // Also when someone moves it by hand.
    run.set_hand("supply-damper-1/damper", 20.0);
    run.run(3 * MINUTE);
    let [supply, extract] = both(&run);
    assert!((supply - 20.0).abs() < 0.1 && (extract - 20.0).abs() < 1.1);
    // The same pressure then pushes the air in and pulls it out.
    let [push, pull] = ["supply", "extract"].map(|it| run.is(&format!("ahu-1/{it}-duct-pressure")));
    assert!((push + pull).abs() < 2.0, "{push} Pa and {pull} Pa");
}

#[test]
fn less_pressure_in_the_ducts_gives_the_rooms_the_same_air_for_less_electricity() {
    let mut run = Run::of_an_empty_office();
    let mut at = |pressure: f64| {
        run.write("ahu-1/duct-pressure-setpoint", Value::Number(pressure));
        run.run(15 * MINUTE);
        let held = run.is("ahu-1/supply-duct-pressure");
        assert!(
            (held - pressure).abs() < 1.0,
            "{held} Pa, not {pressure} Pa"
        );
        (run.flows().iter().sum::<f64>(), run.fan_power())
    };
    let [low, high] = PRESSURES.map(&mut at);
    println!("{high:.3?} at the high pressure and {low:.3?} at the low one");
    assert!((low.0 - high.0).abs() < 0.02 * high.0, "{low:?} {high:?}");
    assert!(low.1 < 0.85 * high.1, "{low:?} {high:?}");
}

#[test]
fn a_damper_without_power_stays_where_it_is() {
    let mut run = Run::of_an_empty_office();
    let before = run.is("supply-damper-1/damper");
    run.change(Command::ChangePhysically {
        point: point("floor-board-2/breaker-8"),
        value: Value::Switch(false),
    });
    run.run(MINUTE);
    run.write("ahu-1/duct-pressure-setpoint", Value::Number(PRESSURES[0]));
    run.run(5 * MINUTE);
    let after = run.is("supply-damper-1/damper");
    assert!((after - before).abs() < 0.5, "{before}%, then {after}%");
}

#[test]
fn a_unit_without_pressure_control_keeps_its_fan_speed() {
    let mut run = Run::of_an_empty_office();
    let by_pressure = run.is("ahu-1/supply-fan");
    assert!(by_pressure < 90.0, "{by_pressure}%");
    run.write("ahu-1/fan-speed-setpoint", Value::Number(70.0));
    run.write("ahu-1/pressure-control", Value::Switch(false));
    run.run(2 * MINUTE);
    run.set_hand("supply-damper-1/damper", 100.0);
    run.run(3 * MINUTE);
    for fan in ["ahu-1/supply-fan", "ahu-1/extract-fan"] {
        assert!((run.is(fan) - 70.0).abs() < 1e-6, "{fan}");
    }
}

/// So do all buildings that were made before there was a choice.
#[test]
fn a_unit_from_before_the_choice_keeps_its_fixed_speed() {
    let added = ["pressure-control", "duct-pressure-setpoint"];
    let building = changed("buildings/one-room", |name, json| {
        if name == "equipment.json" {
            let unit = &mut json["equipment"].as_array_mut().expect("a list")[0];
            let settings = unit["settings"].as_object_mut().expect("settings");
            for id in added {
                settings.remove(id).expect("a setting of the unit");
            }
        }
    });
    let mut run = Run::new(building);
    run.run(5 * MINUTE);
    assert_eq!(run.is("ahu-1/supply-fan"), 100.0);
    assert_eq!(
        run.values("ahu-1/pressure-control").commanded,
        Some(Value::Switch(false))
    );
    assert!(run.reports("ahu-1/supply-duct-pressure") > 10.0);
}
