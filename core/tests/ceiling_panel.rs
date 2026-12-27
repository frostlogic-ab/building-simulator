//! The ceiling heating panel: against a data sheet, and in `buildings/radiator-room` in the
//! place of the radiator.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{Library, library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::equipment::Equipment;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::points::{Access, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const PANEL: &str = "ceiling-panel-1";
const ROOM: &str = "room-unit-1/room-temperature";
const VALVE: &str = "ceiling-panel-1/heating-valve";
const PLATE: &str = "ceiling-panel-1/plate-temperature";
const HEAT: &str = "ceiling-panel-1/heat-to-room";

/// What the data sheet gives for each metre of the panel in W, by the difference in K between
/// the mean temperature of the water and that of the room.
///
/// Source: Sabiana, Duck Strip 4.1, catalogue 99A4900100, 06/2021, page 18, model
/// DS-ST28-2-060, tested to EN 14037-3 by the laboratory of Kermi in Plattling.
/// <https://www.sabiana.it/sites/default/files/downloads-legacy/products/23/60b4d5bcdea4e_duck-strip-41-en-cat-99a4900100-rev-06-2021-spdf.pdf>
const DATA_SHEET: [(f64, f64); 4] = [(20.0, 101.0), (30.0, 162.0), (40.0, 227.0), (55.0, 329.0)];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn id<T: std::str::FromStr<Err: std::fmt::Debug>>(text: &str) -> T {
    text.parse().expect("a valid id")
}

fn name(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

#[track_caller]
fn assert_near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected} ± {tolerance}"
    );
}

fn radiator_room() -> Building {
    file::load(&repository().join("buildings/radiator-room"), &library()).expect("a building")
}

fn panel_at(x: f64, y: f64, z: f64) -> Equipment {
    let panel = json!({
        "id": PANEL,
        "name": "Ceiling panel",
        "type": "ceiling-panel",
        "room": "room-1",
        "position": { "x_m": x, "y_m": y, "z_m": z },
    });
    serde_json::from_value(panel).expect("equipment")
}

/// Under the ceiling, in the middle of the room.
fn panel() -> Equipment {
    let room = &radiator_room().rooms()[0].clone();
    let (at, size) = (room.position, room.size);
    let look = &library()["ceiling-panel"].look;
    panel_at(
        at.x_m + size.width_m / 2.0,
        at.y_m + size.depth_m / 2.0,
        at.z_m + look.height_in(size.height_m),
    )
}

struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn of(building: Building) -> Self {
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    /// `radiator-room` with a panel in the place of its radiator, on the same heating water.
    fn new() -> Self {
        let mut run = Self::of(radiator_room());
        run.edit(Edit::Add {
            equipment: panel(),
            connections: vec![],
        });
        run.connect();
        run.edit(Edit::Remove {
            equipment: name("radiator-1"),
        });
        run
    }

    fn connect(&mut self) {
        let end = |id: &str, port: &str| {
            serde_json::from_value(json!({ "id": id, "port": port })).expect("an end")
        };
        self.edit(Edit::ConnectTo {
            equipment: name(PANEL),
            ends: [
                (name("heating-supply"), end("heat-source-1", "supply")),
                (name("heating-return"), end("heat-source-1", "return")),
            ]
            .into(),
        });
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    fn try_change(&mut self, command: Command) -> Result<(), String> {
        let (answer, answered) = channel();
        let answer = Box::new(move |outcome: Result<(), _>| {
            let outcome = outcome.map_err(|error| format!("{error}"));
            answer.send(outcome).expect("someone listens");
        });
        self.clock.control().send(Request::Change(command, answer));
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + 1);
        answered.recv().expect("an answer")
    }

    #[track_caller]
    fn change(&mut self, command: Command) {
        assert_eq!(self.try_change(command), Ok(()));
    }

    #[track_caller]
    fn edit(&mut self, edit: Edit) {
        self.change(Command::Edit(edit));
    }

    fn open_valve(&mut self, percent: f64) {
        self.change(Command::SetHand {
            point: id(VALVE),
            value: Value::Number(percent),
        });
    }

    fn change_setting(&mut self, equipment: &str, setting: &str, value: f64) {
        self.edit(Edit::ChangeSetting {
            equipment: name(equipment),
            setting: name(setting),
            value: Value::Number(value),
        });
    }

    #[track_caller]
    fn value(&self, point: &str) -> f64 {
        let values = self.clock.simulated().points().values(&id(point));
        match values.and_then(|it| it.true_value) {
            Some(Value::Number(value)) => value,
            other => panic!("{point}: {other:?}"),
        }
    }

    fn building(&self) -> &Building {
        self.clock.simulated().building()
    }

    fn panel(&self) -> &Equipment {
        let mut all = self.building().equipment().iter();
        all.find(|it| it.id.as_str() == PANEL).expect("the panel")
    }

    /// The water that passes it: its flow in kg/s, and how warm it enters and leaves.
    fn water(&self) -> (f64, f64, f64) {
        let mut all = self.clock.simulated().water_passing();
        let water = all.find(|(id, _)| id.to_string() == "ceiling-panel-1/panel/water");
        let (_, water) = water.expect("the panel is connected");
        (water.flow, water.start, water.end)
    }
}

