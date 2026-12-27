//! Changes of `buildings/one-room` and other buildings while they run, and undoing them.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::description::EquipmentType;
use bsim_core::equipment::{Library, library};
use bsim_core::model::commands::{BuildingChange, Edit};
use bsim_core::model::connection::{Connection, End, Medium};
use bsim_core::model::equipment::Equipment;
use bsim_core::model::room::Position;
use bsim_core::model::values::{Quantity, Value, Values as Sizes};
use bsim_core::model::{Building, Id, file};
use bsim_core::points::{
    Activity, Change, Decider, Kind, PointId, Points, Refused, Sender, Values, What,
};
use bsim_core::recorder::{Channel, Interval, Recorder, Version};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::json;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const ROOM: &str = "room-unit-1/room-temperature";
const SUPPLY_FAN: &str = "supply-fan-pressure";
const EXTRACT_FAN: &str = "extract-fan-pressure";

const OPEN: Value = Value::Switch(true);
const SHUT: Value = Value::Switch(false);

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn one_room() -> Building {
    load("buildings/one-room", &library())
}

fn load(folder: &str, library: &Library) -> Building {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    file::load(&root.join(folder), library).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

// The changes.

fn resize(equipment: &str, sizes: &[(&str, f64)]) -> Command {
    let sizes = sizes.iter();
    Command::Edit(Edit::Resize {
        equipment: id(equipment),
        sizes: sizes.map(|(it, to)| (id(it), Value::Number(*to))).collect(),
    })
}

/// Both fans, from 286 and 246 Pa.
fn larger_fans() -> Command {
    resize("ahu-1", &[(SUPPLY_FAN, 400.0), (EXTRACT_FAN, 344.0)])
}

/// `heater-1` as it comes from the library, with 2 kW. It is on below 24.5 °C.
fn heater() -> Equipment {
    let heater = json!({
        "id": "heater-1",
        "name": "Heater",
        "type": "electric-heater",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 1, "z_m": 0 },
        "settings": { "setpoint": { "value": 25, "unit": "°C" } },
    });
    serde_json::from_value(heater).expect("equipment")
}

fn add(equipment: Equipment) -> Command {
    Command::Edit(Edit::Add {
        equipment,
        connections: vec![],
    })
}

/// `radiator-1` as it comes from the library, on the outside wall. It is not connected.
fn radiator() -> Equipment {
    let radiator = json!({
        "id": "radiator-1",
        "name": "Radiator",
        "type": "radiator",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 0.1, "z_m": 0.15 },
    });
    serde_json::from_value(radiator).expect("equipment")
}

/// Connects ports of `radiator-1`, such as `heating-supply`, to those of others.
fn connect_radiator(ends: &[(&str, (&str, &str))]) -> Command {
    let ends = ends.iter().map(|(from, (to, port))| {
        let end = End {
            id: id(to),
            port: id(port),
        };
        (id(from), end)
    });
    Command::Edit(Edit::ConnectTo {
        equipment: id("radiator-1"),
        ends: ends.collect(),
    })
}

const TO_SUPPLY: (&str, (&str, &str)) = ("heating-supply", ("shut-off-valve-1", "outlet"));
const TO_RETURN: (&str, (&str, &str)) = ("heating-return", ("heat-source-1", "return"));

fn replace(equipment: &str, with: &str, sizes: &[(&str, f64)]) -> Command {
    let sizes = sizes.iter();
    Command::Edit(Edit::Replace {
        equipment: id(equipment),
        type_id: id(with),
        sizes: sizes.map(|(it, to)| (id(it), Value::Number(*to))).collect(),
    })
}

fn remove(equipment: &str) -> Command {
    Command::Edit(Edit::Remove {
        equipment: id(equipment),
    })
}

/// Puts `heater-1` with its middle at `x` and `y`, on the floor of the room.
fn move_heater(x_m: f64, y_m: f64, rotation_deg: f64) -> Command {
    Command::Edit(Edit::Move {
        equipment: id("heater-1"),
        room: Some(id("room-1")),
        position: Position { x_m, y_m, z_m: 0.0 },
        rotation_deg,
    })
}

fn set(equipment: &str, setting: &str, value: Value) -> Command {
    Command::Edit(Edit::ChangeSetting {
        equipment: id(equipment),
        setting: id(setting),
        value,
    })
}

fn turn_valve(value: Value) -> Command {
    Command::Edit(Edit::MoveByHand {
        equipment: id("shut-off-valve-1"),
        actuator: id("open"),
        value,
    })
}

fn duct(name: &str, from: (&str, &str), to: (&str, &str)) -> Connection {
    let end = |(place, port)| End {
        id: id(place),
        port: id(port),
    };
    let size = |value, unit: &str| Quantity {
        value: Value::Number(value),
        unit: Some(unit.to_owned()),
        source: None,
    };
    Connection {
        id: id(name),
        medium: Medium::Air,
        from: end(from),
        to: end(to),
        sizes: Sizes::from([
            (id("length"), size(6.0, "m")),
            (id("diameter"), size(250.0, "mm")),
        ]),
        route: vec![],
    }
}

fn second_supply_duct() -> Command {
    let connection = duct("second-duct", ("ahu-1", "supply-air"), ("room-1", "air"));
    Command::Edit(Edit::Connect { connection })
}

fn disconnect(connection: &str) -> Command {
    Command::Edit(Edit::Disconnect {
        connection: id(connection),
    })
}

fn write(who: Sender, id: &str, value: f64) -> Command {
    Command::Write {
        who,
        point: point(id),
        value: Value::Number(value),
    }
}

/// The building at work, at −10 °C outdoors.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// After `time` at work.
    fn after(time: Duration) -> Self {
        Self::of(one_room(), time)
    }

    fn of(building: Building, time: Duration) -> Self {
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        let mut run = Self { clock };
        run.run(time);
        run
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// Sends a command, which is applied right before the next step.
    fn send(&self, command: Command) -> Receiver<Result<(), Refused>> {
        let (answer, answered) = channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("someone listens"));
        self.clock.control().send(Request::Change(command, answer));
        answered
    }

    /// Applies commands, and takes one step.
    #[track_caller]
    fn change(&mut self, commands: impl IntoIterator<Item = Command>) {
        let answers: Vec<_> = commands.into_iter().map(|it| self.send(it)).collect();
        self.run(STEP);
        for answer in answers {
            assert_eq!(answer.recv(), Ok(Ok(())));
        }
    }

    /// Checks that a command is refused for this reason and changes nothing.
    #[track_caller]
    fn assert_refused(&mut self, command: Command, reason: &str) {
        let before = self.building().clone();
        let listed = self.activity().len();
        let answer = self.send(command);
        self.run(STEP);
        let refused = answer.recv().expect("an answer").expect_err("it is wrong");
        assert_eq!(refused.to_string(), reason);
        assert_eq!(*self.building(), before);
        assert_eq!(self.activity().len(), listed);
    }

    fn building(&self) -> &Building {
        self.clock.simulated().building()
    }

    fn activity(&self) -> &[Activity] {
        self.clock.simulated().points().activity()
    }

    /// Who made each change of the building, what it was, and whether it was undone.
    fn building_changes(&self) -> Vec<(BuildingChange, bool)> {
        let changes = self.activity().iter().filter_map(|it| match &it.what {
            What::Building(change) => {
                assert_eq!(it.who, Sender::You);
                Some((change.clone(), it.is_undo))
            }
            What::Point { .. } => None,
        });
        changes.collect()
    }

    fn values(&self, id: &str) -> Values {
        let values = self.clock.simulated().points().values(&point(id));
        values.unwrap_or_else(|| panic!("no {id}"))
    }

    fn has(&self, id: &str) -> bool {
        let points = self.clock.simulated().points();
        points.values(&point(id)).is_some()
    }

    fn true_value(&self, id: &str) -> f64 {
        number(self.values(id).true_value)
    }

    fn commanded(&self, id: &str) -> f64 {
        number(self.values(id).commanded)
    }

    /// Every point, with its values.
    fn all_values(&self) -> BTreeMap<String, (Kind, Values)> {
        let points = self.clock.simulated().points();
        let points = points.iter().map(|(device, spec, values)| {
            let id = format!("{device}/{}", spec.value.id);
            (id, (spec.kind.clone(), values))
        });
        points.collect()
    }
}

