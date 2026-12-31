//! The office template, `templates/office`: three floors, a fan room on the roof, and the
//! rooms for machines in the basement. `cold_rooms.rs` has the tests of the cold rooms, and
//! `office_dependencies.rs` those of what depends on what.
//!
//! ```text
//!   roof               ┌──────────┐                                              N
//!                      │ fan-room │                                              ↑
//!              ┌───────┴──────────┴──┬───────────┬────────────────┐
//!   floor 3    │    open-office-3    │ boardroom │ project-studio │
//!              ├───────────────┬─────┴────────┬──┴─────────┬──────┴──────┐
//!   floor 2    │ open-office-2 │ meeting-room │ quiet-room │ server-room │
//!              ├───────────┬───┴────────┬─────┴───┬────────┴──┬──────────┴───┐
//!   floor 1    │ reception │ restaurant │ kitchen │ cold-room │ freezer-room │
//!              ├───────────┴───────────┬┴─────────┴─┬─────────┴─────┬────────┴────────┐
//!   basement   │ district-heating-room │ water-room │ cooling-plant │ electrical-room │
//!              └───────────────────────┴────────────┴───────────────┴─────────────────┘
//! ```

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{RoomState, library};
use bsim_core::model::file::{self, save};
use bsim_core::model::room::Faces;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id};
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use common::assert_balance;
use serde_json::Value as Json;
use tempfile::TempDir;

const HOUR: Duration = Duration::from_secs(3600);

/// The winter design temperature of Stockholm, in °C.
const COLD: f64 = -13.3;

/// Each room with a room unit, and the setpoint that the unit has, in °C.
const HEATED: [(&str, f64); 14] = [
    ("open-office-2", 21.0),
    ("meeting-room", 21.0),
    ("quiet-room", 21.0),
    ("restaurant", 21.0),
    ("kitchen", 20.0),
    ("reception", 21.0),
    ("open-office-3", 21.0),
    ("boardroom", 21.0),
    ("project-studio", 21.0),
    ("fan-room", 16.0),
    ("district-heating-room", 15.0),
    ("water-room", 15.0),
    ("cooling-plant", 15.0),
    ("electrical-room", 16.0),
];
/// How many of them are above the ground.
const ABOVE_GROUND: usize = 10;
/// The rooms where people work.
const OFFICES: [&str; 7] = [
    "reception",
    "open-office-2",
    "meeting-room",
    "quiet-room",
    "open-office-3",
    "boardroom",
    "project-studio",
];
const SERVER_ROOM: &str = "server-room";

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office")
}