/// The heat for each metre in W once the plate is warm, and the difference in K between
/// the mean temperature of the water and the room.
fn heat_of(water: f64, length: f64) -> (f64, f64) {
    let mut run = Run::new();
    run.edit(Edit::Resize {
        equipment: name(PANEL),
        sizes: [
            (name("length"), Value::Number(length)),
            (name("valve-kvs"), Value::Number(4.0)),
        ]
        .into(),
    });
    run.change_setting("heat-source-1", "supply-temperature", water);
    run.open_valve(100.0);
    // Far longer than the plate takes to warm, which is half an hour.
    run.run(12 * HOUR);
    let (_, start, end) = run.water();
    let difference = f64::midpoint(start, end) - run.value(ROOM);
    (run.value(HEAT) * 1000.0 / length, difference)
}

/// The card asks for two water temperatures and 10%. The sheet is for a room whose surfaces are
/// as warm as its air, and those of this room are a little colder.
#[test]
fn it_gives_the_heat_of_the_data_sheet() {
    let check = |water: f64, length: f64| {
        let (heat, difference) = heat_of(water, length);
        let above = DATA_SHEET.iter().position(|it| it.0 >= difference);
        let above = above.expect("the data sheet has it").max(1);
        let ((low, less), (high, more)) = (DATA_SHEET[above - 1], DATA_SHEET[above]);
        assert!(difference >= low, "{difference} K is not in the table");
        let expected = less + (more - less) * (difference - low) / (high - low);
        println!("{water} °C, {length} m: {heat} W/m, {expected} in the sheet at {difference} K");
        assert_near(heat, expected, 0.1 * expected);
    };
    thread::scope(|scope| {
        for (water, length) in [(50.0, 4.0), (75.0, 4.0), (60.0, 2.0), (60.0, 6.0)] {
            scope.spawn(move || check(water, length));
        }
    });
}

/// The room gets what the water loses, over a day in which the valve follows the room unit. What
/// the plate itself holds more at the end than at the beginning is counted too.
#[test]
fn the_heat_from_the_water_is_the_heat_to_the_room() {
    let mut run = Run::new();
    run.run(24 * HOUR);
    let step = bsim_core::clock::STEP.as_secs_f64();
    let sizes = library();
    let part = sizes["ceiling-panel"].body.iter();
    let part = part.clone().find(|it| it.id.as_str() == "panel");
    let part = part.expect("the plate");
    let given = |size: &str| match part.sizes[&name(size)].value(run.panel()) {
        Value::Number(value) => value,
        Value::Switch(_) => unreachable!(),
    };
    // J/K, with 1 l of water as 1 kg.
    let capacity = 4.0 * (given("water-content") * 4186.0 + given("metal-content") * 460.0);
    let before = run.value(PLATE);
    let (mut from_water, mut to_room) = (0.0, 0.0);
    for _ in 0..steps_in(24 * HOUR) {
        let now = run.clock.control().status().now.step();
        run.clock.run_until(now + 1);
        let (flow, start, end) = run.water();
        from_water += flow * 4186.0 * (start - end) * step;
        to_room += run.value(HEAT) * 1000.0 * step;
    }
    let held = capacity * (run.value(PLATE) - before);
    assert!(to_room > 3.6e6, "{to_room} J");
    assert_near(to_room + held, from_water, 0.005 * from_water);
}