#[track_caller]
fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is not a number"),
    }
}

#[track_caller]
fn assert_within(what: &str, now: f64, before: f64, limit: f64) {
    let change = (now - before).abs();
    assert!(
        change <= limit,
        "{what} went from {before} to {now}, which is more than {limit}"
    );
}

// Nothing jumps.

/// The fans are replaced and a 2 kW heater is placed, both in the same step. Every
/// other value may then change only as much as physics allows.
///
/// - **The room.** Its air holds 325 kJ/K (270 m³). The heater gives 2 kW, and the
///   air handling unit can give at most the 4 kW of its coil. In half a second that
///   is 3 kJ, or 0.01 K.
/// - **The water in the coil.** 1 l holds 4.2 kJ/K. The 4 kW that the coil can give
///   take 2 kJ from it in half a second, or 0.5 K.
/// - **The air in the unit.** Air has no store of its own there, so it follows its
///   flow at once. The wheel and the coil have not changed their temperature yet.
///   They warm a larger flow a little less: when the flow grows by a share, the air
///   gets at most that share less warm on its way from outdoors.
/// - **Motors** move no faster than their travel time, 60 s or more, allows.
/// - **Measured values** may also change by their noise and rounding.
#[test]
fn a_larger_fan_and_a_new_heater_make_nothing_else_jump() {
    const ROOM_LIMIT: f64 = (2000.0 + 4000.0) * 0.5 / 325_000.0;
    const WATER_LIMIT: f64 = 4000.0 * 0.5 / 4180.0;
    const MOTOR_LIMIT: f64 = 100.0 * 0.5 / 60.0 + 1e-9;
    /// What a controller asks for: 4% for each K, and it measures less than 1 K off.
    const COMMAND_LIMIT: f64 = 4.0;

    let mut run = Run::after(HOUR);
    let before = run.all_values();
    run.change([larger_fans(), add(heater())]);
    let after = run.all_values();

    let flow = |all: &BTreeMap<String, (Kind, Values)>| number(all["ahu-1/air-flow"].1.true_value);
    let mut compared = 0;
    let growth = flow(&after) / flow(&before) - 1.0;
    assert!((0.05..0.3).contains(&growth), "{growth}");

    for (id, (kind, old)) in &before {
        let now = after[id].1;
        // The pressure and the flow are what a larger fan is for, and it takes more electricity.
        let is_effect = [
            "ahu-1/air-flow",
            "ahu-1/filter-pressure-drop",
            "ahu-1/supply-duct-pressure",
            "ahu-1/extract-duct-pressure",
            "ahu-1/supply-fan-power",
            "ahu-1/extract-fan-power",
        ]
        .contains(&id.as_str());
        let limit = match id.as_str() {
            "room-unit-1/room-temperature" | "ahu-1/extract-air" => ROOM_LIMIT,
            // Without a chilled beam, it hangs in the air.
            "room-unit-1/cold-surface" => ROOM_LIMIT,
            // At 21 °C, air that gets 1 K warmer has about 3% less relative humidity.
            "room-unit-1/humidity" => 5.0 * ROOM_LIMIT,
            "ahu-1/coil-return-water" => WATER_LIMIT,
            "ahu-1/after-wheel" | "ahu-1/supply-air" => {
                growth * (number(old.true_value) - number(before["ahu-1/outdoor-air"].1.true_value))
            }
            _ if matches!(kind, Kind::Actuator(_)) => MOTOR_LIMIT,
            _ => 0.0,
        };
        if !matches!(old.true_value, Some(Value::Number(_))) {
            assert_eq!(now, *old, "{id}");
            continue;
        }
        let (new_true, old_true) = (number(now.true_value), number(old.true_value));
        if !is_effect {
            assert_within(id, new_true, old_true, limit);
            compared += 1;
        }
        if let Kind::Sensor(sensor) = kind {
            // Everything was steady, so the sensor felt the old value.
            let followed = 1.0 - (-0.5 / sensor.delay.as_secs_f64()).exp();
            let limit = followed * ((new_true - old_true).abs() + 1.0)
                + 8.0 * sensor.noise
                + sensor.rounding;
            assert_within(id, number(now.measured), number(old.measured), limit);
        }
        assert_eq!(now.decider, old.decider, "{id}");
        if let (Some(Value::Number(now)), Some(Value::Number(old))) = (now.commanded, old.commanded)
        {
            assert_within(id, now, old, COMMAND_LIMIT);
        }
    }

    assert_eq!(run.true_value("heater-1/power"), 2.0);
    let jump = |id: &str| (run.true_value(id) - number(before[id].1.true_value)).abs();
    println!(
        "measured: room {:.4} °C (limit {ROOM_LIMIT:.4}), coil water {:.3} °C (limit \
         {WATER_LIMIT:.2}), {compared} values within what physics allows in half a second",
        jump(ROOM),
        jump("ahu-1/coil-return-water"),
    );

    // Nothing was only put off either.
    for _ in 0..steps_in(MINUTE) {
        let (room, water) = (
            run.true_value(ROOM),
            run.true_value("ahu-1/coil-return-water"),
        );
        run.run(STEP);
        assert_within(ROOM, run.true_value(ROOM), room, ROOM_LIMIT);
        let id = "ahu-1/coil-return-water";
        assert_within(id, run.true_value(id), water, WATER_LIMIT);
    }
    let mut without = Run::after(HOUR + STEP + MINUTE);
    without.run(10 * MINUTE);
    run.run(10 * MINUTE);
    assert!(run.true_value(ROOM) > without.true_value(ROOM) + 0.5);
}

