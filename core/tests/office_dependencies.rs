//! What depends on what in the office template, `templates/office`: the four dependencies of
//! section 4 of the specification. Nothing in the program says that they are there. They
//! follow from the cables, the pipes and the ducts of the building, so these tests show that
//! those are all connected as they should be.

use std::fs;
use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::points::{PointId, Refused, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::Value as Json;
use tempfile::TempDir;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const ON: Value = Value::Switch(true);
const OFF: Value = Value::Switch(false);

/// The office from this time on, with the weather of January 2019.
fn office(start: &str) -> Building {
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    let copy = TempDir::new().expect("a temporary folder");
    for name in [
        "building.json",
        "rooms.json",
        "constructions.json",
        "equipment.json",
        "connections.json",
    ] {
        let text = fs::read_to_string(original.join(name)).expect("a file");
        let mut json: Json = serde_json::from_str(&text).expect("JSON");
        if name == "building.json" {
            json["start"] = start.into();
        }
        fs::write(copy.path().join(name), json.to_string()).expect("a file");
    }
    file::load(copy.path(), &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

/// The office at work, without its BMS.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn new(start: &str) -> Self {
        let clock = Simulation::start(office(start));
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// Asks for something, and takes a step.
    fn ask(&mut self, command: Command) -> Result<(), Refused> {
        let (answer, answered) = channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("someone listens"));
        self.clock.control().send(Request::Change(command, answer));
        self.run(STEP);
        answered.recv().expect("an answer")
    }

    /// Changes something in the building itself, such as a breaker or the weather.
    #[track_caller]
    fn change(&mut self, what: &str, value: Value) {
        let point = point(what);
        let asked = self.ask(Command::ChangePhysically { point, value });
        assert_eq!(asked, Ok(()), "{what}");
    }

    /// What the BMS does.
    fn write(&mut self, to: &str, value: Value) -> Result<(), Refused> {
        self.ask(Command::WriteAll {
            who: Sender::Address("127.0.0.1:50000".parse().expect("an address")),
            values: vec![(point(to), value)],
        })
    }

    /// The true value.
    #[track_caller]
    fn is(&self, of: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(of));
        match values.and_then(|it| it.true_value) {
            Some(Value::Number(number)) => number,
            other => panic!("{of} is {other:?}"),
        }
    }

    fn room(&self, id: &str) -> f64 {
        let mut rooms = self.clock.simulated().rooms();
        let room = rooms.find(|it| it.id.as_str() == id);
        room.expect("the room").temperature
    }

    /// Whether a device answers on the network, which is all that the BMS sees of it.
    fn answers(&self, device: &str) -> bool {
        let device = Id::try_from(device.to_owned()).expect("a valid id");
        !self.clock.simulated().is_silent(&device)
    }
}

/// 1. The breaker of the air handling unit feeds its fans and its controller.
#[test]
fn without_its_breaker_the_unit_stops_with_its_controller_and_the_bms_loses_contact() {
    let mut run = Run::new("2026-01-12T12:00:00");
    run.run(15 * MINUTE);
    let fans = ["ahu-1/supply-fan", "ahu-1/extract-fan"];
    for fan in fans {
        assert!(run.is(fan) > 30.0, "{fan}: {}%", run.is(fan));
    }
    assert!(run.answers("ahu-1"));

    run.change("main-board-1/breaker-2", OFF);
    // The controller is gone at once, and with it all that the BMS knew of the unit.
    assert!(!run.answers("ahu-1"));
    let written = run.write("ahu-1/supply-air-setpoint", Value::Number(18.0));
    assert_eq!(written, Err(Refused::Silent));
    // The fans run down.
    run.run(2 * MINUTE);
    for fan in fans {
        assert_eq!(run.is(fan), 0.0, "{fan}");
    }
    assert!(run.is("ahu-1/air-flow").abs() < 1.0);
    // It is the only one: the rooms still have their heating and their controls.
    for device in [
        "substation-1",
        "supply-damper-8",
        "room-unit-11",
        "main-board-1",
    ] {
        assert!(run.answers(device), "{device}");
    }

    run.change("main-board-1/breaker-2", ON);
    run.run(5 * MINUTE);
    assert!(run.answers("ahu-1"));
    assert!(run.is("ahu-1/supply-fan") > 30.0);
}