/// The room, its walls, the pipes and the panel together, also while it warms, with a new
/// length, and with another split.
#[test]
fn the_heat_adds_up() {
    let mut run = Run::new();
    assert_balance(&mut run.clock, HOUR);
    assert_balance(&mut run.clock, 24 * HOUR);
    run.edit(Edit::Resize {
        equipment: name(PANEL),
        sizes: [(name("length"), Value::Number(6.0))].into(),
    });
    run.change_setting(PANEL, "radiation", 90.0);
    assert_balance(&mut run.clock, 6 * HOUR);
}

/// With more radiation, the floor and the walls get more of the heat, and the air less.
#[test]
fn most_of_the_heat_is_radiation_and_the_split_can_be_set() {
    let radiation = &library()["ceiling-panel"].defaults.settings["radiation"];
    assert!(matches!(radiation.value, Value::Number(it) if it > 50.0));
    assert!(radiation.source.as_ref().is_some_and(|it| !it.is_empty()));

    let warmed = |percent: f64| {
        let mut run = Run::new();
        run.change_setting(PANEL, "radiation", percent);
        run.open_valve(100.0);
        let before = run.value(ROOM);
        run.run(30 * MINUTE);
        run.value(ROOM) - before
    };
    let (little, much) = (warmed(40.0), warmed(95.0));
    assert!(little > much + 0.05, "{little} K and {much} K");
}

#[test]
fn the_room_unit_holds_the_room_with_it() {
    let mut run = Run::new();
    run.change(Command::Write {
        who: Sender::Bms,
        point: id("room-unit-1/setpoint"),
        value: Value::Number(19.0),
    });
    run.run(48 * HOUR);
    for _ in 0..12 {
        run.run(HOUR);
        assert_near(run.value(ROOM), 19.0, 0.5);
    }
    let valve = run.value(VALVE);
    assert!(valve > 0.0, "{valve} %");
    assert!(run.value(PLATE) > run.value(ROOM) + 5.0);
}

/// What is there to look at is not on the network.
#[test]
fn it_offers_nothing_on_the_network() {
    let run = Run::new();
    let readings = run.clock.simulated().points().readings();
    let own = readings.iter().filter(|(id, _)| id.as_str() == PANEL);
    for (_, it) in own {
        assert!(
            !matches!(it.access, Access::Read | Access::ReadWrite),
            "{}",
            it.spec.id
        );
    }
}

#[test]
fn it_waits_cold_until_it_is_connected() {
    let mut run = Run::of(radiator_room());
    run.edit(Edit::Add {
        equipment: panel(),
        connections: vec![],
    });
    run.run(HOUR);
    assert_eq!(run.value(HEAT), 0.0);
    run.connect();
    run.open_valve(100.0);
    run.run(HOUR);
    assert!(run.value(HEAT) > 0.2, "{} kW", run.value(HEAT));
}

// Where it hangs.

/// A long one needs more room than a short one, and its pipes follow its ends.
#[test]
fn its_place_and_its_pipes_follow_its_length() {
    let mut run = Run::new();
    let length_of_pipes = |run: &Run| -> f64 {
        let pipes = run.building().connections().iter();
        let own = pipes.filter(|it| it.from.id.as_str() == PANEL || it.to.id.as_str() == PANEL);
        let lengths = own.map(|it| match it.sizes["length"].value {
            Value::Number(length) => length,
            Value::Switch(_) => unreachable!(),
        });
        lengths.sum()
    };
    let resize = |length: f64| {
        Command::Edit(Edit::Resize {
            equipment: name(PANEL),
            sizes: [(name("length"), Value::Number(length))].into(),
        })
    };
    run.change(resize(2.0));
    let short = length_of_pipes(&run);
    // As close to the wall in the west as it can be.
    let at = run.panel().position;
    let corner = run.building().rooms()[0].position;
    let to = |x_m: f64| {
        Command::Edit(Edit::Move {
            equipment: name(PANEL),
            room: Some(name("room-1")),
            position: serde_json::from_value(json!({ "x_m": x_m, "y_m": at.y_m, "z_m": at.z_m }))
                .expect("a position"),
            rotation_deg: 0.0,
        })
    };
    let refused = run.try_change(to(corner.x_m + 0.8)).expect_err("too close");
    assert!(refused.contains("in a wall"), "{refused}");
    run.change(to(corner.x_m + 1.05));
    // A longer one is moved out of the wall.
    run.change(resize(6.0));
    assert_near(run.panel().position.x_m, corner.x_m + 3.0, 1e-9);
    run.change(Command::Undo);
    assert_near(run.panel().position.x_m, corner.x_m + 1.05, 1e-9);
    run.change(Command::Undo);
    assert_near(length_of_pipes(&run), short, 1e-9);
}