/// The limits above leave some room. A change that has nothing to do with the rest
/// leaves none: every other value is the same to the last bit, for a whole hour.
#[test]
fn building_the_networks_again_changes_nothing_by_itself() {
    let mut run = Run::after(HOUR);
    let mut without = Run::after(HOUR);
    run.change([set("room-unit-1", "setpoint", Value::Number(19.0))]);
    without.run(STEP);
    for _ in 0..60 {
        let (mut all, mut expected) = (run.all_values(), without.all_values());
        // What the room unit asks of radiators follows the setpoint. There are none here.
        for id in ["room-unit-1/setpoint", "room-unit-1/radiator-valve"] {
            all.remove(id);
            expected.remove(id);
        }
        assert_eq!(all, expected);
        run.run(MINUTE);
        without.run(MINUTE);
    }
}

#[test]
fn a_new_heater_leaves_the_air_handling_unit_as_it_is() {
    let mut run = Run::after(HOUR);
    let mut without = Run::after(HOUR);
    run.change([add(heater())]);
    without.run(STEP);
    let all = run.all_values();
    for (id, values) in without.all_values() {
        // Its own noise comes before that of the room unit, which then differs.
        if !id.starts_with("room-unit-1/") {
            assert_eq!(all[&id], values, "{id}");
        }
    }
    // It is on at once, which the room feels a little and the unit only later.
    assert_eq!(run.true_value("heater-1/power"), 2.0);
    let warmer = run.true_value(ROOM) - without.true_value(ROOM);
    assert!(warmer > 0.0 && warmer < 0.005, "{warmer} K");
    // Its sensor feels the room as it is now, not as it was at the start.
    let measured = number(run.values("heater-1/room-temperature").measured);
    assert_within("the new sensor", measured, run.true_value(ROOM), 0.6);
}

/// The new parts bring heat with them, or take it away. The rest must add up.
#[test]
fn heat_adds_up_through_every_change() {
    let mut run = Run::after(HOUR);
    for command in [
        larger_fans(),
        // The fans, the wheel and the coil.
        resize("ahu-1", &[("air-flow", 250.0), ("coil-power", 6.0)]),
        add(heater()),
        turn_valve(SHUT),
        second_supply_duct(),
        remove("heater-1"),
        set("heat-source-1", "supply-temperature", Value::Number(80.0)),
        turn_valve(OPEN),
        Command::Undo,
        Command::Undo,
    ] {
        let answer = run.send(command);
        assert_balance(&mut run.clock, 20 * MINUTE);
        assert_eq!(answer.recv(), Ok(Ok(())));
    }
}

#[test]
fn hand_protection_and_what_the_network_wrote_stay() {
    let mut run = Run::after(HOUR);
    let wheel = point("ahu-1/wheel");
    let value = Value::Number(0.0);
    run.change([
        turn_valve(SHUT),
        Command::SetHand {
            point: wheel,
            value,
        },
        write(Sender::Bms, "ahu-1/supply-air-setpoint", 22.0),
    ]);
    run.run(10 * MINUTE);
    let is_tripped = |run: &Run| run.values("ahu-1/frost-alarm").measured == Some(OPEN);
    assert!(is_tripped(&run));

    run.change([larger_fans(), add(heater())]);
    run.run(10 * MINUTE);
    assert!(is_tripped(&run));
    assert_eq!(run.true_value("ahu-1/air-flow").round(), 0.0);
    assert_eq!(run.values("ahu-1/wheel").decider, Some(Decider::Hand));
    let fan = run.values("ahu-1/supply-fan");
    assert_eq!(fan.decider, Some(Decider::Protection));
    assert_eq!(run.commanded("ahu-1/supply-air-setpoint"), 22.0);
}

// What each command does.

#[test]
fn a_larger_fan_moves_more_air_and_a_larger_coil_gives_more_heat() {
    let mut run = Run::after(HOUR);
    let flow = run.true_value("ahu-1/air-flow");
    run.change([larger_fans()]);
    assert!(run.true_value("ahu-1/air-flow") > 1.05 * flow);

    // Too cold for the wheel and the coil together.
    let setpoint = Value::Number(40.0);
    run.change([set("ahu-1", "supply-air-setpoint", setpoint)]);
    run.run(HOUR);
    let supply = run.true_value("ahu-1/supply-air");
    run.change([resize("ahu-1", &[("coil-power", 5.0)])]);
    run.run(HOUR);
    let warmer = run.true_value("ahu-1/supply-air") - supply;
    assert!(warmer > 0.5, "{warmer} K");
}

#[test]
fn a_heater_comes_and_goes_with_its_points() {
    let mut run = Run::after(MINUTE);
    run.change([add(heater())]);
    run.run(MINUTE);
    assert_eq!(run.true_value("heater-1/power"), 2.0);
    // The size and its source come from the library, the setpoint does not.
    let added = run.building().equipment().last().expect("the heater");
    assert_eq!(added.sizes, library()["electric-heater"].defaults.sizes);
    assert_eq!(added.settings["setpoint"].value, Value::Number(25.0));

    run.change([remove("heater-1")]);
    assert!(!run.has("heater-1/power"));
    assert_eq!(*run.building(), one_room());

    let id = id("heater-1");
    let added = BuildingChange::Added {
        equipment: id.clone(),
    };
    let removed = BuildingChange::Removed { equipment: id };
    assert_eq!(run.building_changes(), [(added, false), (removed, false)]);
}

#[test]
fn moving_a_heater_changes_only_where_it_stands() {
    let mut run = Run::after(HOUR);
    run.change([add(heater())]);
    let mut without = Run::after(HOUR);
    without.change([add(heater())]);
    let before = run.building().clone();

    run.change([move_heater(3.0, 7.0, 180.0)]);
    without.run(STEP);
    let moved = run.building().equipment().last().expect("the heater");
    assert_eq!((moved.position.x_m, moved.position.y_m), (3.0, 7.0));
    assert_eq!(moved.rotation_deg, 180.0);
    assert_eq!(run.all_values(), without.all_values());
    // To where it stands already
    run.change([move_heater(3.0, 7.0, 180.0)]);
    run.change([Command::Undo]);
    assert_eq!(*run.building(), before);

    let equipment = id("heater-1");
    let moved = BuildingChange::Moved { equipment };
    assert_eq!(
        run.building_changes()[1..],
        [(moved.clone(), false), (moved, true)]
    );
}

/// The room is 12.5 by 8 m, and 3 m high. The heater is 0.95 m wide, 0.34 m deep and
/// 0.71 m high.
#[test]
fn equipment_is_only_placed_where_all_of_it_is_in_the_room() {
    let heater_at = |x_m, y_m, z_m, rotation_deg| {
        let mut heater = heater();
        heater.position = Position { x_m, y_m, z_m };
        heater.rotation_deg = rotation_deg;
        add(heater)
    };
    let outside = "position: this is outside the room \"Open office\"";
    let in_wall = "position: here it would stand in a wall";
    let mut run = Run::after(MINUTE);
    for (x, y, z, turned, reason) in [
        (-0.1, 4.0, 0.0, 0.0, outside),
        (6.0, 8.2, 0.0, 0.0, outside),
        (6.0, 30.0, 0.0, 0.0, outside),
        (6.0, 4.0, -0.5, 0.0, outside),
        (6.0, 4.0, 3.5, 0.0, outside),
        (0.47, 4.0, 0.0, 0.0, in_wall),
        (12.03, 4.0, 0.0, 180.0, in_wall),
        (6.0, 0.16, 0.0, 0.0, in_wall),
        (6.0, 7.84, 0.0, 0.0, in_wall),
        (0.16, 4.0, 0.0, 90.0, in_wall),
        (0.3, 0.3, 0.0, 45.0, in_wall),
        (
            6.0,
            4.0,
            2.5,
            0.0,
            "position: here it would reach into the ceiling",
        ),
    ] {
        run.assert_refused(heater_at(x, y, z, turned), reason);
    }
    // Right against the walls it fits.
    run.change([heater_at(0.475, 0.17, 0.0, 0.0)]);
    run.change([move_heater(0.17, 4.0, 90.0)]);
    run.assert_refused(move_heater(0.17, 4.0, 0.0), in_wall);
    run.assert_refused(move_heater(-3.0, 4.0, 0.0), outside);
}

