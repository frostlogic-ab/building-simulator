//! What uses the cold water of the office template: the chilled beams under the ceilings, and the
//! cooler of the server room.
//!
//! ```text
//!                                        ╔══ chilled-beam-11 to -15                floor 3
//!   buffer-tank-1 ══ cold-water-pump-1 ══╬══ chilled-beam-1 to -5, room-cooler-1    floor 2
//!                                        ╚══ chilled-beam-6 to -10                 floor 1
//! ```
//!
//! The runs are without a BMS, so the ventilation runs all day, and the cold water has 14.5 °C
//! where the test does not change that.

mod common;

use std::fs;
use std::path::Path;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{BeamState, RoomState, library};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, file};
use bsim_core::physics::media::{AIR_HEAT_CAPACITY, WATER_HEAT_CAPACITY};
use bsim_core::physics::network::BranchId;
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::Value as Json;
use tempfile::TempDir;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const OPEN_OFFICE: &str = "open-office-2";
const SERVER_ROOM: &str = "server-room";
const COOLER: &str = "room-cooler-1";
/// The chilled beams, by their ids.
const BEAMS: [&str; 15] = [
    "chilled-beam-1",
    "chilled-beam-2",
    "chilled-beam-3",
    "chilled-beam-4",
    "chilled-beam-5",
    "chilled-beam-6",
    "chilled-beam-7",
    "chilled-beam-8",
    "chilled-beam-9",
    "chilled-beam-10",
    "chilled-beam-11",
    "chilled-beam-12",
    "chilled-beam-13",
    "chilled-beam-14",
    "chilled-beam-15",
];

/// The office from `start`, with the weather that begins on the day `from`.
fn office(start: &str, from: &str) -> Building {
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    let copy = TempDir::new().expect("a temporary folder");
    for name in [
        "building",
        "rooms",
        "constructions",
        "equipment",
        "connections",
    ] {
        let name = format!("{name}.json");
        let text = fs::read_to_string(original.join(&name)).expect("a text");
        let mut json: Json = serde_json::from_str(&text).expect("JSON");
        if name == "building.json" {
            json["start"] = start.into();
            json["weather"]["from"] = from.into();
        }
        fs::write(copy.path().join(name), json.to_string()).expect("a file");
    }
    file::load(copy.path(), &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn new(start: &str, from: &str) -> Self {
        let clock = Simulation::start(office(start, from));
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

    #[track_caller]
    fn set_hand(&mut self, id: &str, percent: f64) {
        self.change(Command::SetHand {
            point: point(id),
            value: Value::Number(percent),
        });
    }

    /// The true value of an actuator or a sensor.
    #[track_caller]
    fn is(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.true_value) {
            Some(Value::Number(number)) => number,
            other => panic!("{id} is {other:?}"),
        }
    }

    /// What a device reports.
    #[track_caller]
    fn reports(&self, id: &str) -> Value {
        let values = self.clock.simulated().points().values(&point(id));
        let measured = values.and_then(|it| it.measured);
        measured.unwrap_or_else(|| panic!("{id} reports nothing"))
    }

    fn room(&self, id: &str) -> RoomState<'_> {
        let mut rooms = self.clock.simulated().rooms();
        rooms.find(|it| it.id.as_str() == id).expect("a room")
    }

    fn beam(&self, id: &str) -> BeamState<'_> {
        let mut beams = self.clock.simulated().beams();
        let beam = beams.find(|it| it.id.equipment.as_str() == id);
        beam.expect("a beam")
    }

    /// The heat that the rooms gave to the beams and to the cooler in the last step, and the heat
    /// that the water took up on its way through them, in W.
    fn cooling(&self) -> [f64; 2] {
        let building = self.clock.simulated();
        let to_beams: f64 = building.beams().map(|it| it.heat_from_room).sum();
        let mut air = building.air_passing();
        let air = air.find(|(id, _)| is_through(id, "coil", "air", |it| it == COOLER));
        let (_, air) = air.expect("the coil");
        let to_cooler = air.flow * AIR_HEAT_CAPACITY * (air.start - air.end);
        let water = building.water_passing().filter(|(id, _)| {
            is_through(id, "beam", "water", |it| BEAMS.contains(&it))
                || is_through(id, "coil", "water", |it| it == COOLER)
        });
        let taken_up = water.map(|(_, it)| it.flow * WATER_HEAT_CAPACITY * (it.end - it.start));
        [to_beams + to_cooler, taken_up.sum()]
    }
}