/// Its pipes go to the wall just below the ceiling, and not down through the middle of the room.
#[test]
fn its_pipes_stay_out_of_the_room() {
    let run = Run::new();
    let room = &run.building().rooms()[0];
    let (at, size) = (room.position, room.size);
    let pipes = run.building().connections().iter();
    let own: Vec<_> = pipes
        .filter(|it| it.from.id.as_str() == PANEL || it.to.id.as_str() == PANEL)
        .collect();
    assert_eq!(own.len(), 2);
    for pipe in own {
        assert!(pipe.route.len() > 3, "{:?}", pipe.route);
        for point in &pipe.route {
            let to_wall = [
                point.x_m - at.x_m,
                at.x_m + size.width_m - point.x_m,
                point.y_m - at.y_m,
                at.y_m + size.depth_m - point.y_m,
            ];
            let nearest = to_wall.into_iter().fold(f64::MAX, f64::min);
            let below = at.z_m + size.height_m - point.z_m;
            let is_at_source = point.z_m - at.z_m < 1.0 && nearest < 1.0;
            assert!(
                nearest < 0.1 || below < 0.25 || is_at_source,
                "{point:?} in {:?}",
                pipe.route
            );
        }
    }
}

/// In the place of something on the floor, it goes up to the ceiling, and back down.
#[test]
fn it_hangs_from_the_ceiling_also_in_the_place_of_a_radiator() {
    let mut run = Run::of(radiator_room());
    let replace = |type_id: &str| Edit::Replace {
        equipment: name("radiator-1"),
        type_id: name(type_id),
        sizes: [].into(),
    };
    let height = |run: &Run| {
        let mut all = run.building().equipment().iter();
        let it = all.find(|it| it.id.as_str() == "radiator-1");
        it.expect("it is there").position.z_m
    };
    let room = run.building().rooms()[0].clone();
    run.edit(replace("ceiling-panel"));
    let top = height(&run) + library()["ceiling-panel"].look.size.height_m;
    assert_near(top, room.position.z_m + room.size.height_m, 1e-9);
    assert!(run.building().unconnected().is_empty());
    run.edit(replace("radiator"));
    let above = library()["radiator"].look.above_floor_m;
    assert_near(height(&run), room.position.z_m + above, 1e-9);
}

// The rules for equipment.json that came with it.

/// Reads the type after a change to its file.
fn changed(change: impl FnOnce(&mut Json)) -> Result<Library, String> {
    let path = repository().join("equipment/ceiling-panel/equipment.json");
    let text = fs::read_to_string(path).expect("the file");
    let mut json: Json = serde_json::from_str(&text).expect("JSON");
    change(&mut json);
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join("changed");
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    let loaded = load(&folder).map(|it| [it].into_iter().collect());
    loaded.map_err(|problems| format!("{problems:#?}"))
}

#[test]
fn mistakes_in_its_file_are_found() {
    assert!(changed(|_| ()).is_ok());
    let not_warm = |json: &mut Json| {
        json["sensors"][0]["measures"]["surface-temperature"]["part"] = json!("valve");
    };
    type Change = fn(&mut Json);
    let wrong: [(Change, &str); 4] = [
        (
            not_warm,
            "not a radiator, a ceiling panel, a chilled beam, or an evaporator",
        ),
        (
            |json| json["look"]["width_from"] = json!("valve-kvs"),
            "look.width_from",
        ),
        (
            |json| json["look"]["above_floor_m"] = json!(1),
            "look.above_floor_m",
        ),
        (
            |json| json["needs_room"] = json!(false),
            "\\\"needs_room\\\" must be true",
        ),
    ];
    for (change, expected) in wrong {
        let problems = changed(change).expect_err(expected);
        assert!(problems.contains(expected), "{problems}");
    }
}