#[test]
fn a_duct_is_connected_and_disconnected() {
    let mut run = Run::after(HOUR);
    let flow = run.true_value("ahu-1/air-flow");
    run.change([second_supply_duct()]);
    assert!(run.true_value("ahu-1/air-flow") > flow + 0.5);
    run.change([disconnect("second-duct")]);
    assert_within("the flow", run.true_value("ahu-1/air-flow"), flow, 1e-6);
    assert_eq!(*run.building(), one_room());
}

/// The point and the building must always say the same, whichever command is used.
#[test]
fn a_hand_valve_shuts_the_heating_and_opens_it() {
    let open = |run: &Run| {
        let valve = run.building().equipment().iter();
        let mut valve = valve.filter(|it| it.id.as_str() == "shut-off-valve-1");
        let setting = valve.next().expect("the valve").settings["open"].value;
        let position = run.values("shut-off-valve-1/open").true_value;
        assert_eq!(position, Some(setting));
        setting
    };
    let mut run = Run::after(HOUR);
    let warm = run.true_value("ahu-1/supply-air");
    run.change([turn_valve(SHUT)]);
    assert_eq!(open(&run), SHUT);
    run.run(20 * MINUTE);
    assert!(run.true_value("ahu-1/supply-air") < warm - 2.0);

    let physically = Command::ChangePhysically {
        point: point("shut-off-valve-1/open"),
        value: OPEN,
    };
    run.change([physically]);
    assert_eq!(open(&run), OPEN);
    let turned = |old, new| BuildingChange::Setting {
        equipment: id("shut-off-valve-1"),
        setting: id("open"),
        old,
        new,
    };
    let expected = [(turned(OPEN, SHUT), false), (turned(SHUT, OPEN), false)];
    assert_eq!(run.building_changes(), expected);
}

#[test]
fn a_setting_moves_its_setpoint_also_when_the_network_has_written_another() {
    const SETPOINT: &str = "ahu-1/supply-air-setpoint";
    let to = |value| set("ahu-1", "supply-air-setpoint", Value::Number(value));
    let mut run = Run::after(MINUTE);
    run.change([write(Sender::Bms, SETPOINT, 19.5), to(26.0)]);
    assert_eq!(run.commanded(SETPOINT), 26.0);
    // The building says 26 °C already, but the setpoint does not.
    run.change([write(Sender::Bms, SETPOINT, 20.0), to(26.0)]);
    assert_eq!(run.commanded(SETPOINT), 26.0);
    run.change([Command::Undo]);
    assert_eq!(run.commanded(SETPOINT), 20.0);
    run.change([Command::Undo]);
    assert_eq!(run.commanded(SETPOINT), 19.5);
    assert_eq!(*run.building(), one_room());
}

// Undo.

/// Undoes every kind of change of the building, one by one and all in a row.
#[test]
fn undo_restores_the_building_exactly_and_temperatures_carry_on() {
    let changes = || {
        [
            larger_fans(),
            resize("ahu-1", &[("air-flow", 200.0)]),
            add(heater()),
            resize("heater-1", &[("power", 3.0)]),
            second_supply_duct(),
            set("room-unit-1", "setpoint", Value::Number(19.0)),
            turn_valve(SHUT),
            disconnect("second-duct"),
            remove("heater-1"),
        ]
    };
    let mut run = Run::after(HOUR);
    let mut before = Vec::new();
    for command in changes() {
        let building = run.building().clone();
        run.change([command]);
        run.run(5 * MINUTE);
        assert_ne!(*run.building(), building);
        let entries = run.activity().len();
        run.change([Command::Undo]);
        assert_eq!(*run.building(), building);
        assert!(run.activity().len() > entries);

        // For the next round, it is made again.
        let nth = before.len();
        run.change([changes()[nth].clone()]);
        before.push(building);
    }
    run.run(HOUR);
    for building in before.into_iter().rev() {
        let (room, water) = (
            run.true_value(ROOM),
            run.true_value("ahu-1/coil-return-water"),
        );
        run.change([Command::Undo]);
        assert_eq!(*run.building(), building);
        // The limits are explained at the first test, here with a 3 kW heater.
        assert_within(ROOM, run.true_value(ROOM), room, 7000.0 * 0.5 / 325_000.0);
        let now = run.true_value("ahu-1/coil-return-water");
        assert_within("the water", now, water, 0.5);
    }
    assert_eq!(*run.building(), one_room());
    // The room has not gone back to where it was.
    assert!((run.true_value(ROOM) - Run::after(HOUR).true_value(ROOM)).abs() > 0.1);
    run.assert_refused(Command::Undo, "there is nothing to undo");
}

#[test]
fn undo_has_an_activity_entry_of_its_own() {
    let mut run = Run::after(MINUTE);
    run.change([resize("ahu-1", &[(SUPPLY_FAN, 400.0)])]);
    run.run(MINUTE);
    run.change([Command::Undo]);
    let size = |old, new| BuildingChange::Size {
        equipment: id("ahu-1"),
        size: id(SUPPLY_FAN),
        old: Value::Number(old),
        new: Value::Number(new),
    };
    let expected = [(size(286.0, 400.0), false), (size(400.0, 286.0), true)];
    assert_eq!(run.building_changes(), expected);
    let times: Vec<_> = run.activity().iter().map(|it| it.at.seconds()).collect();
    assert_eq!(times, [60.0, 120.5]);
}