/// Whether `id` is this way through this part of such equipment.
fn is_through(id: &BranchId, part: &str, path: &str, is_it: impl Fn(&str) -> bool) -> bool {
    match id {
        BranchId::Inside {
            equipment,
            part: its_part,
            path: its_path,
        } => its_part.as_str() == part && its_path.as_str() == path && is_it(equipment.as_str()),
        BranchId::Connection(_) | BranchId::Opening { .. } => false,
    }
}

/// 19 July 2019 in Stockholm: up to 27 °C, and sunny until a shower in the afternoon, which makes
/// the air damp. It is a Friday, as in the building. The water has 16.5 °C, as the BMS would ask
/// for so that no water settles on the beams.
#[test]
fn on_a_warm_july_day_the_office_stays_cool_and_the_cold_water_takes_up_the_heat() {
    let mut run = Run::new("2026-07-16T18:00:00", "2019-07-18");
    run.write("chiller-1/cold-water-setpoint", Value::Number(16.5));
    for unit in [1, 2, 3, 8, 9, 10, 11, 12, 13] {
        let told = format!("room-unit-{unit}/cold-water-temperature");
        run.write(&told, Value::Number(16.5));
    }
    run.run(6 * HOUR);

    let condensed: f64 = run.clock.simulated().beams().map(|it| it.condensed).sum();
    let (mut warmest, mut most_people, mut warmest_outdoors) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut from_rooms, mut to_water) = (0.0, 0.0);
    for _ in 0..steps_in(24 * HOUR) {
        run.run(STEP);
        let room = run.room(OPEN_OFFICE);
        warmest = warmest.max(room.temperature);
        most_people = most_people.max(room.people);
        warmest_outdoors = warmest_outdoors.max(run.is("outdoor/temperature"));
        let [given, taken_up] = run.cooling();
        from_rooms += given * STEP.as_secs_f64() / 3.6e6;
        to_water += taken_up * STEP.as_secs_f64() / 3.6e6;
    }
    println!(
        "{warmest:.2} °C at most with {most_people:.1} people, at {warmest_outdoors:.1} °C outdoors"
    );
    assert!(most_people >= 8.0 && warmest_outdoors > 25.0);
    assert!(warmest <= 24.0, "{warmest} °C");

    println!("{from_rooms:.2} kWh from the rooms, and {to_water:.2} kWh to the water");
    assert!(from_rooms > 200.0);
    assert!((to_water / from_rooms - 1.0).abs() < 0.005);
    let now: f64 = run.clock.simulated().beams().map(|it| it.condensed).sum();
    assert_eq!(now, condensed, "water has settled on the beams");
}