/// 2. One valve shuts off the heat of the whole building. It is at −13.3 °C outdoors, at night,
///    so that neither people nor the sun help.
#[test]
fn without_district_heating_radiators_hot_water_and_ventilation_get_cold_each_at_its_own_pace() {
    let mut run = Run::new("2026-01-12T22:00:00");
    run.change("outdoor/temperature", Value::Number(-13.3));
    run.run(2 * HOUR);
    // The water of the radiators, the air behind the coil, and the hot water of the taps
    const WHAT: [&str; 3] = [
        "substation-1/building-supply",
        "ahu-1/supply-air",
        "hot-water-station-1/hot-water",
    ];
    let all = |run: &Run| WHAT.map(|it| run.is(it));
    let before = all(&run);
    assert!(
        before[0] > 50.0 && before[1] > 18.0 && before[2] > 55.0,
        "{before:?}"
    );
    let rooms = ["open-office-2", "open-office-3", "reception"];
    let warm = rooms.map(|it| run.room(it));

    run.change("substation-1/district-valve", OFF);
    let mut minutes = Vec::new();
    for _ in 0..4 * 60 {
        run.run(MINUTE);
        minutes.push(all(&run));
    }
    assert_eq!(run.is("substation-1/district-flow"), 0.0);
    let after = all(&run);
    println!("{before:.1?} °C, and {after:.1?} °C after four hours");
    // All three have lost their heat. The wheel still warms the air with that of the rooms.
    assert!(after[0] < 25.0, "the radiators have {} °C", after[0]);
    assert!(after[1] < before[1] - 1.5, "the air has {} °C", after[1]);
    assert!(after[2] < 40.0, "the hot water has {} °C", after[2]);

    // How many minutes each takes for half of that.
    let half = [0, 1, 2].map(|i| {
        let middle = (before[i] + after[i]) / 2.0;
        let passed = minutes.iter().position(|it| it[i] < middle);
        1 + passed.expect("it has come further")
    });
    let [radiators, air, taps] = half;
    println!("half of it after {radiators}, {air} and {taps} minutes");
    // The radiators of the whole building cool the water that goes round. The hot water only
    // loses heat through the walls of its pipes.
    assert!(taps > 2 * radiators, "{half:?}");
    assert!(air > radiators && air != taps, "{half:?}");

    // The rooms follow last, and have only begun.
    for (room, before) in rooms.iter().zip(warm) {
        let now = run.room(room);
        println!("{room}: {before:.2} °C, and then {now:.2} °C");
        assert!(
            (before - 4.0..before - 0.5).contains(&now),
            "{room}: {now} °C"
        );
    }
}

/// 3. The servers go on without their cooler, and all their electricity becomes heat in the room.
#[test]
fn without_its_cooling_the_server_room_is_warmed_by_what_its_servers_use() {
    const LOAD: &str = "server-rack-1/load";
    // One with servers at work, and one where they do nothing, for comparison
    let rise = |load: f64| {
        let mut run = Run::new("2026-01-12T08:00:00");
        assert_eq!(run.write(LOAD, Value::Number(load)), Ok(()));
        run.run(HOUR);
        let before = run.room("server-room");
        assert_eq!(run.write("room-cooler-1/on", OFF), Ok(()));
        run.run(30 * MINUTE);
        assert_eq!(run.is("room-cooler-1/fan"), 0.0);
        let used = run.is("server-rack-1/power");
        assert!((used - load).abs() < 0.05, "the servers use {used} kW");
        let after = run.room("server-room");
        println!("{load} kW: from {before:.1} to {after:.1} °C in half an hour");
        (before, after)
    };
    let (cooled, hot) = rise(6.0);
    assert!((cooled - 22.0).abs() < 0.5, "{cooled} °C");
    assert!(hot > 28.0, "{hot} °C");
    let (before, after) = rise(0.0);
    assert!(
        (after - before).abs() < 1.0,
        "{before} °C, and then {after} °C"
    );
    // Half the electricity gives about half of the rise.
    let (before, after) = rise(3.0);
    let share = (after - before) / (hot - cooled);
    assert!((0.4..0.65).contains(&share), "{share}");
}

/// 4. Breath raises the CO₂, the damper of the room opens for it, and the fans must then work
///    harder. Beside an office where these people stay away, so that nothing else counts.
#[test]
fn more_people_in_the_meeting_room_make_the_fans_use_more_electricity() {
    let office = || {
        let mut run = Run::new("2026-01-12T09:00:00");
        run.run(20 * MINUTE);
        run
    };
    let (mut full, mut usual) = (office(), office());
    full.change("meeting-room/people", Value::Number(14.0));
    usual.run(STEP);
    let measured = |run: &Run| {
        [
            run.is("room-unit-2/co2"),
            run.is("supply-damper-2/damper"),
            run.is("ahu-1/supply-fan-power") + run.is("ahu-1/extract-fan-power"),
        ]
    };
    // When each is clearly above the other office. Until then, both are the same.
    let mut begins = [None; 3];
    for second in 1..=60 * 60 {
        full.run(SECOND);
        usual.run(SECOND);
        let (more, less) = (measured(&full), measured(&usual));
        for (at, i) in begins.iter_mut().zip(0..) {
            if at.is_none() && more[i] > 1.005 * less[i] {
                *at = Some(second);
            }
        }
    }
    let begins = begins.map(|it| it.expect("everything rises"));
    let (more, less) = (measured(&full), measured(&usual));
    println!("after {begins:?} s, and after an hour {more:.0?} beside {less:.0?}");
    assert!(begins[0] < begins[1] && begins[1] < begins[2], "{begins:?}");
    assert!(more[0] > less[0] + 50.0, "{more:?} ppm, % and W");
    assert!(more[1] > less[1] + 5.0, "{more:?} ppm, % and W");
    assert!(more[2] > 1.03 * less[2], "{more:?} ppm, % and W");
    let speeds = [&full, &usual].map(|it| it.is("ahu-1/supply-fan"));
    assert!(speeds[0] > speeds[1], "{speeds:?} %");
    // The switchboard measures that too, over the cable of the unit.
    let boards = [&full, &usual].map(|it| it.is("main-board-1/power"));
    assert!(boards[0] > boards[1], "{boards:?} kW");
}