/// Whoever presses undo means the last thing they did, of whatever kind.
#[test]
fn undo_takes_back_what_you_did_to_points_too_but_not_what_others_did() {
    const FAN: &str = "ahu-1/supply-fan";
    const SETPOINT: &str = "ahu-1/supply-air-setpoint";
    let hand = |percent| Command::SetHand {
        point: point(FAN),
        value: Value::Number(percent),
    };
    let mut run = Run::after(HOUR);
    run.change([
        larger_fans(),
        write(Sender::You, SETPOINT, 22.0),
        hand(30.0),
        hand(40.0),
        Command::SetAuto { point: point(FAN) },
        Command::ChangePhysically {
            point: point("outdoor/temperature"),
            value: Value::Number(5.0),
        },
        write(Sender::Bms, "ahu-1/fan-speed-setpoint", 80.0),
        // The same as it is, so there is nothing to undo.
        write(Sender::You, "ahu-1/fan-speed-setpoint", 80.0),
    ]);
    let made = run.activity().len();
    let decider = |run: &Run| run.values(FAN).decider;

    run.change([Command::Undo]);
    assert_eq!(run.true_value("outdoor/temperature"), -10.0);
    assert_eq!(decider(&run), Some(Decider::Auto));
    run.change([Command::Undo]);
    assert_eq!(
        (decider(&run), run.commanded(FAN)),
        (Some(Decider::Hand), 40.0)
    );
    run.change([Command::Undo]);
    assert_eq!(run.commanded(FAN), 30.0);
    run.change([Command::Undo]);
    assert_eq!(decider(&run), Some(Decider::Auto));
    assert_eq!(run.commanded(SETPOINT), 22.0);
    run.change([Command::Undo]);
    assert_eq!(run.commanded(SETPOINT), 24.0);
    run.change([Command::Undo]);
    assert_eq!(*run.building(), one_room());
    assert_eq!(run.commanded("ahu-1/fan-speed-setpoint"), 80.0);
    run.assert_refused(Command::Undo, "there is nothing to undo");

    let undone = &run.activity()[made..];
    assert!(undone.iter().all(|it| it.is_undo && it.who == Sender::You));
    let kinds = undone.iter().filter_map(|it| match &it.what {
        What::Point { change, .. } => Some(*change),
        What::Building(_) => None,
    });
    let expected = [
        Change::Physical,
        Change::Hand,
        Change::Hand,
        Change::Auto,
        Change::Write,
    ];
    assert_eq!(kinds.collect::<Vec<_>>(), expected);
}

/// The building does not say what was written to equipment or set in Hand, so undo
/// has to bring that back too.
#[test]
fn undoing_a_removal_brings_back_what_was_asked_of_the_equipment() {
    const ON: &str = "heater-1/on";
    const SETPOINT: &str = "heater-1/setpoint";
    const ELEMENT: &str = "heater-1/element";
    let turn_off = Command::Write {
        who: Sender::You,
        point: point(ON),
        value: Value::Switch(false),
    };
    let asked = |run: &Run| {
        let values = [ON, SETPOINT, ELEMENT].map(|it| run.values(it));
        values.map(|it| (it.commanded, it.decider))
    };
    let mut run = Run::after(MINUTE);
    run.change([add(heater()), write(Sender::Bms, SETPOINT, 23.0), turn_off]);
    run.run(MINUTE);
    let off = asked(&run);

    // Off, it stays off.
    run.change([remove("heater-1")]);
    run.run(MINUTE);
    run.change([Command::Undo]);
    assert_eq!(asked(&run), off);
    run.run(MINUTE);
    assert_eq!(asked(&run), off);
    assert_eq!(run.true_value("heater-1/power"), 0.0);

    // In Hand, it stays in Hand.
    let hand = Command::SetHand {
        point: point(ELEMENT),
        value: Value::Number(40.0),
    };
    run.change([hand]);
    let by_hand = asked(&run);
    assert_eq!(by_hand[2], (Some(Value::Number(40.0)), Some(Decider::Hand)));
    run.change([remove("heater-1")]);
    run.run(MINUTE);
    run.change([Command::Undo]);
    assert_eq!(asked(&run), by_hand);
    run.run(MINUTE);
    assert_eq!(run.true_value("heater-1/power"), 0.8);

    // The changes from before the removal can still be undone, each with an entry.
    let undone = |run: &mut Run| {
        let listed = run.activity().len();
        run.change([Command::Undo]);
        let [entry] = &run.activity()[listed..] else {
            panic!("not one entry: {:?}", &run.activity()[listed..]);
        };
        assert!(entry.is_undo);
        entry.what.clone()
    };
    let entry = |id, change, old, new| What::Point {
        point: point(id),
        change,
        old,
        new,
    };
    let number = Value::Number;
    let auto = entry(ELEMENT, Change::Auto, number(40.0), number(0.0));
    assert_eq!(undone(&mut run), auto);
    assert_eq!(asked(&run), off);
    let write = entry(ON, Change::Write, Value::Switch(false), Value::Switch(true));
    assert_eq!(undone(&mut run), write);
    run.run(MINUTE);
    assert_eq!(run.true_value("heater-1/power"), 2.0);
    // The BMS wrote this, so it is not yours to undo.
    assert_eq!(run.commanded(SETPOINT), 23.0);
}

#[test]
fn a_change_to_the_same_value_is_accepted_and_not_listed() {
    let mut run = Run::after(MINUTE);
    run.change([
        resize("ahu-1", &[(SUPPLY_FAN, 286.0)]),
        set("ahu-1", "supply-air-setpoint", Value::Number(24.0)),
        turn_valve(OPEN),
    ]);
    assert_eq!(run.activity(), []);
    assert_eq!(*run.building(), one_room());
    run.assert_refused(Command::Undo, "there is nothing to undo");
}

// Equipment that is not connected, and connecting it.

/// It is there, with its points. Everything else has exactly the values that it has without
/// it, also when one of its two pipes is laid.
#[test]
fn equipment_that_is_not_connected_does_nothing() {
    let mut without = Run::after(HOUR);
    let mut with = Run::after(HOUR);
    let valve = Equipment {
        id: id("shut-off-valve-2"),
        ..one_room().equipment()[3].clone()
    };
    with.change([add(radiator()), add(valve)]);
    without.run(STEP);
    let assert_same = |with: &Run, without: &Run| {
        let all = with.all_values();
        for (id, values) in without.all_values() {
            assert_eq!(all[&id], values, "{id}");
        }
        let new = all.keys().filter(|id| !without.has(id));
        assert_eq!(
            new.collect::<Vec<_>>(),
            ["radiator-1/heating-valve", "shut-off-valve-2/open"]
        );
        let passing = |run: &Run| {
            let all = run.clock.simulated().water_passing();
            all.map(|(id, it)| (id.to_string(), it.flow, it.start, it.end))
                .collect::<Vec<_>>()
        };
        assert_eq!(passing(with), passing(without));
    };
    assert_same(&with, &without);
    let open: Vec<_> = with.building().unconnected();
    let open: Vec<_> = open.iter().map(|it| it.message.as_str()).collect();
    assert_eq!(
        open,
        [
            "nothing is connected to the port \"heating-return\" of \"radiator-1\"",
            "nothing is connected to the port \"heating-supply\" of \"radiator-1\"",
            "nothing is connected to the port \"inlet\" of \"shut-off-valve-2\"",
            "nothing is connected to the port \"outlet\" of \"shut-off-valve-2\"",
        ]
    );

    with.change([
        connect_radiator(&[TO_SUPPLY]),
        Command::SetHand {
            point: point("radiator-1/heating-valve"),
            value: Value::Number(100.0),
        },
    ]);
    without.run(STEP);
    with.run(HOUR);
    without.run(HOUR);
    assert_same(&with, &without);
    assert_balance(&mut with.clock, HOUR);
}