/// The servers use 6 kW, and nothing takes that heat away any more.
#[test]
fn without_its_cooler_the_server_room_is_too_warm_within_minutes() {
    let mut run = Run::new("2026-07-16T08:00:00", "2019-07-18");
    run.write("server-rack-1/load", Value::Number(6.0));
    run.run(3 * HOUR);
    let before = run.room(SERVER_ROOM).temperature;
    assert!((before - 22.0).abs() < 0.5, "{before} °C");
    let cooling = run.is("room-cooler-1/water-out") - run.is("room-cooler-1/water-in");
    assert!(cooling > 1.0, "{cooling} K");

    run.write("room-cooler-1/on", Value::Switch(false));
    let mut seconds = 0;
    while run.room(SERVER_ROOM).temperature < 28.0 {
        run.run(SECOND);
        seconds += 1;
        assert!(seconds < 3600, "it never gets that warm");
    }
    println!(
        "from {before:.1} to 28 °C in {:.0} minutes without the cooler",
        f64::from(seconds) / 60.0
    );
    // 6 kW warm the 238 kg of air alone by 6 K in 4 minutes, and the walls take some of the heat.
    // In a real room, the metal of the racks and the servers gives some more minutes. That is not
    // in the model.
    assert!((4 * 60..60 * 60).contains(&seconds), "{seconds} s");
    assert_eq!(run.is("room-cooler-1/fan"), 0.0);
    assert!((run.is("server-rack-1/power") - 6.0).abs() < 0.05);

    // Too late for the room, but it gets cool again.
    run.write("room-cooler-1/on", Value::Switch(true));
    run.run(2 * HOUR);
    let after = run.room(SERVER_ROOM).temperature;
    assert!(after < 24.0, "{after} °C");
}

/// More people than the room is made for breathe in it without fresh air. Its beams cool until the
/// air is so damp that water would soon settle on them.
#[test]
fn humid_air_shuts_the_beam_before_water_settles_on_it() {
    const VALVE: &str = "chilled-beam-1/cooling-valve";
    const RISK: &str = "room-unit-1/condensation-risk";
    let damp = |run: &mut Run| {
        run.write("supply-damper-1/in-use", Value::Switch(false));
        run.write("supply-damper-1/co2-setpoint", Value::Number(2000.0));
        run.write("ahu-1/auto", Value::Switch(false));
        run.change(Command::ChangePhysically {
            point: point("open-office-2/people"),
            value: Value::Number(30.0),
        });
    };
    let mut run = Run::new("2026-07-16T09:00:00", "2019-07-18");
    // So that the beams cool all the time.
    run.write("room-unit-1/setpoint", Value::Number(18.0));
    run.write("room-unit-1/cooling-setpoint", Value::Number(20.0));
    run.run(HOUR);
    assert!(run.is(VALVE) > 50.0, "{} %", run.is(VALVE));
    assert_eq!(run.reports(RISK), Value::Switch(false));

    damp(&mut run);
    let mut minutes = 0;
    while run.reports(RISK) == Value::Switch(false) {
        run.run(MINUTE);
        minutes += 1;
        assert!(minutes < 240, "it never gets damp");
    }
    // The dew point has not reached the beam yet.
    let surface = run.beam("chilled-beam-1").surface;
    println!("after {minutes} minutes, at {surface:.1} °C on the beam");
    for _ in 0..120 {
        run.run(MINUTE);
        for beam in &BEAMS[..3] {
            assert_eq!(run.beam(beam).condensed, 0.0, "{beam}");
        }
    }
    assert_eq!(run.is(VALVE), 0.0);
    let Value::Number(dew_point) = run.reports("room-unit-1/dew-point") else {
        panic!("a dew point is a number");
    };
    assert!(dew_point > surface, "{dew_point} °C is far above the water");

    // Without the room unit, water does settle there. All of it stays in the room.
    let before = run.room(OPEN_OFFICE).water;
    run.change(Command::ChangePhysically {
        point: point("open-office-2/people"),
        value: Value::Number(0.0),
    });
    run.set_hand(VALVE, 100.0);
    run.run(HOUR);
    let condensed = run.beam("chilled-beam-1").condensed;
    println!("{condensed:.2} kg in an hour in Hand");
    assert!(condensed > 0.1);
    let after = run.room(OPEN_OFFICE).water;
    assert!(
        (after - before).abs() < 0.01,
        "{before} kg became {after} kg"
    );

    // With fresh air, the room cools again by itself.
    run.change(Command::SetAuto {
        point: point(VALVE),
    });
    run.write("ahu-1/auto", Value::Switch(true));
    run.write("supply-damper-1/in-use", Value::Switch(true));
    run.write("supply-damper-1/co2-setpoint", Value::Number(800.0));
    run.run(4 * HOUR);
    assert_eq!(run.reports(RISK), Value::Switch(false));
    assert!(run.is(VALVE) > 20.0, "{} %", run.is(VALVE));
}