fn office() -> Building {
    file::load(&folder(), &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

/// The office with another start of the run, and with the weather that begins on the day
/// `weather_from`.
fn starting(start: &str, weather_from: &str) -> Building {
    let copy = TempDir::new().expect("a temporary folder");
    for (name, text) in files_in(&folder()) {
        fs::write(copy.path().join(name), text).expect("a file");
    }
    let file = copy.path().join("building.json");
    let text = fs::read_to_string(&file).expect("a text");
    let mut building: Json = serde_json::from_str(&text).expect("JSON");
    building["start"] = start.into();
    building["weather"]["from"] = weather_from.into();
    fs::write(file, building.to_string()).expect("a file");
    file::load(copy.path(), &library()).expect("only the start is another")
}

/// The files of a building, without the folder of its BMS and what is about the template.
fn files_in(folder: &Path) -> BTreeMap<String, String> {
    let files = fs::read_dir(folder).expect("the folder");
    let files = files.map(|it| it.expect("a file").path());
    let is_data = |it: &Path| it.extension().is_some_and(|it| it == "json");
    let files = files.filter(|it| it.is_file() && is_data(it) && !it.ends_with("template.json"));
    let files = files.map(|it| {
        let name = it.file_name().expect("a name").to_string_lossy();
        let text = fs::read_to_string(&it).expect("a text");
        (name.into_owned(), text)
    });
    files.collect()
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

/// The office at work, without its BMS. Every room starts at the temperature it is
/// heated to.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn new(building: Building) -> Self {
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    /// On a Saturday at midnight and at −13.3 °C outdoors. Nobody comes for two days, so
    /// only the heating warms the rooms, and what is never switched off.
    fn on_a_cold_weekend() -> Self {
        let mut run = Self::new(starting("2026-01-17T00:00:00", "2019-01-14"));
        run.change(Command::ChangePhysically {
            point: point("outdoor/temperature"),
            value: Value::Number(COLD),
        });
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
    fn write(&mut self, to: &str, value: f64) {
        self.change(Command::Write {
            who: Sender::You,
            point: point(to),
            value: Value::Number(value),
        });
    }

    /// What a sensor reads, or what is true where nothing measures it.
    #[track_caller]
    fn number(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.measured.or(it.true_value)) {
            Some(Value::Number(number)) => number,
            other => panic!("{id} is {other:?}"),
        }
    }

    /// The rule of `cold_water` in `bms/control.json`: 1 °C above the highest dew point of
    /// the rooms with people, so that no water settles on the beams, and 14.5 to 18 °C. It
    /// tells the room units too. The kitchen, with unit 9, does not count.
    fn set_the_cold_water_as_a_bms(&mut self) {
        let units = [1, 2, 3, 8, 10, 11, 12, 13];
        let dew_points = units.map(|it| self.number(&format!("room-unit-{it}/dew-point")));
        let highest = dew_points.into_iter().fold(f64::MIN, f64::max);
        let water = (highest + 1.0).clamp(14.5, 18.0);
        self.write("chiller-1/cold-water-setpoint", water);
        for unit in units.into_iter().chain([9]) {
            self.write(&format!("room-unit-{unit}/cold-water-temperature"), water);
        }
    }

    /// The heating with all that brings heat: the district heating, and the unit, which
    /// would blow in cold air without it.
    fn switch_the_heating(&mut self, on: bool) {
        self.change(Command::ChangePhysically {
            point: point("substation-1/district-valve"),
            value: Value::Switch(on),
        });
        self.change(Command::Write {
            who: Sender::You,
            point: point("ahu-1/auto"),
            value: Value::Switch(on),
        });
    }

    fn room(&self, id: &str) -> RoomState<'_> {
        let mut rooms = self.clock.simulated().rooms();
        let room = rooms.find(|it| it.id.as_str() == id);
        room.unwrap_or_else(|| panic!("there is no room {id}"))
    }
}

/// The outside walls and windows of a room for each m² of its floor.
fn outside_share(building: &Building, id: &str) -> f64 {
    let mut rooms = building.rooms().iter();
    let room = rooms.find(|it| it.id.as_str() == id).expect("a room");
    let (sides, size) = (&room.sides, room.size);
    let walls = [
        (&sides.north, size.width_m),
        (&sides.east, size.depth_m),
        (&sides.south, size.width_m),
        (&sides.west, size.depth_m),
    ];
    let outside = walls.iter().filter(|(it, _)| it.faces == Faces::Outdoor);
    let length: f64 = outside.map(|(_, length)| length).sum();
    length * size.height_m / room.floor_area()
}

#[test]
fn every_heated_room_reaches_its_setpoint_on_the_coldest_day() {
    let mut run = Run::on_a_cold_weekend();
    run.switch_the_heating(false);
    run.run(8 * HOUR);
    // The plant rooms are under the ground and hardly cool, so they are not among these.
    for (id, setpoint) in &HEATED[..ABOVE_GROUND] {
        let cold = run.room(id).temperature;
        println!("{id}: {cold:.2} °C without heating");
        // The restaurant has the least outside walls, and cools the least.
        assert!(cold < setpoint - 0.5, "{id}: {cold} °C");
    }

    // Until six on Sunday morning, when there has been no sun for 14 hours.
    run.switch_the_heating(true);
    run.run(22 * HOUR);
    for (id, setpoint) in HEATED {
        let room = run.room(id);
        println!("{id}: {:.2} °C", room.temperature);
        // The sensor of the room unit shows 0.1 °C too much, so the room is a little
        // colder than what is asked for.
        let least = setpoint - 0.3;
        assert!(room.temperature > least, "{id}: {} °C", room.temperature);
    }
    // Nor are they too warm. The room of the district heating is, by a degree: it gets supply
    // air of 19 °C, and the heat of the pump and the pipes.
    for (id, setpoint) in &HEATED[..ABOVE_GROUND] {
        let room = run.room(id);
        assert!(room.temperature < setpoint + 0.3, "{id}");
    }
}

/// From midnight until eight on Sunday morning, before the sun. The order, from the
/// room that cools most to the one that cools least, and the reason:
///
/// 1. The open office has outside walls and windows on three sides: 0.79 m² for each m²
///    of floor.
/// 2. The meeting room has them on two sides, and 0.55 m².
/// 3. The quiet room has as much of them as the meeting room, but the server room behind
///    one of its walls. That is warmer, and gives it heat.
/// 4. The plant room has no windows, and soil outside its walls. What it loses at once is
///    the warm supply air.
/// 5. The server room has the servers, which go on. Its cooler holds it at 22 °C.
#[test]
fn each_room_cools_at_its_own_pace_without_heating() {
    const ORDER: [&str; 5] = [
        "open-office-2",
        "meeting-room",
        "quiet-room",
        "district-heating-room",
        SERVER_ROOM,
    ];
    let building = office();
    let [open, meeting, quiet] = [0, 1, 2].map(|it| outside_share(&building, ORDER[it]));
    assert!((open - 0.79).abs() < 0.01 && (meeting - 0.55).abs() < 0.01);
    assert!((meeting - quiet).abs() < 1e-9);

    let mut run = Run::on_a_cold_weekend();
    run.run(24 * HOUR);
    let temperatures = |run: &Run| ORDER.map(|id| run.room(id).temperature);
    let before = temperatures(&run);
    run.switch_the_heating(false);
    run.run(8 * HOUR);
    let after = temperatures(&run);
    let lost: Vec<_> = before.iter().zip(after).map(|(it, now)| it - now).collect();
    for (id, lost) in ORDER.iter().zip(&lost) {
        println!("{id}: {lost:.2} K colder");
    }
    for (pair, rooms) in lost.windows(2).zip(ORDER.windows(2)) {
        assert!(pair[0] > pair[1] + 0.05, "{rooms:?}: {pair:?} K");
    }
    assert!(lost[0] > 2.0, "the open office lost {} K", lost[0]);

    let from_the_servers = run.room("quiet-room").room.heat_from_next_room("east");
    println!("the quiet room gets {from_the_servers:.0} W from the server room");
    assert!(from_the_servers > 10.0, "{from_the_servers} W");
}

/// As the template starts: a Monday with people, sun and the weather of January 2019.
#[test]
fn the_heat_of_the_office_adds_up_over_a_day() {
    assert_balance(&mut Run::new(office()).clock, 24 * HOUR);
}

/// They run beside each other, so that the first value that differs can be named. People come to
/// work in these hours, and everything starts.
#[test]
fn two_runs_of_the_office_give_identical_data() {
    let start = || Run::new(starting("2026-01-12T07:00:00", "2019-01-14"));
    let (mut one, mut other) = (start(), start());
    for step in 0..steps_in(2 * HOUR) {
        for run in [&mut one, &mut other] {
            if step == steps_in(HOUR) {
                run.write("room-unit-1/setpoint", 23.0);
            } else {
                run.run(STEP);
            }
        }
        let [points, others] = [&one, &other].map(|it| it.clock.simulated().points());
        assert_eq!(points.iter().count(), others.iter().count());
        for (point, other) in points.iter().zip(others.iter()) {
            assert_eq!(point, other, "after step {step}");
        }
    }
    let rooms = [&one, &other].map(|run| {
        let rooms = run.clock.simulated().rooms();
        let bits = rooms.map(|it| (it.id.clone(), it.temperature.to_bits()));
        bits.collect::<Vec<_>>()
    });
    assert_eq!(rooms[0], rooms[1]);
}

/// Friday 19 July 2019 in Stockholm: up to 27 °C, and sunny until a shower in the afternoon.
/// The air gets damp in the shower, and the cold water follows it, as with a BMS.
#[test]
fn no_office_is_above_25_degrees_on_a_warm_july_day() {
    let mut run = Run::new(starting("2026-07-16T18:00:00", "2019-07-18"));
    for _ in 0..6 * 6 {
        run.set_the_cold_water_as_a_bms();
        run.run(HOUR / 6);
    }
    let mut warmest = [0.0_f64; OFFICES.len()];
    let mut outdoors = 0.0_f64;
    for minute in 0..24 * 60 {
        if minute % 10 == 0 {
            run.set_the_cold_water_as_a_bms();
        }
        run.run(HOUR / 60);
        for (most, id) in warmest.iter_mut().zip(OFFICES) {
            *most = most.max(run.room(id).temperature);
        }
        outdoors = outdoors.max(run.number("outdoor/temperature"));
    }
    println!("{outdoors:.1} °C outdoors at most");
    assert!(outdoors > 25.0);
    for (id, most) in OFFICES.iter().zip(warmest) {
        println!("{id}: {most:.2} °C at most");
        assert!(most <= 25.0, "{id}: {most} °C");
    }
}

/// The dampers give less while less is enough: see `vav.rs`. Here all rooms are too warm at
/// once, so that each asks for all the air it can get.
#[test]
fn each_room_can_get_the_outdoor_air_it_is_planned_for() {
    let building = office();
    let mut run = Run::new(building.clone());
    for number in 1..=10 {
        run.write(&format!("supply-damper-{number}/cooling-setpoint"), 15.0);
    }
    run.run(HOUR / 2);
    for room in building.rooms() {
        let air = room.settings.get(&id("outdoor-air")).map(|it| it.value);
        let planned = match air {
            Some(Value::Number(per_m2)) => per_m2 * room.floor_area(),
            _ => 0.0,
        };
        let flow = run.room(room.id.as_str()).air_flow;
        println!("{}: {flow:.0} l/s, planned {planned:.0} l/s", room.id);
        assert!((flow - planned).abs() <= 0.1 * planned, "{}", room.id);
    }
}

// The files.

#[test]
fn saving_the_office_gives_no_git_diff() {
    let copy = TempDir::new().expect("a temporary folder");
    save(&office(), copy.path()).expect("the office should be saved");
    assert_eq!(files_in(copy.path()), files_in(&folder()));
}

#[test]
fn every_number_in_the_office_has_a_source() {
    let building = office();
    let lists = [
        building
            .rooms()
            .iter()
            .map(|it| (&it.id, &it.settings))
            .collect::<Vec<_>>(),
        building
            .equipment()
            .iter()
            .flat_map(|it| [(&it.id, &it.sizes), (&it.id, &it.settings)])
            .collect(),
        building
            .connections()
            .iter()
            .map(|it| (&it.id, &it.sizes))
            .collect(),
    ];
    for (owner, values) in lists.iter().flatten() {
        for (id, quantity) in *values {
            let is_number = matches!(quantity.value, Value::Number(_));
            let has_source = quantity.source.is_some();
            assert!(!is_number || has_source, "{owner}: {id} has no source");
        }
    }
}

/// The BMS finds the devices with these files, so they must say what the core serves.
#[test]
fn the_bms_has_the_address_of_every_device() {
    let expected = TempDir::new().expect("a folder");
    let mut addresses = process::Command::new(env!("CARGO_BIN_EXE_bsim-core"));
    addresses.arg("addresses").arg(folder());
    addresses.arg("--for-bms").arg(expected.path());
    let output = addresses.output().expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");
    let expected = files_in(expected.path());
    let mut found = files_in(&folder().join("bms/devices"));
    // Git ignores the CSV files that are written beside them.
    found.retain(|name, _| name.ends_with(".json"));
    assert!(
        found == expected,
        "templates/office/bms/devices is out of date. Run: cargo run -p bsim-core -- addresses templates/office --for-bms templates/office/bms/devices"
    );
}
