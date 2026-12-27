//! What happens when a breaker opens in the office, `templates/office`, and when the power
//! comes back.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{Library, OwnTypes, library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::physics::balance::Balanced;
use bsim_core::points::{Change, PointId, Refused, Sender, Values, What};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const ON: Value = Value::Switch(true);
const OFF: Value = Value::Switch(false);

const MAIN: &str = "main-board-1/main-breaker";
const UNIT: &str = "main-board-1/breaker-2";
const FLOOR: &str = "main-board-1/breaker-6";
/// Of the open office.
const LIGHTS: &str = "floor-board-2/breaker-1";
const SOCKETS: &str = "floor-board-2/breaker-2";

/// A Monday at noon.
const AT_WORK: &str = "2026-01-12T12:00:00";
const AT_NIGHT: &str = "2026-01-12T23:00:00";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn read_json(path: &Path) -> Json {
    let text = fs::read_to_string(path).expect("a file");
    serde_json::from_str(&text).expect("JSON")
}

/// The building in `folder` with changes to its files.
fn changed(folder: &str, library: &Library, change: impl Fn(&str, &mut Json)) -> Building {
    let copy = TempDir::new().expect("a temporary folder");
    for name in [
        "building.json",
        "rooms.json",
        "constructions.json",
        "equipment.json",
        "connections.json",
    ] {
        let mut json = read_json(&repository().join(folder).join(name));
        change(name, &mut json);
        fs::write(copy.path().join(name), json.to_string()).expect("a file");
    }
    file::load(copy.path(), library).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn office(start: &str) -> Building {
    changed("templates/office", &library(), |name, json| {
        if name == "building.json" {
            json["start"] = json!(start);
        }
    })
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

    #[track_caller]
    fn change(&mut self, command: Command) {
        assert_eq!(self.ask(command), Ok(()));
    }

    /// Moves the handle of a breaker, as a person in the app does.
    #[track_caller]
    fn switch(&mut self, breaker: &str, to: Value) {
        self.change(Command::ChangePhysically {
            point: point(breaker),
            value: to,
        });
    }

    #[track_caller]
    fn set_hand(&mut self, motor: &str, percent: f64) {
        self.change(Command::SetHand {
            point: point(motor),
            value: Value::Number(percent),
        });
    }

    /// A write by a program on the network.
    fn write(&mut self, to: &str, value: Value) -> Result<(), Refused> {
        self.ask(Command::WriteAll {
            who: Sender::Address("127.0.0.1:50000".parse().expect("an address")),
            values: vec![(point(to), value)],
        })
    }

    fn values(&self, of: &str) -> Values {
        let values = self.clock.simulated().points().values(&point(of));
        values.unwrap_or_else(|| panic!("there is no point {of}"))
    }

    fn is(&self, of: &str) -> f64 {
        match self.values(of).true_value {
            Some(Value::Number(number)) => number,
            other => panic!("{of} is {other:?}"),
        }
    }

    /// So that they run at full speed, and not as fast as the dampers need.
    fn give_the_fans_a_fixed_speed(&mut self) {
        assert_eq!(self.write("ahu-1/pressure-control", OFF), Ok(()));
    }

    fn reports(&self, status: &str) -> Value {
        self.values(status).measured.expect("a report")
    }

    fn room(&self, id: &str) -> f64 {
        let mut rooms = self.clock.simulated().rooms();
        let room = rooms.find(|it| it.id.as_str() == id);
        room.expect("the room").temperature
    }

    /// Everything on the network that does not answer.
    fn silent(&self) -> Vec<&str> {
        let simulation = self.clock.simulated();
        let equipment = simulation.building().equipment().iter();
        let offers = |id: &Id| {
            let mut readings = simulation.points().readings().iter();
            readings.any(|(device, _)| device == id)
        };
        let silent = equipment.filter(|it| offers(&it.id) && simulation.is_silent(&it.id));
        silent.map(|it| it.id.as_str()).collect()
    }

    fn answers(&self, device: &str) -> bool {
        !self.clock.simulated().is_silent(&id(device))
    }

    /// The breakers that switched themselves off.
    fn tripped(&self) -> Vec<String> {
        let tripped = self.clock.simulated().tripped();
        tripped.map(ToString::to_string).collect()
    }

    fn has_power(&self, equipment: &str) -> bool {
        self.clock.simulated().has_power(&id(equipment))
    }

    /// How long it takes until `is_so`, in seconds.
    #[track_caller]
    fn seconds_until(&mut self, most: u32, is_so: impl Fn(&Self) -> bool) -> f64 {
        for step in 0..2 * most {
            if is_so(self) {
                return f64::from(step) / 2.0;
            }
            self.run(STEP);
        }
        panic!("not within {most} s");
    }
}

#[test]
fn a_unit_without_power_runs_down_and_does_not_answer() {
    let mut run = Run::new(office(AT_WORK));
    run.give_the_fans_a_fixed_speed();
    // For the little air that the rooms need, the wheel alone would be enough.
    let warm = Value::Number(26.0);
    assert_eq!(run.write("ahu-1/supply-air-setpoint", warm), Ok(()));
    run.run(15 * MINUTE);
    assert_eq!(run.is("ahu-1/supply-fan"), 100.0);
    assert_eq!(run.silent(), [""; 0]);
    let valve = run.is("ahu-1/heating-valve");
    assert!(valve > 5.0, "the valve is hardly open: {valve}%");

    run.switch(UNIT, OFF);
    // The controller is dead at once. The fans still turn.
    assert_eq!(run.silent(), ["ahu-1"]);
    let auto = run.write("ahu-1/supply-air-setpoint", Value::Number(17.0));
    assert_eq!(auto, Err(Refused::Silent));
    let turning = run.is("ahu-1/supply-fan");
    assert!((90.0..100.0).contains(&turning), "{turning}%");
    run.run(30 * SECOND);
    let slower = run.is("ahu-1/supply-fan");
    assert!((40.0..60.0).contains(&slower), "{slower}%");
    run.run(MINUTE);
    for motor in ["supply-fan", "extract-fan", "wheel", "dampers"] {
        assert_eq!(run.is(&format!("ahu-1/{motor}")), 0.0, "{motor}");
    }
    assert!(run.is("ahu-1/air-flow").abs() < 1.0);
    // It has no spring, so it stays where it was.
    assert_eq!(run.is("ahu-1/heating-valve"), valve);
    // Nobody reports that it runs.
    assert_eq!(run.reports("ahu-1/running"), OFF);
    assert_eq!(run.is("substation-1/pump"), 100.0);
}

#[test]
fn a_unit_starts_again_by_itself_with_its_last_setpoints() {
    let mut run = Run::new(office(AT_WORK));
    run.give_the_fans_a_fixed_speed();
    let setpoint = "ahu-1/supply-air-setpoint";
    assert_eq!(run.write(setpoint, Value::Number(17.0)), Ok(()));
    let speed = "ahu-1/fan-speed-setpoint";
    assert_eq!(run.write(speed, Value::Number(80.0)), Ok(()));
    run.run(10 * MINUTE);
    run.switch(UNIT, OFF);
    run.run(10 * MINUTE);
    run.switch(UNIT, ON);

    // It takes 20 s to start, as its description says.
    let start = run.seconds_until(60, |it| it.answers("ahu-1"));
    assert!((19.0..=20.0).contains(&start), "{start} s");
    assert_eq!(run.values(setpoint).commanded, Some(Value::Number(17.0)));
    assert_eq!(run.values(speed).commanded, Some(Value::Number(80.0)));
    // The dampers open first, as at any other start.
    assert_eq!(run.is("ahu-1/supply-fan"), 0.0);
    let fans = run.seconds_until(180, |it| it.is("ahu-1/supply-fan") > 0.0);
    assert!(fans > 50.0, "{fans} s");
    run.run(30 * MINUTE);
    assert_eq!(run.is("ahu-1/supply-fan"), 80.0);
    assert_eq!(run.reports("ahu-1/running"), ON);
    let supply = run.is("ahu-1/supply-air");
    assert!((supply - 17.0).abs() < 0.5, "{supply} °C");
}

#[test]
fn a_frost_trip_that_nobody_has_seen_is_still_there_after_a_power_cut() {
    let mut run = Run::new(office(AT_WORK));
    run.give_the_fans_a_fixed_speed();
    run.change(Command::ChangePhysically {
        point: point("outdoor/temperature"),
        value: Value::Number(-15.0),
    });
    run.set_hand("ahu-1/wheel", 0.0);
    run.set_hand("ahu-1/heating-valve", 0.0);
    let has_tripped = |it: &Run| it.reports("ahu-1/frost-alarm") == ON;
    run.seconds_until(1800, has_tripped);
    for motor in ["ahu-1/wheel", "ahu-1/heating-valve"] {
        run.change(Command::SetAuto {
            point: point(motor),
        });
    }

    run.switch(UNIT, OFF);
    run.run(10 * MINUTE);
    run.switch(UNIT, ON);
    run.run(20 * MINUTE);
    // The coil is warm again, but nobody has looked at it.
    let water = run.is("ahu-1/coil-return-water");
    assert!(water > 15.0, "{water} °C");
    assert!(has_tripped(&run));
    assert_eq!(run.is("ahu-1/supply-fan"), 0.0);

    assert_eq!(run.write("ahu-1/alarm-acknowledge", ON), Ok(()));
    run.run(5 * MINUTE);
    assert!(!has_tripped(&run));
    assert_eq!(run.is("ahu-1/supply-fan"), 100.0);
}

#[test]
fn a_controller_restarts_as_it_was_built_and_a_meter_goes_on_counting() {
    let mut run = Run::new(office(AT_WORK));
    run.run(HOUR);
    let heat = |it: &Run| match it.reports("substation-1/energy") {
        Value::Number(energy) => energy,
        Value::Switch(_) => panic!("a number"),
    };
    let (counted, electricity) = (heat(&run), run.is("main-board-1/energy"));
    assert!(
        counted > 0.0 && electricity > 1.0,
        "{counted}, {electricity}"
    );
    run.switch(MAIN, OFF);
    run.run(MINUTE);
    run.switch(MAIN, ON);
    run.run(MINUTE);
    assert!(heat(&run) >= counted);
    assert!(run.is("main-board-1/energy") >= electricity);
    assert_eq!(run.is("substation-1/pump"), 100.0);
}

/// Only the core itself carries on. `bms/tests/with_core.rs` shows the same of the BMS.
#[test]
fn with_the_main_breaker_open_nothing_works_and_the_building_cools() {
    const ROOMS: [&str; 3] = ["open-office-2", "meeting-room", "quiet-room"];
    let mut run = Run::new(office(AT_NIGHT));
    run.run(HOUR);
    let warm = ROOMS.map(|it| run.room(it));
    let outdoors = run.is("outdoor/temperature");
    run.switch(MAIN, OFF);
    let devices = [
        "ahu-1",
        "substation-1",
        "weather-station-1",
        "room-unit-1",
        "room-unit-2",
        "room-unit-3",
        "room-unit-4",
        "main-board-1",
        "floor-board-2",
        "energy-meter-1",
        "room-unit-5",
        "hot-water-station-1",
        "room-unit-7",
        "room-unit-8",
        "room-unit-9",
        "room-unit-6",
        "floor-board-1",
        "refrigeration-plant-1",
        "evaporator-1",
        "evaporator-2",
        "chiller-1",
        "buffer-tank-1",
        "dry-cooler-1",
        "supply-damper-1",
        "supply-damper-2",
        "supply-damper-3",
        "supply-damper-4",
        "extract-damper-1",
        "extract-damper-2",
        "extract-damper-3",
        "extract-damper-4",
        "supply-damper-5",
        "supply-damper-6",
        "extract-damper-5",
        "extract-damper-6",
        "cold-water-pump-1",
        "server-rack-1",
        "room-cooler-1",
        "room-unit-10",
        "supply-damper-7",
        "extract-damper-7",
        "room-unit-11",
        "room-unit-12",
        "room-unit-13",
        "room-unit-14",
        "floor-board-3",
        "supply-damper-8",
        "supply-damper-9",
        "supply-damper-10",
        "extract-damper-8",
        "extract-damper-9",
        "extract-damper-10",
    ];
    assert_eq!(run.silent(), devices);
    run.run(5 * MINUTE);
    for motor in [
        "ahu-1/supply-fan",
        "substation-1/pump",
        "radiator-1/heating-valve",
    ] {
        assert_eq!(run.is(motor), 0.0, "{motor}");
    }
    assert_eq!(run.is("main-board-1/power"), 0.0);
    assert_eq!(run.is("main-board-1/voltage-l1"), 0.0);
    assert_eq!(run.clock.simulated().electricity_supplied(), Some(0.0));

    run.run(3 * HOUR);
    for (room, before) in ROOMS.iter().zip(warm) {
        let now = run.room(room);
        println!("{room}: {before:.2} °C, and {now:.2} °C after three hours");
        assert!(now < before - 0.5, "{room}: {before} °C, and then {now} °C");
    }
    // The weather and the time go on.
    assert!(run.is("outdoor/temperature") != outdoors);

    run.switch(MAIN, ON);
    run.run(5 * MINUTE);
    assert_eq!(run.silent(), [""; 0]);
    assert_eq!(run.is("substation-1/pump"), 100.0);
}

#[test]
fn the_heat_adds_up_through_a_power_cut() {
    let mut run = Run::new(office(AT_WORK));
    assert_balance(&mut run.clock, 10 * MINUTE);
    run.switch(FLOOR, OFF);
    assert_balance(&mut run.clock, 10 * MINUTE);
    run.switch(MAIN, OFF);
    assert_balance(&mut run.clock, 10 * MINUTE);
    run.switch(MAIN, ON);
    run.switch(FLOOR, ON);
    assert_balance(&mut run.clock, 10 * MINUTE);
}

/// 168 m² with 12.5 W/m² while the room is in use and 3.2 W/m² at night, half of it for the
/// lighting. The other rooms on the floor have 72 and 60 m².
#[test]
fn lamps_and_sockets_follow_the_hours_at_which_people_work() {
    let floor = 168.0 + 72.0 + 60.0;
    // The board and the room units use a few watts, and the cables lose some.
    let is_near = |power: f64, expected: f64| (0.0..0.03).contains(&(power - expected));
    let mut night = Run::new(office(AT_NIGHT));
    night.run(MINUTE);
    let power = night.is("floor-board-2/power");
    assert!(is_near(power, floor * 3.2 / 1000.0), "{power} kW at night");

    let mut day = Run::new(office(AT_WORK));
    day.run(MINUTE);
    let power = day.is("floor-board-2/power");
    assert!(is_near(power, floor * 12.5 / 1000.0), "{power} kW by day");
    // The servers never rest. Their meter also has the lamps of their room, 60 m² with 4 W/m², and
    // the fans of their cooler, which use about 0.35 kW.
    assert!(is_near(day.is("server-rack-1/power") + 0.01, 6.2));
    let servers = day.is("energy-meter-1/power");
    assert!((6.6..6.9).contains(&servers), "{servers} kW");

    let half = 168.0 * 12.5 / 2000.0;
    day.switch(LIGHTS, OFF);
    let dark = day.is("floor-board-2/power");
    assert!(
        (power - dark - half).abs() < 0.01,
        "{power} kW, then {dark}"
    );
    day.switch(SOCKETS, OFF);
    let empty = day.is("floor-board-2/power");
    assert!(
        (dark - empty - half).abs() < 0.01,
        "{dark} kW, then {empty}"
    );
}

#[test]
fn a_dark_room_gets_colder_than_one_with_lights_and_computers() {
    let mut lit = Run::new(office(AT_WORK));
    let mut dark = Run::new(office(AT_WORK));
    dark.switch(LIGHTS, OFF);
    dark.switch(SOCKETS, OFF);
    lit.run(HOUR);
    dark.run(HOUR);
    let (lit, dark) = (lit.room("open-office-2"), dark.room("open-office-2"));
    assert!(dark < lit - 0.3, "{lit} °C, and {dark} °C without power");
}

/// `heater-1` in the open office, as it comes from the library.
fn heater(name: &str, type_id: &str, kilowatts: f64) -> Command {
    let heater = json!({
        "id": name,
        "name": "Heater",
        "type": type_id,
        "room": "open-office-2",
        "position": { "x_m": 6, "y_m": 6, "z_m": 3.6 },
        "sizes": { "power": { "value": kilowatts, "unit": "kW" } },
        "settings": { "setpoint": { "value": 35, "unit": "°C" } },
    });
    Command::Edit(Edit::Add {
        equipment: serde_json::from_value(heater).expect("equipment"),
        connections: vec![],
    })
}

#[test]
fn what_is_added_is_plugged_in_and_dead_when_it_is_unplugged() {
    let mut run = Run::new(office(AT_WORK));
    run.change(heater("heater-1", "electric-heater", 2.0));
    let connections = run.clock.simulated().building().connections().to_vec();
    let mut cables = connections.iter().filter(|it| it.to.id == id("heater-1"));
    let cable = cables.next().expect("a cable");
    assert_eq!(cable.from.id, id("sockets-1"));
    assert_eq!(cable.from.port, id("outlet"));
    run.run(MINUTE);
    assert_eq!(run.is("heater-1/power"), 2.0);

    run.switch(SOCKETS, OFF);
    assert_eq!(run.is("heater-1/power"), 0.0);
    run.switch(SOCKETS, ON);
    run.run(MINUTE);
    assert_eq!(run.is("heater-1/power"), 2.0);

    run.change(Command::Edit(Edit::Disconnect {
        connection: cable.id.clone(),
    }));
    run.run(MINUTE);
    assert_eq!(run.is("heater-1/power"), 0.0);
    assert!(!run.answers("heater-1"));
    run.change(Command::Undo);
    run.run(MINUTE);
    assert_eq!(run.is("heater-1/power"), 2.0);
}

/// As the app does from its form. The radiator has pipes, and no place for a cable.
#[test]
fn a_heater_in_the_place_of_a_radiator_gets_a_cable_and_gives_heat() {
    let mut run = Run::new(office(AT_WORK));
    let before = run.clock.simulated().building().clone();
    run.change(Command::Edit(Edit::Replace {
        equipment: id("radiator-1"),
        type_id: id("electric-heater"),
        sizes: [].into(),
    }));
    run.change(Command::ChangePhysically {
        point: point("outdoor/temperature"),
        value: Value::Number(-15.0),
    });
    run.change(Command::Edit(Edit::ChangeSetting {
        equipment: id("radiator-1"),
        setting: id("setpoint"),
        value: Value::Number(30.0),
    }));
    let building = run.clock.simulated().building().clone();
    let mut all = building.connections().iter();
    let cable = all
        .find(|it| it.to.id == id("radiator-1"))
        .expect("a cable");
    assert_eq!(cable.to.port, id("power"));
    run.run(MINUTE);
    assert!(run.answers("radiator-1"));
    assert_eq!(run.is("radiator-1/power"), 2.0);

    for _ in 0..3 {
        run.change(Command::Undo);
    }
    assert_eq!(run.clock.simulated().building(), &before);
}

/// Someone writes into the description of their own heater what it needs, while it runs.
#[test]
fn own_equipment_that_needs_power_from_now_on_is_plugged_in() {
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join("my-heater");
    fs::create_dir(&folder).expect("a folder");
    let file = folder.join("equipment.json");
    let needs_power = read_json(&repository().join("equipment/electric-heater/equipment.json"));
    let mut without = needs_power.clone();
    without.as_object_mut().expect("an object").remove("power");
    let own = |json: &Json| {
        fs::write(&file, json.to_string()).expect("a file");
        load(&folder).expect("a valid type")
    };
    let mut types = library();
    types.extend([own(&without)]);
    let mut run = Run::new(changed("templates/office", &types, |_, _| {}));
    run.change(heater("heater-1", "my-heater", 2.0));
    let cables = |it: &Run| {
        let building = it.clock.simulated().building().clone();
        let mut all = building.connections().iter();
        all.any(|it| it.to.id == id("heater-1"))
    };
    assert!(!cables(&run));

    let types = OwnTypes {
        types: [own(&needs_power)].into(),
        problems: vec![],
    };
    run.clock.control().send(Request::UseEquipment(types));
    run.run(MINUTE);
    assert!(cables(&run) && run.answers("heater-1"));
    assert_eq!(run.is("heater-1/power"), 2.0);
}

/// A type of the user's own in the folder of a test, whose file can change.
struct OwnHeater {
    _folder: TempDir,
    path: PathBuf,
}

impl OwnHeater {
    fn new() -> Self {
        let folder = TempDir::new().expect("a temporary folder");
        let path = folder.path().join("my-heater");
        fs::create_dir(&path).expect("a folder");
        Self {
            _folder: folder,
            path,
        }
    }

    /// The electric heater of the library, with or without what it says of its power.
    fn as_it_is_now(&self, needs_power: bool) -> Library {
        let mut json = read_json(&repository().join("equipment/electric-heater/equipment.json"));
        if !needs_power {
            json.as_object_mut().expect("an object").remove("power");
        }
        fs::write(self.path.join("equipment.json"), json.to_string()).expect("a file");
        [load(&self.path).expect("a valid type")].into()
    }
}

/// What a user may try when their heater is dead: they delete what it says of its power.
#[test]
fn a_dead_heater_starts_when_its_type_needs_no_power_any_more() {
    let own = OwnHeater::new();
    let mut types = library();
    types.extend(own.as_it_is_now(true));
    let mut run = Run::new(changed("templates/office", &types, |_, _| {}));
    run.change(heater("heater-1", "my-heater", 2.0));
    run.run(MINUTE);
    run.switch(SOCKETS, OFF);
    run.run(MINUTE);
    assert!(!run.answers("heater-1"));
    assert_eq!(run.is("heater-1/power"), 0.0);

    let types = OwnTypes {
        types: own.as_it_is_now(false),
        problems: vec![],
    };
    run.clock.control().send(Request::UseEquipment(types));
    run.run(MINUTE);
    assert!(run.answers("heater-1"));
    assert_eq!(run.is("heater-1/power"), 2.0);
    assert_balance(&mut run.clock, MINUTE);
}

/// `ahu-1` of `one-room` must work, and use electricity from outside the building.
#[track_caller]
fn assert_the_unit_works_without_a_supply(run: &mut Run) {
    assert_eq!(run.clock.simulated().electricity_supplied(), None);
    run.run(10 * MINUTE);
    assert_eq!(run.silent(), [""; 0]);
    assert_eq!(run.reports("ahu-1/running"), ON);
    for motor in ["supply-fan", "extract-fan", "dampers", "wheel"] {
        assert_eq!(run.is(&format!("ahu-1/{motor}")), 100.0, "{motor}");
    }
    let reports = run.clock.simulated().heat_reports();
    let fan = reports.iter().find(|it| it.part() == "ahu-1/supply-fan");
    assert!(fan.expect("a report").electricity() > 50.0);
    assert_balance(&mut run.clock, MINUTE);
}

#[test]
fn a_dead_unit_starts_when_the_building_has_no_supply_any_more() {
    let mut run = Run::new(changed("buildings/one-room", &library(), |_, _| {}));
    run.run(10 * MINUTE);
    run.change(Command::Edit(Edit::Disconnect {
        connection: id("ahu-1-cable"),
    }));
    run.run(2 * MINUTE);
    assert_eq!(run.silent(), ["ahu-1"]);
    assert_eq!(run.is("ahu-1/supply-fan"), 0.0);
    run.change(Command::Edit(Edit::Remove {
        equipment: id("electricity-supply-1"),
    }));
    assert_the_unit_works_without_a_supply(&mut run);
}

#[test]
fn everything_starts_again_when_a_supply_without_cables_is_undone() {
    let is_electric =
        |it: &Json| it["medium"] == "electricity" || it["type"] == "electricity-supply";
    let with = changed("buildings/one-room", &library(), |_, _| {});
    let mut all = with.equipment().iter();
    let supply = all.find(|it| it.id == id("electricity-supply-1"));
    let supply = supply.expect("a supply").clone();
    let mut run = Run::new(changed("buildings/one-room", &library(), |name, json| {
        if let "equipment.json" | "connections.json" = name {
            let list = json.as_object_mut().expect("an object").values_mut().next();
            let list = list.and_then(Json::as_array_mut).expect("a list");
            list.retain(|it| !is_electric(it));
        }
    }));
    run.run(10 * MINUTE);
    run.change(Command::Edit(Edit::Add {
        equipment: supply,
        connections: vec![],
    }));
    run.run(2 * MINUTE);
    assert_eq!(run.silent(), ["ahu-1", "room-unit-1"]);
    assert_eq!(run.is("ahu-1/supply-fan"), 0.0);

    // Also when it goes on from a moment right after the change, before the units have started.
    run.change(Command::Undo);
    let (send, sent) = channel();
    let look = move |now, simulation: &Simulation| {
        send.send(simulation.save_moment(now)).expect("listens");
    };
    run.clock.control().send(Request::Look(Box::new(look)));
    run.run(STEP);
    let moment = sent.recv().expect("a moment");
    let building = Building::clone(run.clock.simulated().building());
    let clock = Simulation::start_from(building, &moment).expect("the same building");
    let mut other = Run { clock };
    other.clock.control().set_mode(Mode::Batch);
    assert_eq!(
        other.clock.simulated().differences().expect("a list")[..],
        []
    );
    for run in [&mut run, &mut other] {
        assert_the_unit_works_without_a_supply(run);
    }
}

#[test]
fn too_much_at_one_breaker_trips_it_and_a_hand_switches_it_on_again() {
    let mut run = Run::new(office(AT_WORK));
    run.change(heater("heater-1", "electric-heater", 6.0));
    // 26 A at one phase of a breaker of 16 A, and the computers.
    let is_off = |it: &Run| it.values(SOCKETS).true_value == Some(OFF);
    let time = run.seconds_until(600, is_off);
    println!("it tripped after {time} s");
    assert!(time > 10.0, "{time} s");
    run.run(MINUTE);
    assert_eq!(run.is("heater-1/power"), 0.0);
    assert!(!run.answers("heater-1"));
    // Its handle is as one that a hand has moved, but it is known what did it.
    assert_eq!(run.tripped(), [SOCKETS]);
    assert!(!run.has_power("sockets-1") && run.has_power("lighting-1"));
    // The next breaker is made for more.
    assert!(run.answers("floor-board-2"));

    let trip = run.clock.simulated().points().activity().last().cloned();
    let trip = trip.expect("a change");
    assert_eq!(trip.who, Sender::Device);
    let expected = What::Point {
        point: point(SOCKETS),
        change: Change::Protection,
        old: ON,
        new: OFF,
    };
    assert_eq!(trip.what, expected);

    run.change(Command::Edit(Edit::Remove {
        equipment: id("heater-1"),
    }));
    let before = run.is("floor-board-2/power");
    run.switch(SOCKETS, ON);
    assert_eq!(run.tripped(), [""; 0]);
    assert!(run.has_power("sockets-1"));
    run.run(10 * MINUTE);
    assert!(!is_off(&run));
    assert!(run.is("floor-board-2/power") > before + 1.0);
    run.switch(SOCKETS, OFF);
    assert_eq!(run.tripped(), [""; 0]);
}

/// The type of a user has a place for a cable, but says nothing about its power.
#[test]
fn equipment_that_does_not_tell_what_it_needs_always_has_power() {
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join("my-heater");
    fs::create_dir(&folder).expect("a folder");
    let mut own = read_json(&repository().join("equipment/electric-heater/equipment.json"));
    own.as_object_mut().expect("an object").remove("power");
    fs::write(folder.join("equipment.json"), own.to_string()).expect("a file");
    let mut types = library();
    types.extend([load(&folder).expect("a valid type")]);

    let mut run = Run::new(changed("templates/office", &types, |_, _| {}));
    run.change(heater("heater-1", "my-heater", 2.0));
    run.switch(MAIN, OFF);
    run.run(MINUTE);
    assert!(run.answers("heater-1"));
    assert_eq!(run.is("heater-1/power"), 2.0);
    assert_balance(&mut run.clock, MINUTE);
}

/// As every building from before there was electricity.
#[test]
fn everything_has_power_in_a_building_without_a_supply() {
    let without = changed("buildings/one-room", &library(), |name, json| {
        if let "equipment.json" | "connections.json" = name {
            let list = json.as_object_mut().expect("an object").values_mut().next();
            let list = list.and_then(Json::as_array_mut).expect("a list");
            list.retain(|it| it["medium"] != "electricity" && it["type"] != "electricity-supply");
        }
    });
    let with = changed("buildings/one-room", &library(), |_, _| {});
    let (mut without, mut with) = (Run::new(without), Run::new(with));
    without.run(2 * HOUR);
    with.run(2 * HOUR);
    assert_eq!(without.silent(), [""; 0]);
    assert_eq!(without.clock.simulated().electricity_supplied(), None);
    assert_eq!(without.is("ahu-1/air-flow"), with.is("ahu-1/air-flow"));
    // The room unit is a watt warmer.
    let (without, with) = (without.room("room-1"), with.room("room-1"));
    assert!((with - without).abs() < 0.01, "{without} °C, {with} °C");
}

#[test]
fn a_run_goes_on_from_a_moment_without_power_as_if_it_had_never_stopped() {
    let mut run = Run::new(office(AT_WORK));
    run.run(5 * MINUTE);
    run.switch(UNIT, OFF);
    run.switch(FLOOR, OFF);
    run.run(MINUTE);
    run.switch(FLOOR, ON);
    // The unit has no power, and the room units are about to start.
    run.run(5 * SECOND);
    let (send, sent) = channel();
    let look = move |now, simulation: &Simulation| {
        send.send(simulation.save_moment(now)).expect("listens");
    };
    run.clock.control().send(Request::Look(Box::new(look)));
    run.run(STEP);
    let moment: SavedMoment = sent.recv().expect("a moment");
    let moment = SavedMoment::read("moment.json", &moment.to_text()).expect("a moment");

    // The breakers stand where they stood when the building was saved.
    let building = Building::clone(run.clock.simulated().building());
    let clock = Simulation::start_from(building, &moment).expect("the same building");
    let mut other = Run { clock };
    assert_eq!(
        other.clock.simulated().differences().expect("a list")[..],
        []
    );
    other.clock.control().set_mode(Mode::Batch);
    other.run(STEP);
    for it in [&mut run, &mut other] {
        it.run(MINUTE);
        it.switch(UNIT, ON);
        it.run(5 * MINUTE);
    }
    assert!(run.answers("ahu-1") && run.answers("room-unit-1"));
    let all = |it: &Run| -> Vec<_> {
        let points = it.clock.simulated().points().iter();
        points
            .map(|(device, spec, values)| (device.clone(), spec.value.id.clone(), values))
            .collect()
    };
    assert_eq!(all(&run), all(&other));
}

// What cannot be.

#[track_caller]
fn assert_refused(run: &mut Run, edit: Edit, reason: &str) {
    match run.ask(Command::Edit(edit)) {
        Err(Refused::BadBuilding(text)) => assert!(text.contains(reason), "{text}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_second_way_to_the_same_place_and_a_second_supply_are_refused() {
    let mut run = Run::new(office(AT_WORK));
    let building = run.clock.simulated().building().clone();
    let mut all = building.connections().iter();
    let mut loops = all
        .find(|it| it.id == id("floor-board-2-cable"))
        .expect("a cable")
        .clone();
    loops.id = id("another-way");
    loops.from.port = id("group-7");
    assert_refused(
        &mut run,
        Edit::Connect { connection: loops },
        "closes a loop",
    );

    let mut all = building.equipment().iter();
    let supply = all.find(|it| it.id == id("electricity-supply-1"));
    let mut second = supply.expect("a supply").clone();
    second.id = id("electricity-supply-2");
    let add = Edit::Add {
        equipment: second,
        connections: vec![],
    };
    assert_refused(&mut run, add, "can have one electricity supply");
}