/// What is connected only to equipment that waits does nothing either. When the last pipe is
/// laid, all of it works.
#[test]
fn equipment_works_as_soon_as_all_of_it_is_connected() {
    let mut run = Run::after(HOUR);
    let valve = Equipment {
        id: id("shut-off-valve-2"),
        ..one_room().equipment()[3].clone()
    };
    let flow = |run: &Run| {
        let mut all = run.clock.simulated().water_passing();
        let it = all.find(|(id, _)| id.to_string() == "radiator-1-heating-supply-pipe");
        it.map(|(_, it)| it.flow)
    };
    let open = Command::SetHand {
        point: point("radiator-1/heating-valve"),
        value: Value::Number(100.0),
    };
    let to_valve = ("heating-supply", ("shut-off-valve-2", "outlet"));
    run.change([
        add(radiator()),
        add(valve),
        connect_radiator(&[to_valve, TO_RETURN]),
        open,
    ]);
    run.run(HOUR);
    assert_eq!(flow(&run), None);

    let room = run.true_value(ROOM);
    let mut ends = BTreeMap::new();
    let supply = End {
        id: id("heat-source-1"),
        port: id("supply"),
    };
    ends.insert(id("inlet"), supply);
    run.change([Command::Edit(Edit::ConnectTo {
        equipment: id("shut-off-valve-2"),
        ends,
    })]);
    run.run(HOUR);
    assert!(flow(&run).expect("the pipe") > 0.005, "{:?}", flow(&run));
    assert!(run.true_value(ROOM) > room + 0.5);
    assert_balance(&mut run.clock, HOUR);
}

/// A new valve waits for its pipes. When the valve of a floor in use gets its water from there,
/// the whole floor would stop, although each port of it is still connected to something.
#[test]
fn what_is_in_use_cannot_be_connected_to_what_waits() {
    const REASON: &str = "the port \"inlet\" of \"floor-2-supply-valve\", which is in use, would be connected only to \"valve-new\", which waits for a connection itself";
    let mut run = Run::of(load("templates/office", &library()), MINUTE);
    let all = run.building().equipment();
    let floor_valve = |it: &&Equipment| it.id.as_str() == "floor-2-supply-valve";
    let floor_valve = all.iter().find(floor_valve).expect("a valve").clone();
    let valve = Equipment {
        id: id("valve-new"),
        position: Position {
            z_m: floor_valve.position.z_m + 1.0,
            ..floor_valve.position
        },
        ..floor_valve
    };
    let connect = |equipment: &str, port: &str, to: (&str, &str)| {
        let end = End {
            id: id(to.0),
            port: id(to.1),
        };
        Command::Edit(Edit::ConnectTo {
            equipment: id(equipment),
            ends: [(id(port), end)].into(),
        })
    };
    run.change([add(valve)]);
    let to_new = || connect("floor-2-supply-valve", "inlet", ("valve-new", "outlet"));
    run.assert_refused(to_new(), REASON);
    // A radiator beyond it is in use as well.
    let answer = run.send(connect(
        "radiator-1",
        "heating-supply",
        ("valve-new", "outlet"),
    ));
    run.run(STEP);
    assert!(answer.recv().expect("an answer").is_err());

    // With water at its inlet, the floor is all that the new valve waits for.
    let supply = ("substation-1", "building-supply");
    let open = Command::SetHand {
        point: point("radiator-1/heating-valve"),
        value: Value::Number(100.0),
    };
    run.change([connect("valve-new", "inlet", supply), to_new(), open]);
    run.run(MINUTE);
    let mut all = run.clock.simulated().water_passing();
    let pipe = all.find(|(id, _)| id.to_string() == "radiator-1-supply-pipe");
    assert!(pipe.expect("it is at work").1.flow > 0.0);
}

#[test]
fn a_radiator_is_connected_somewhere_else_and_back() {
    let mut run = Run::after(MINUTE);
    run.change([add(radiator()), connect_radiator(&[TO_SUPPLY, TO_RETURN])]);
    let connected = run.building().clone();
    let straight = ("heating-supply", ("heat-source-1", "supply"));
    run.change([connect_radiator(&[straight])]);
    let supply = |building: &Building| {
        let all = building.connections().iter();
        let mut all = all.filter(|it| it.to.id.as_str() == "radiator-1");
        let it = all.next().expect("a pipe").clone();
        assert_eq!(all.next(), None);
        it
    };
    let from = supply(run.building()).from;
    assert_eq!(from.id, id("heat-source-1"));

    // To what it is connected to already is no change.
    let listed = run.activity().len();
    run.change([connect_radiator(&[straight])]);
    assert_eq!(run.activity().len(), listed);

    run.change([Command::Undo]);
    assert_eq!(*run.building(), connected);
    // Both pipes were laid in one change, so they go in one.
    run.change([Command::Undo]);
    assert!(
        !run.building()
            .is_connected(run.building().equipment().last().expect("it"))
    );
    run.change([Command::Undo]);
    assert_eq!(*run.building(), one_room());
}

#[test]
fn a_connection_that_does_not_fit_is_refused() {
    let mut run = Run::after(MINUTE);
    run.change([add(radiator())]);
    for (port, to, reason) in [
        (
            "heating-supply",
            ("radiator-9", "heating-supply"),
            "there is no room or equipment with the id \"radiator-9\"",
        ),
        (
            "heating-supply",
            ("radiator-1", "heating-return"),
            "\"radiator-1\" cannot be connected to itself",
        ),
        (
            "inlet",
            ("heat-source-1", "supply"),
            "\"radiator-1\" has no port \"inlet\"",
        ),
    ] {
        run.assert_refused(connect_radiator(&[(port, to)]), reason);
    }
    let answer = run.send(connect_radiator(&[("heating-supply", ("room-1", "air"))]));
    run.run(STEP);
    assert!(answer.recv().expect("an answer").is_err());
}

// Replacing equipment.

/// Every temperature of the building: of the rooms with their surfaces, of the water in the
/// pipes, and what the sensors are in.
fn temperatures(run: &Run) -> BTreeMap<String, f64> {
    let simulation = run.clock.simulated();
    let water = simulation.water_passing().flat_map(|(id, it)| {
        [("start", it.start), ("end", it.end)].map(|(end, at)| (format!("{id} {end}"), at))
    });
    let rooms = simulation
        .rooms()
        .map(|it| (it.id.to_string(), it.temperature));
    water.chain(rooms).collect()
}