/// Whatever anyone writes, the room unit asks for heat or for cold, and not for both.
#[test]
fn a_room_is_never_heated_and_cooled_at_the_same_time() {
    const HEATING: &str = "room-unit-1/radiator-valve";
    const COOLING: &str = "room-unit-1/cooling-valve";
    let mut run = Run::new("2026-07-16T09:00:00", "2019-07-18");
    let number = |run: &Run, id: &str| match run.reports(id) {
        Value::Number(number) => number,
        Value::Switch(_) => panic!("{id} is a switch"),
    };
    let (mut has_heated, mut has_cooled) = (false, false);
    // The last two are the wrong way round.
    for (heat_to, cool_to) in [
        (18.0, 20.0),
        (26.0, 28.0),
        (18.0, 20.0),
        (25.0, 19.0),
        (19.0, 19.0),
    ] {
        run.write("room-unit-1/setpoint", Value::Number(heat_to));
        run.write("room-unit-1/cooling-setpoint", Value::Number(cool_to));
        for _ in 0..90 * 6 {
            run.run(10 * SECOND);
            let (heating, cooling) = (number(&run, HEATING), number(&run, COOLING));
            assert!(
                heating == 0.0 || cooling == 0.0,
                "{heating}% and {cooling}%"
            );
            has_heated |= heating > 0.0;
            has_cooled |= cooling > 0.0;
        }
    }
    assert!(has_heated && has_cooled);
}

/// A run goes on from a saved moment as if it had never stopped, with the cold water on its way
/// through the beams, what has settled on them, and what the room units were doing.
#[test]
fn the_cooling_goes_on_from_a_saved_moment() {
    let mut whole = Run::new("2026-07-16T09:00:00", "2019-07-18");
    whole.write("room-unit-1/setpoint", Value::Number(18.0));
    whole.write("room-unit-1/cooling-setpoint", Value::Number(20.0));
    whole.write("chiller-1/cold-water-setpoint", Value::Number(8.0));
    whole.set_hand("chilled-beam-2/cooling-valve", 100.0);
    whole.run(HOUR);
    let now = whole.clock.control().status().now;
    let moment = whole.clock.simulated().save_moment(now);
    let mut again = Run {
        clock: Simulation::start_from(office("2026-07-16T09:00:00", "2019-07-18"), &moment)
            .expect("its own moment"),
    };
    again.clock.control().set_mode(Mode::Batch);
    let differences = again.clock.simulated().differences();
    assert_eq!(differences.map(|it| it.len()), Some(0));
    for run in [&mut whole, &mut again] {
        run.run(20 * MINUTE);
    }
    assert!(whole.beam("chilled-beam-2").condensed > 0.0);
    for id in BEAMS {
        let (one, other) = (whole.beam(id), again.beam(id));
        let of = |it: BeamState| (it.surface, it.heat_from_room, it.condensed);
        assert_eq!(of(one), of(other), "{id}");
    }
    assert_eq!(whole.cooling(), again.cooling());
}

/// The supply air comes out of the beams and draws the air of the room along. All heat that this
/// moves is somewhere.
#[test]
fn supply_air_makes_the_beams_cool_more() {
    let cooled = |ventilated: bool| {
        let mut run = Run::new("2026-07-16T09:00:00", "2019-07-18");
        run.write("ahu-1/auto", Value::Switch(ventilated));
        run.set_hand("chilled-beam-1/cooling-valve", 100.0);
        run.run(HOUR / 2);
        assert_balance(&mut run.clock, 5 * MINUTE);
        let taken = run.beam("chilled-beam-1").heat_from_room;
        taken / (run.room(OPEN_OFFICE).temperature - 16.0)
    };
    let (with, without) = (cooled(true), cooled(false));
    println!("{with:.0} W/K with supply air, and {without:.0} W/K without");
    assert!(with > 1.3 * without && without > 50.0);
}