/// The same office is run twice, and in one of them a radiator is replaced. In that step, the
/// new one gives 1 kW more at most, which is 0.5 kJ. That warms the air of its large room by less
/// than 0.001 K, and no other temperature may differ more than that.
#[test]
fn a_radiator_twice_as_large_leaves_all_other_temperatures_as_they_are() {
    const LIMIT: f64 = 0.001;
    const OWN_WATER: &str = "radiator-2/radiator/water end";
    let office = load("templates/office", &library());
    // The room gets warmer, so that its radiators have something to do.
    let of_a_heated_office = || {
        let mut run = Run::of(office.clone(), HOUR);
        run.change([write(Sender::You, "room-unit-1/setpoint", 23.0)]);
        run.run(HOUR);
        run
    };
    let (mut run, mut without) = (of_a_heated_office(), of_a_heated_office());
    run.change([replace("radiator-2", "radiator", &[("power", 2.0)])]);
    without.run(STEP);
    let (now, old) = (temperatures(&run), temperatures(&without));
    assert!(old.len() > 100, "{} temperatures", old.len());
    assert!(now.keys().eq(old.keys()));
    for (id, old) in &old {
        assert_within(id, now[id], *old, LIMIT);
    }
    // It has kept its pipes, its place and what else it had.
    let is_it = |it: &&Equipment| it.id.as_str() == "radiator-2";
    let mut expected = office.equipment().iter().find(is_it).expect("it").clone();
    expected.sizes.get_mut("power").expect("a size").value = Value::Number(2.0);
    expected.sizes.get_mut("power").expect("a size").source = None;
    let new = run.building().equipment().iter().find(is_it);
    assert_eq!(new, Some(&expected));
    assert_eq!(run.building().connections(), office.connections());

    // It is at work: it takes more heat from the same water.
    run.run(10 * MINUTE);
    without.run(10 * MINUTE);
    let (now, old) = (temperatures(&run), temperatures(&without));
    assert!(now[OWN_WATER] < old[OWN_WATER] - 0.1, "{}", now[OWN_WATER]);
}

/// The rest of the building goes on without it.
#[test]
fn another_type_that_needs_more_waits_until_that_is_connected() {
    let mut library = library();
    let mut cooled = EquipmentType::clone(&library["radiator"]);
    let mut extra = cooled.connections[0].clone();
    extra.id = id("cooling-supply");
    extra.line = Some(id("cooling-supply"));
    cooled.connections.push(extra);
    library.insert(id("cooled"), Arc::new(cooled));
    let building = load("templates/office", &library);
    let mut run = Run::of(building.clone(), MINUTE);
    run.change([replace("radiator-2", "cooled", &[])]);
    let open = run.building().unconnected();
    assert_eq!(open.len(), 1, "{open:?}");
    assert!(open[0].message.contains("cooling-supply"), "{}", open[0]);
    run.run(MINUTE);
    run.change([Command::Undo]);
    assert_eq!(*run.building(), building);
}

/// Another type has other sizes, and here also another id for one of its ports.
#[test]
fn another_type_takes_the_place_and_the_pipes() {
    let mut library = library();
    let other = |change: fn(&mut EquipmentType)| {
        let mut other = EquipmentType::clone(&library["radiator"]);
        change(&mut other);
        Arc::new(other)
    };
    let convector = other(|it| {
        it.name = "Convector".to_owned();
        it.connections[1].id = id("return");
        it.body[1].paths.get_mut("water").expect("a way").to = id("return");
        it.look.above_floor_m = 0.25;
        it.defaults.sizes.get_mut("power").expect("a size").value = Value::Number(3.0);
    });
    let with_cooling = other(|it| {
        let mut extra = it.connections[0].clone();
        extra.id = id("cooling-supply");
        extra.line = Some(id("cooling-supply"));
        it.connections.push(extra);
    });
    library.insert(id("convector"), convector);
    library.insert(id("cooled"), with_cooling);
    let building = load("buildings/radiator-room", &library);
    let mut run = Run::of(building.clone(), MINUTE);
    // What was asked of a point stays, when the new type has that point too.
    run.change([Command::SetHand {
        point: point("radiator-1/heating-valve"),
        value: Value::Number(100.0),
    }]);
    run.run(HOUR);
    let heat = |run: &Run| {
        let all = temperatures(run);
        all["heating-return-pipe start"]
    };
    assert!(heat(&run) > 30.0, "{} °C", heat(&run));
    run.change([replace("radiator-1", "convector", &[])]);
    let new = run.building().equipment()[1].clone();
    assert_eq!(new.type_id, id("convector"));
    assert_eq!(new.name, "Radiator");
    assert_eq!(new.sizes["power"].value, Value::Number(3.0));
    assert!((new.position.z_m - 0.25).abs() < 1e-9);
    assert!(run.building().unconnected().is_empty());
    let pipe = &run.building().connections()[1];
    assert_eq!(pipe.id, id("heating-return-pipe"));
    assert_eq!(pipe.from.port, id("return"));
    run.run(HOUR);
    assert!(heat(&run) > 30.0, "{} °C", heat(&run));
    assert_balance(&mut run.clock, HOUR);
    let replaced = BuildingChange::Replaced {
        equipment: id("radiator-1"),
        old: id("radiator"),
        new: id("convector"),
    };
    assert_eq!(run.building_changes(), [(replaced, false)]);
    assert_eq!(run.commanded("radiator-1/heating-valve"), 100.0);

    // One that needs more than there is would wait, and the heat source has nothing else.
    let answer = run.send(replace("radiator-1", "cooled", &[]));
    run.run(MINUTE);
    let refused = answer.recv().expect("an answer").expect_err("it cuts off");
    assert!(
        refused
            .to_string()
            .contains("\"heat-source-1\", which is in use")
    );
    run.change([Command::Undo]);
    assert_eq!(*run.building(), building);
    run.run(HOUR);
    assert!(heat(&run) > 30.0, "{} °C", heat(&run));
}

/// Where equipment stands, with its middle.
#[track_caller]
fn assert_stands(run: &Run, equipment: &str, expected: [f64; 3]) {
    let mut all = run.building().equipment().iter();
    let at = all.find(|it| it.id.as_str() == equipment);
    let at = at.expect("the equipment").position;
    for (at, expected) in [at.x_m, at.y_m, at.z_m].into_iter().zip(expected) {
        assert_within(equipment, at, expected, 1e-9);
    }
}

/// The radiator is 0.1 m deep and hangs 0.15 m above the floor. The electric heater is 0.34 m
/// deep and stands on it, so its middle is 0.12 m further from the wall.
#[test]
fn a_radiator_on_a_wall_makes_place_for_a_deeper_heater_and_back() {
    let office = load("templates/office", &library());
    let mut run = Run::of(office.clone(), MINUTE);
    for (radiator, on_wall, heater) in [
        ("radiator-1", [4.2, 11.9, 3.75], [4.2, 11.78, 3.6]),
        ("radiator-3", [0.1, 4.5, 3.75], [0.22, 4.5, 3.6]),
        ("radiator-4", [4.2, 0.1, 3.75], [4.2, 0.22, 3.6]),
    ] {
        assert_stands(&run, radiator, on_wall);
        run.change([replace(radiator, "electric-heater", &[])]);
        assert_stands(&run, radiator, heater);
        run.change([replace(radiator, "radiator", &[])]);
        assert_stands(&run, radiator, on_wall);
        run.change([Command::Undo]);
        run.change([Command::Undo]);
        assert_eq!(*run.building(), office);
    }

    // On the wall in the east, and as close to a wall as the app puts it.
    let mut run = Run::after(MINUTE);
    let mut on_east_wall = radiator();
    on_east_wall.position.x_m = 12.42;
    on_east_wall.position.y_m = 4.0;
    on_east_wall.rotation_deg = 270.0;
    run.change([add(on_east_wall)]);
    run.change([replace("radiator-1", "electric-heater", &[])]);
    assert_stands(&run, "radiator-1", [12.3, 4.0, 0.0]);
}

/// The heater is 0.95 m wide and the radiator 1.6 m.
#[test]
fn a_wider_replacement_in_a_corner_stays_out_of_the_other_wall() {
    let mut run = Run::after(MINUTE);
    let mut in_corner = heater();
    in_corner.position.x_m = 0.5;
    in_corner.position.y_m = 0.2;
    in_corner.rotation_deg = 180.0;
    run.change([add(in_corner)]);
    run.change([replace("heater-1", "radiator", &[])]);
    assert_stands(&run, "heater-1", [0.8, 0.08, 0.15]);
}

#[test]
fn a_replacement_that_is_not_there_or_does_not_fit_is_refused() {
    let mut run = Run::after(MINUTE);
    run.assert_refused(
        replace("ahu-1", "ahu-9", &[]),
        "there is no equipment type with the id \"ahu-9\"",
    );
    run.assert_refused(
        replace("ahu-9", "ahu", &[]),
        "there is no equipment with the id \"ahu-9\"",
    );
    run.assert_refused(
        replace("ahu-1", "ahu", &[(SUPPLY_FAN, 5000.0)]),
        "the size \"supply-fan-pressure\": 5000 Pa is outside the range 20 to 3000 Pa",
    );
}

// Refused commands.

#[test]
fn a_command_that_cuts_off_equipment_in_use_is_refused() {
    let mut run = Run::after(MINUTE);
    run.assert_refused(
        disconnect("supply-air-duct"),
        "nothing is connected to the port \"supply-air\" of \"ahu-1\"",
    );
    run.assert_refused(
        remove("shut-off-valve-1"),
        "nothing is connected to the port \"heating-supply\" of \"ahu-1\"; \
         nothing is connected to the port \"supply\" of \"heat-source-1\"",
    );
    run.change([add(radiator()), connect_radiator(&[TO_SUPPLY, TO_RETURN])]);
    run.assert_refused(
        disconnect("radiator-1-heating-supply-pipe"),
        "nothing is connected to the port \"heating-supply\" of \"radiator-1\"",
    );
    // It can go as a whole, with its pipes.
    run.change([remove("radiator-1")]);
    assert_eq!(*run.building(), one_room());
}

#[test]
fn a_refused_command_says_why_and_changes_nothing() {
    let number = Value::Number;
    let heater_with = |change: fn(&mut Equipment)| {
        let mut heater = heater();
        change(&mut heater);
        add(heater)
    };
    let connect = |connection| Command::Edit(Edit::Connect { connection });
    let mut run = Run::after(MINUTE);
    for (command, reason) in [
        (
            // One of them is fine, but it is all or nothing.
            resize("ahu-1", &[(EXTRACT_FAN, 300.0), (SUPPLY_FAN, 5000.0)]),
            "the size \"supply-fan-pressure\": 5000 Pa is outside the range 20 to 3000 Pa",
        ),
        (
            resize("ahu-1", &[("coil-power", 400.0)]),
            "sizes: the part \"coil\" is impossible: \
             no coil can give that power at those flows and temperatures",
        ),
        (
            resize("room-unit-1", &[("power", 1.0)]),
            "there is no size \"power\" here. Known: none",
        ),
        (
            remove("ahu-2"),
            "there is no equipment with the id \"ahu-2\"",
        ),
        (
            disconnect("no-such-duct"),
            "there is no connection with the id \"no-such-duct\"",
        ),
        (
            set("shut-off-valve-1", "open", number(1.0)),
            "the setting \"open\": must be true or false, not 1",
        ),
        (
            Command::Edit(Edit::MoveByHand {
                equipment: id("ahu-1"),
                actuator: id("wheel"),
                value: number(0.0),
            }),
            "\"wheel\" of \"ahu-1\" has a motor, so a hand cannot move it",
        ),
        (
            heater_with(|it| it.type_id = id("fireplace")),
            "type: there is no equipment type with the id \"fireplace\"",
        ),
        (
            heater_with(|it| it.id = id("ahu-1")),
            "id: the id \"ahu-1\" is already used",
        ),
        (
            heater_with(|it| it.room = None),
            "room: equipment of the type \"electric-heater\" must stand in a room",
        ),
        (
            heater_with(|it| it.name = String::new()),
            "name: length is lower than 1",
        ),
        (
            connect(duct("wrong", ("room-1", "air"), ("ahu-1", "supply-air"))),
            "to.port: the port \"supply-air\" of \"ahu-1\" is an outlet, so nothing can go to it",
        ),
    ] {
        run.assert_refused(command, reason);
    }
    // It runs on as if nobody had asked.
    let steps = run.clock.control().status().now.step();
    let mut without = Run::after(Duration::ZERO);
    without.clock.run_until(steps);
    assert_eq!(run.all_values(), without.all_values());
}

// The same run twice.

#[test]
fn the_same_commands_at_the_same_steps_give_identical_data() {
    let run = || {
        let mut run = Run::after(Duration::ZERO);
        let points = run.clock.simulated().points();
        let points = points.iter().flat_map(|(device, spec, values)| {
            let point = PointId::new(device.clone(), spec.value.id.clone());
            let has = [
                (Version::Commanded, values.commanded),
                (Version::True, values.true_value),
                (Version::Measured, values.measured),
            ];
            let versions = has.into_iter().filter(|(_, value)| value.is_some());
            versions.map(move |(version, _)| Channel {
                point: point.clone(),
                version: Some(version),
            })
        });
        let interval = Interval::from_seconds(0.5).expect("one step");
        let mut recorder = Recorder::new(points_of(&run), points.collect::<Vec<_>>(), interval)
            .expect("every point can be recorded");
        let mut answers = Vec::new();
        for step in 0..steps_in(2 * HOUR) {
            let command = match step {
                1200 => larger_fans(),
                1201 => add(heater()),
                3001 => write(Sender::Bms, "ahu-1/supply-air-setpoint", 20.0),
                5003 => turn_valve(SHUT),
                5004 => remove("ahu-1"),
                6000 => second_supply_duct(),
                7500 | 7501 | 9000 => Command::Undo,
                _ => {
                    run.run(STEP);
                    recorder.record(run.clock.control().status().now, points_of(&run));
                    continue;
                }
            };
            answers.push(run.send(command));
            run.run(STEP);
            recorder.record(run.clock.control().status().now, points_of(&run));
        }
        let answers: Vec<_> = answers.iter().map(|it| it.recv().expect("one")).collect();
        let mut csv = Vec::new();
        recorder.write_csv(&mut csv).expect("a file in memory");
        (
            csv,
            answers,
            run.activity().to_vec(),
            run.building().clone(),
        )
    };
    let (first, second) = (run(), run());
    assert_eq!(first.1.iter().filter(|it| it.is_err()).count(), 1);
    assert!(first.0 == second.0, "the data differs");
    assert_eq!((first.1, first.2, first.3), (second.1, second.2, second.3));
}

fn points_of(run: &Run) -> &Points {
    run.clock.simulated().points()
}
