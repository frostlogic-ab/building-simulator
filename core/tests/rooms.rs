//! Rooms that share walls and air, with sun and people: `buildings/four-rooms`.
//!
//! ```text
//!   ┌──────────────┐ N
//!   │ north-office │ ↑
//!   ├──────────────┼─────────┐
//!   │ south-office │ meeting │   upper-office lies above south-office
//!   └──────────────┴─────────┘
//! ```

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{RoomState, library};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Problem, file};
use bsim_core::physics::media::Air;
use bsim_core::physics::room::{Gains, Inputs, Material, Outdoor, Passage, Room};
use bsim_core::physics::sun::{Position, Sunshine};
use bsim_core::physics::weather::years;
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use chrono::{NaiveDate, NaiveDateTime};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const HOUR: Duration = Duration::from_secs(3600);

/// Every wall between two of the rooms, as seen from both.
const SHARED: [[(&str, &str); 2]; 3] = [
    [("south-office", "north"), ("north-office", "south")],
    [("south-office", "east"), ("meeting-room", "west")],
    [("south-office", "ceiling"), ("upper-office", "floor")],
];

fn folder(name: &str) -> PathBuf {
    let buildings = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings");
    buildings.join(name)
}

fn four_rooms() -> Building {
    file::load(&folder("four-rooms"), &library()).expect("four-rooms should be valid")
}

/// `four-rooms` after `change`, which gets its files by name.
fn changed(change: impl FnOnce(&mut BTreeMap<String, Json>)) -> Result<Building, Vec<Problem>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(folder("four-rooms")).expect("the folder") {
        let path = entry.expect("a file").path();
        let name = path.file_name().expect("a name").to_string_lossy();
        let text = fs::read_to_string(&path).expect("a text");
        let json: Json = serde_json::from_str(&text).expect("JSON");
        files.insert(name.into_owned(), json);
    }
    change(&mut files);
    let folder = TempDir::new().expect("a temporary folder");
    for (name, json) in files {
        fs::write(folder.path().join(name), json.to_string()).expect("a file");
    }
    file::load(folder.path(), &library())
}

/// A building at work. It starts on Monday 2026-01-12 at midnight, at −10 °C.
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

    #[track_caller]
    fn send(&self, command: Command) {
        let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
    }

    fn set_people(&self, room: &str, people: f64) {
        self.send(Command::ChangePhysically {
            point: point(&format!("{room}/people")),
            value: Value::Number(people),
        });
    }

    fn switch_off_the_unit(&self) {
        self.send(Command::Write {
            who: Sender::You,
            point: point("ahu-1/auto"),
            value: Value::Switch(false),
        });
    }

    fn room(&self, id: &str) -> RoomState<'_> {
        let mut rooms = self.clock.simulated().rooms();
        let room = rooms.find(|it| it.id.as_str() == id);
        room.unwrap_or_else(|| panic!("there is no room {id}"))
    }

    fn measured(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.measured) {
            Some(Value::Number(number)) => number,
            other => panic!("{id}: {other:?}"),
        }
    }
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

fn at(month: u32, day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    let day = NaiveDate::from_ymd_opt(2026, month, day).expect("a date");
    day.and_hms_opt(hour, minute, 0).expect("a time")
}

#[track_caller]
fn assert_near(value: f64, expected: f64, share: f64) {
    let difference = (value - expected).abs();
    assert!(
        difference <= share * expected.abs(),
        "{value} is not {expected}"
    );
}

// Heat between rooms.

#[test]
fn heat_that_leaves_one_room_through_a_wall_enters_the_other() {
    let mut run = Run::new(four_rooms());
    // From before people come until the sun shines.
    run.run(6 * HOUR);
    let mut largest = [0.0_f64; 3];
    for _ in 0..6 * 60 {
        run.run(Duration::from_secs(60));
        for (walls, largest) in SHARED.iter().zip(&mut largest) {
            let [here, there] =
                walls.map(|(room, side)| run.room(room).room.heat_from_next_room(side));
            assert_eq!(here, -there, "{walls:?}");
            *largest = largest.max(here.abs());
        }
    }
    assert!(largest.iter().all(|it| *it > 5.0), "{largest:?} W");
}

/// The rooms alone, each with so much air of one temperature that it stays there.
#[test]
fn a_wall_between_rooms_lets_through_what_the_hand_calculation_says() {
    let building = four_rooms();
    // In °C, in the order of the building: south, north, meeting and upper.
    let temperatures = [20.0, 16.0, 24.0, 12.0];
    let rooms = building.rooms().iter().zip(temperatures);
    let mut rooms: Vec<_> = rooms
        .map(|(room, temperature)| Room::new(&building, room, temperature))
        .collect();
    let every_room: Vec<_> = rooms.iter().collect();
    let passages = Passage::all(&building, &every_room);
    for _ in 0..steps_in(72 * HOUR) {
        for passage in &passages {
            let two = rooms.get_disjoint_mut(passage.rooms);
            passage.pass(two.expect("two rooms"));
        }
        for (room, temperature) in rooms.iter_mut().zip(temperatures) {
            room.step(&Inputs {
                outdoor: Outdoor { temperature: 18.0 },
                supply: Air {
                    flow: 50.0,
                    temperature,
                },
                gains: Gains::default(),
            });
        }
    }

    let surface = |room: usize, side: &str, material: Material| {
        let mut surfaces = rooms[room].surfaces();
        let surface = surfaces.find(|it| it.side == side && it.material == material);
        surface.expect("a surface").temperature
    };
    // Area in m², and thickness over conductivity of the layers in m²·K/W.
    let inner_wall = 2.0 * 0.013 / 0.16 + 0.07 / 0.03;
    let floor = 0.022 / 0.12 + 2.0 * 0.02 / 0.03 + 0.2 / 1.4;
    let window = 2.0 * 2.1;
    // The frame has 2 W/(m²·K) from air to air, with 0.13 inside and 0.04 outside.
    let frame = 1.0 / 2.0 - 0.13 - 0.04;
    let ways = [
        ("north", 1, "south", Material::Wall, 24.0, inner_wall),
        ("east", 2, "west", Material::Wall, 15.0 - window, inner_wall),
        ("east", 2, "west", Material::Glass, 0.9 * window, 0.01),
        ("east", 2, "west", Material::Frame, 0.1 * window, frame),
        ("ceiling", 3, "floor", Material::Wall, 40.0, floor),
    ];
    for side in ["north", "east", "ceiling"] {
        let ways = ways.iter().filter(|it| it.0 == side);
        let expected: f64 = ways
            .map(|&(side, next, opposite, material, area, resistance)| {
                let there = surface(next, opposite, material);
                area * (there - surface(0, side, material)) / resistance
            })
            .sum();
        let heat = rooms[0].heat_from_next_room(side);
        println!("{side}: {heat:.2} W, by hand {expected:.2} W");
        assert!(heat.abs() > 10.0, "{side}: {heat} W");
        assert_near(heat, expected, 0.01);
    }
}

/// An open door mixes the air of two rooms, and what leaves one enters the other: heat,
/// moisture and CO₂.
#[test]
fn an_open_door_lets_warm_and_damp_air_into_a_cold_room() {
    let with_door = |openings: f64| {
        changed(|files| {
            let rooms = files.get_mut("rooms.json").expect("the rooms");
            let south = &mut rooms["rooms"][0];
            assert_eq!(south["id"], "south-office");
            south["settings"]["heat-to"]["value"] = json!(5);
            south["sides"]["east"]["doors"] = json!([{
                "offset_m": 1, "width_m": 1, "height_m": 2.1,
                "openings_per_h": openings, "open_s": 60,
            }]);
        })
    };
    let run = |building: Result<Building, Vec<Problem>>| {
        let mut run = Run::new(building.unwrap_or_else(|wrong| panic!("{wrong:#?}")));
        run.switch_off_the_unit();
        // People come at 07:00, and the door is opened from then on.
        run.run(7 * HOUR);
        run.set_people("meeting-room", 7.0);
        run.set_people("south-office", 0.0);
        assert_balance(&mut run.clock, HOUR);
        run
    };
    let (shut, open) = (run(with_door(0.0)), run(with_door(30.0)));
    let door = shut.clock.simulated().doors().next().expect("a door");
    assert!(
        !door.is_open && door.air_flow > 0.0,
        "the seals leak a little: {door:?}"
    );
    for (it, sign) in [("south-office", 1.0), ("meeting-room", -1.0)] {
        let (shut, open) = (shut.room(it), open.room(it));
        assert!(sign * (open.temperature - shut.temperature) > 0.3, "{it}");
        assert!(sign * (open.co2 - shut.co2) > 20.0, "{it}");
        assert!(sign * (open.water - shut.water) > 0.005, "{it}");
    }
}

/// Two rooms that are open to each other are nearly as warm, and the air for one can come in at the
/// other. The unit blows into the south office here, and takes the air from the meeting room.
#[test]
fn rooms_that_are_open_to_each_other_share_their_air() {
    let hall = |held_back: f64| {
        changed(|files| {
            let rooms = files.get_mut("rooms.json").expect("the rooms");
            let south = &mut rooms["rooms"][0];
            assert_eq!(south["id"], "south-office");
            south["settings"]["heat-to"]["value"] = json!(10);
            south["openings"] = json!([{
                "to": "meeting-room", "width_m": 2, "height_m": 2, "held_back": held_back,
            }]);
            let ducts = files.get_mut("connections.json").expect("the ducts");
            let ducts = ducts["connections"].as_array_mut().expect("a list");
            // Only its supply air is left of the one, and only the extract air of the other.
            let is_gone = |it: &Json| {
                let (from, to) = (&it["from"]["id"], &it["to"]["id"]);
                it["medium"] == "air" && (from == "south-office" || to == "meeting-room")
            };
            let all = ducts.len();
            ducts.retain(|it| !is_gone(it));
            assert_eq!(ducts.len(), all - 2);
        })
    };
    let run = |held_back| {
        let mut run = Run::new(hall(held_back).unwrap_or_else(|wrong| panic!("{wrong:#?}")));
        assert_balance(&mut run.clock, 2 * HOUR);
        run
    };
    let (open, nearly_shut) = (run(0.0), run(0.98));
    let between = |run: &Run| {
        let simulated = run.clock.simulated();
        let it = simulated.openings().next().expect("the opening");
        assert_eq!(
            it.rooms.map(|it| it.as_str()),
            ["south-office", "meeting-room"]
        );
        let difference =
            run.room("meeting-room").temperature - run.room("south-office").temperature;
        (it.through, it.air_flow, difference)
    };
    let (through, both_ways, difference) = between(&open);
    println!("{through:.3} kg/s through, {both_ways:.3} both ways, {difference:.2} K between them");
    // The air of the unit, which can go no other way. It does not depend on how wide it is.
    let supplied = open.room("south-office").air_flow * 1.2 / 1000.0;
    assert!(supplied > 0.02, "{supplied} kg/s");
    assert_near(through, supplied, 1e-6);
    assert!(both_ways > 0.0);
    let (_, less, larger) = between(&nearly_shut);
    println!("held back: {less:.3} kg/s both ways, {larger:.2} K");
    assert!(
        difference.abs() < 0.7 * larger.abs(),
        "{difference} and {larger} K"
    );
    // It is no door that someone can open.
    assert_eq!(open.clock.simulated().doors().count(), 0);
}

#[test]
fn openings_that_cannot_be_are_refused() {
    let cases = [
        (json!({ "to": "nowhere" }), "to", "there is no room"),
        (json!({ "to": "south-office" }), "to", "open to itself"),
        (
            json!({ "to": "upper-office" }),
            "to",
            "does not stand beside",
        ),
        (
            json!({ "width_m": 90 }),
            "width_m",
            "stand beside each other for only",
        ),
        (json!({ "height_m": 9 }), "height_m", "of height in common"),
    ];
    for (change, field, message) in cases {
        let mut opening = json!({ "to": "meeting-room", "width_m": 2, "height_m": 2 });
        for (name, value) in change.as_object().expect("fields") {
            opening[name] = value.clone();
        }
        let problems = changed(|files| {
            let rooms = files.get_mut("rooms.json").expect("the rooms");
            rooms["rooms"][0]["openings"] = json!([opening]);
        });
        let problems = problems.expect_err("it should be refused");
        let field = format!("rooms[0].openings[0].{field}");
        let is_there = |it: &Problem| it.field == field && it.message.contains(message);
        assert!(problems.iter().any(is_there), "{field}: {problems:#?}");
    }
    // Both rooms say it.
    let problems = changed(|files| {
        let rooms = files.get_mut("rooms.json").expect("the rooms");
        let rooms = rooms["rooms"].as_array_mut().expect("a list");
        for (room, to) in [
            ("south-office", "meeting-room"),
            ("meeting-room", "south-office"),
        ] {
            let room = rooms
                .iter_mut()
                .find(|it| it["id"] == room)
                .expect("the room");
            room["openings"] = json!([{ "to": to, "width_m": 2, "height_m": 2 }]);
        }
    });
    let problems = problems.expect_err("it should be refused");
    assert!(
        problems[0].message.contains("already described"),
        "{problems:#?}"
    );
}

/// Behind the wall is a space of −20 °C, and not the outdoors.
#[test]
fn a_side_can_face_a_space_that_is_always_as_warm() {
    let mut run = Run::new(
        changed(|files| {
            let rooms = files.get_mut("rooms.json").expect("the rooms");
            rooms["rooms"][0]["sides"]["floor"]["faces"] = json!({ "space-at": -20 });
        })
        .unwrap_or_else(|wrong| panic!("{wrong:#?}")),
    );
    let mut usual = Run::new(four_rooms());
    for it in [&mut run, &mut usual] {
        it.switch_off_the_unit();
    }
    assert_balance(&mut run.clock, 12 * HOUR);
    usual.run(12 * HOUR);
    let (colder, usual) = (run.room("south-office"), usual.room("south-office"));
    assert!(colder.temperature < usual.temperature - 0.3);
}

#[test]
fn doors_and_spaces_that_cannot_be_are_refused() {
    type Change = fn(&mut Json);
    let cases: [(&str, Change, &str, &str); 6] = [
        (
            "north",
            |it| it["offset_m"] = json!(500),
            ".width_m",
            "the door does not fit",
        ),
        (
            "north",
            |it| it["height_m"] = json!(9),
            ".height_m",
            "higher than the wall",
        ),
        (
            "north",
            |it| it["open_s"] = json!(900),
            ".open_s",
            "more than an hour",
        ),
        ("ceiling", |_| {}, "", "only a wall that faces another room"),
        ("west", |_| {}, "", "only a wall that faces another room"),
        ("floor", |_| {}, "", "only a wall that faces another room"),
    ];
    for (side, change, field, message) in cases {
        let mut door = json!({
            "offset_m": 1, "width_m": 1, "height_m": 2, "openings_per_h": 6, "open_s": 20,
        });
        change(&mut door);
        let problems = changed(|files| {
            let rooms = files.get_mut("rooms.json").expect("the rooms");
            rooms["rooms"][0]["sides"][side]["doors"] = json!([door]);
        });
        let problems = problems.expect_err("it should be refused");
        let field = format!("rooms[0].sides.{side}.doors[0]{field}");
        let is_there = |it: &Problem| it.field == field && it.message.contains(message);
        assert!(problems.iter().any(is_there), "{field}: {problems:#?}");
    }

    let problems = changed(|files| {
        let rooms = files.get_mut("rooms.json").expect("the rooms");
        rooms["rooms"][0]["sides"]["floor"]["faces"] = json!({ "space-at": 500 });
    });
    let problems = problems.expect_err("it should be refused");
    assert_eq!(problems[0].field, "rooms[0].sides.floor.faces.space-at");
}

#[test]
fn the_heat_of_the_whole_floor_adds_up_over_a_day() {
    assert_balance(&mut Run::new(four_rooms()).clock, 24 * HOUR);
}

#[test]
fn each_room_cools_at_its_own_pace() {
    let mut run = Run::new(four_rooms());
    run.switch_off_the_unit();
    run.run(6 * HOUR);
    let left = |id| run.room(id).temperature;
    let (north, south) = (left("north-office"), left("south-office"));
    let (meeting, upper) = (left("meeting-room"), left("upper-office"));
    println!("north {north:.2}, south {south:.2}, meeting {meeting:.2}, upper {upper:.2} °C");
    for it in [north, south, meeting, upper] {
        assert!(it < 20.9, "{it} °C");
    }
    // The meeting room has a third of the windows.
    assert!(meeting > south + 0.3 && meeting > north + 0.3);
    // The roof has bare concrete on its inside, which gives heat back.
    assert!(upper > south + 0.3 && upper < meeting);
}

#[test]
fn a_room_warms_the_one_next_to_it() {
    let warmed = |people: f64| {
        let mut run = Run::new(four_rooms());
        run.switch_off_the_unit();
        run.set_people("meeting-room", people);
        run.run(12 * HOUR);
        run.room("south-office").temperature
    };
    let (empty, full) = (warmed(0.0), warmed(20.0));
    assert!(full > empty + 0.3, "{empty} and {full} °C");
}

// People.

#[test]
fn co2_and_moisture_with_seven_people_settle_at_the_hand_calculation() {
    let mut run = Run::new(four_rooms());
    let flow = |run: &Run| run.room("meeting-room").air_flow;
    run.run(7 * HOUR);
    let before = flow(&run);
    assert_near(run.room("meeting-room").co2, 420.0, 1e-6);
    run.run(6 * HOUR);
    let room = run.room("meeting-room");
    assert_eq!(room.people, 7.0);
    assert_near(room.air_flow, before, 1e-6);
    assert_near(room.air_flow, 60.0, 0.1);

    // Seven people breathe out 20 l/h each. The supply air is outdoor air, 420 ppm.
    let from_people = 7.0 * 20.0 / 3600.0;
    let expected = 420.0 + from_people / room.air_flow * 1e6;
    println!("{:.1} ppm, by hand {expected:.1} ppm", room.co2);
    assert_near(room.co2, expected, 0.02);
    // The sensor shows 20 ppm too much, in steps of 10.
    let measured = run.measured("room-unit-3/co2");
    assert!(
        (measured - 20.0 - room.co2).abs() <= 5.0,
        "{measured} ppm measured"
    );

    // They also give off 50 g/h each, to air of 1.2 kg/m³. At −10 °C, air holds
    // 1.76 g/kg at most, and has 85% of that. Water vapour of 0.622 g/g is all of the
    // pressure of 101 325 Pa, and saturated air of 0 °C has 611 Pa.
    let water = 0.85 * 1.76 + 7.0 * 50.0 / 3600.0 / (room.air_flow * 1.2 / 1000.0);
    let pressure = water / 1000.0 / 0.622 * 101_325.0;
    let t = room.temperature;
    let saturated = 611.2 * f64::exp(17.62 * t / (243.12 + t));
    let expected = 100.0 * pressure / saturated;
    println!("{:.1}% at {t:.1} °C, by hand {expected:.1}%", room.humidity);
    assert_near(room.humidity, expected, 0.02);
}

#[test]
fn people_lighting_and_equipment_follow_the_day() {
    let mut run = Run::new(four_rooms());
    let people = |run: &Run| {
        let rooms = run.clock.simulated().rooms();
        rooms.map(|it| it.people).collect::<Vec<_>>()
    };
    run.run(7 * HOUR);
    assert_eq!(people(&run), [0.0; 4]);
    let before = run.room("north-office").temperature;
    run.run(HOUR);
    // 40 m² with 20 m² for each, and 21 m² with 3 m² for each.
    assert_eq!(people(&run), [2.0, 2.0, 7.0, 2.0]);
    assert!(run.room("north-office").temperature > before + 1.0);
    run.run(11 * HOUR + Duration::from_secs(1));
    assert_eq!(people(&run), [0.0; 4]);
}

#[test]
fn the_number_of_people_is_set_by_hand_and_undone() {
    let mut run = Run::new(four_rooms());
    run.run(8 * HOUR);
    run.set_people("north-office", 10.0);
    run.run(HOUR);
    let full = run.room("north-office");
    let co2 = full.co2;
    assert_eq!(full.people, 10.0);
    run.send(Command::Undo);
    run.run(HOUR);
    let room = run.room("north-office");
    assert_eq!(room.people, 2.0);
    assert!(room.co2 < co2 - 200.0, "{} after {co2} ppm", room.co2);
}

// Sun.

/// What <https://www.timeanddate.com/sun/sweden/stockholm> publishes for 2026: when
/// the sun is highest, on a clock without summer time, and how high it then stands.
const PUBLISHED: [(u32, u32, u32, u32, f64); 7] = [
    (1, 1, 11, 51, 7.8),
    (1, 15, 11, 57, 9.7),
    (1, 31, 12, 1, 13.4),
    (3, 20, 11, 55, 30.6),
    (6, 21, 11, 49, 54.1),
    (12, 1, 11, 36, 8.9),
    (12, 21, 11, 45, 7.3),
];
/// In degrees. The published heights are rounded to 0.1° and may have the refraction
/// of the air in them, which is 0.1° for a sun this low. The engine leaves it out.
const HEIGHT_TOLERANCE: f64 = 0.2;
/// In degrees. In the minute that the published times are rounded to, the sun moves
/// up to 0.4° to the side.
const DIRECTION_TOLERANCE: f64 = 0.4;

#[test]
fn the_sun_stands_as_high_as_published_for_stockholm() {
    let building = four_rooms();
    let stockholm = building.location().expect("a location");
    for (month, day, hour, minute, height) in PUBLISHED {
        let time = at(month, day, hour, minute);
        let sun = Position::at(stockholm, time);
        println!("{time}: {sun:.2?}, published {height}°");
        assert!((sun.height - height).abs() <= HEIGHT_TOLERANCE, "{time}");
        assert!(
            (sun.direction - 180.0).abs() <= DIRECTION_TOLERANCE,
            "{time}"
        );
    }
    // On 15 January the sun rises at 08:30 and sets at 15:24. It is then 0.83° below
    // the horizon, because the air bends its light and because it is not a point.
    for (hour, minute) in [(8, 30), (15, 24)] {
        let sun = Position::at(stockholm, at(1, 15, hour, minute));
        assert!((sun.height + 0.83).abs() < HEIGHT_TOLERANCE, "{sun:?}");
    }
}

#[test]
fn a_south_room_gets_more_sun_than_a_north_room_at_noon_in_january() {
    let mut run = Run::new(four_rooms());
    run.run(4 * HOUR);
    assert_eq!(run.room("south-office").heat_from_sun, 0.0);
    run.run(8 * HOUR);
    let sun = |id| run.room(id).heat_from_sun;
    let (south, north, upper) = (
        sun("south-office"),
        sun("north-office"),
        sun("upper-office"),
    );
    println!("south {south:.0} W, north {north:.0} W, under an overhang {upper:.0} W");
    // They have the same windows.
    assert!(north > 0.0 && south > 10.0 * north);
    // The sun is so low that an overhang of 1 m shades only a little.
    assert!(upper < south && upper > 0.8 * south);
    // Never more than what the glass gets when it faces a sun without any air.
    let glass = 3.0 * 2.2 * 1.6 * 0.75;
    assert!(south < 0.5 * glass * 1420.0);
}

#[test]
fn each_direction_has_the_sun_at_its_own_time() {
    let building = changed(|files| {
        // One window in each direction, in rooms of their own.
        let rooms = files.get_mut("rooms.json").unwrap()["rooms"]
            .as_array_mut()
            .unwrap();
        for (room, side) in rooms.iter_mut().zip(["south", "north", "east", "west"]) {
            for name in ["floor", "ceiling", "north", "east", "south", "west"] {
                room["sides"][name] =
                    json!({ "construction": "inner-wall", "faces": "same-temperature" });
            }
            room["sides"][side] = json!({
                "construction": "outside-wall",
                "faces": "outdoor",
                "windows": [{
                    "window_type": "triple-glazed",
                    "offset_m": 1, "sill_m": 1, "width_m": 1, "height_m": 1,
                }],
            });
        }
    });
    let building = building.expect("a valid building");
    let location = building.location().expect("a location");
    let rooms = building.rooms().iter();
    let rooms: Vec<_> = rooms.map(|it| Room::new(&building, it, 20.0)).collect();
    let heat = |hour| {
        let sunshine = Sunshine::clear(location, at(6, 21, hour, 0));
        let heat = rooms.iter().map(|it| it.heat_from_sun(&sunshine));
        <[f64; 4]>::try_from(heat.collect::<Vec<_>>()).expect("four rooms")
    };
    let [south, north, east, west] = heat(8);
    assert!(
        east > south && south > west && east > 4.0 * north,
        "{:?}",
        heat(8)
    );
    let [south, north, east, west] = heat(16);
    assert!(
        west > south && south > east && west > 4.0 * north,
        "{:?}",
        heat(16)
    );
    assert_eq!(heat(0), [0.0; 4]);
}

#[test]
fn real_weather_brings_its_own_sun_while_people_follow_the_clock() {
    let building = changed(|files| {
        // A Sunday in July, on a Monday in January.
        files.get_mut("building.json").unwrap()["weather"] =
            json!({ "year": "stockholm-2019", "from": "2019-07-21" });
    });
    let mut run = Run::new(building.expect("a valid building"));
    run.run(12 * HOUR);
    let sunday = NaiveDate::from_ymd_opt(2019, 7, 21).expect("a date");
    let noon = sunday.and_hms_opt(12, 0, 0).expect("a time");
    let year = years().values().next().expect("a year");
    let weather = year.at(noon);
    assert!(weather.direct_sun > 0.0 && weather.diffuse_sun > 0.0);
    let building = four_rooms();
    let sunshine = Sunshine::of(building.location().expect("a location"), &weather);
    println!("{sunshine:.1?}");
    assert!(sunshine.position.height > 50.0);
    assert_near(
        run.room("south-office").heat_from_sun,
        heat_in_south(&sunshine),
        1e-3,
    );
    assert_eq!(run.room("meeting-room").people, 7.0);
}

#[test]
fn the_sky_is_clear_when_the_weather_is_set_by_hand() {
    let mut run = Run::new(four_rooms());
    run.run(12 * HOUR);
    let building = four_rooms();
    let location = building.location().expect("a location");
    let sunshine = Sunshine::clear(location, at(1, 12, 12, 0));
    assert_near(
        run.room("south-office").heat_from_sun,
        heat_in_south(&sunshine),
        1e-3,
    );
}

/// What `sunshine` sends into the south office, in W.
fn heat_in_south(sunshine: &Sunshine) -> f64 {
    let building = four_rooms();
    let mut rooms = building.rooms().iter();
    let south = rooms.find(|it| it.id.as_str() == "south-office");
    Room::new(&building, south.expect("the room"), 20.0).heat_from_sun(sunshine)
}

// Air.

#[test]
fn the_rooms_share_the_air_of_the_unit() {
    let mut run = Run::new(four_rooms());
    run.run(HOUR);
    let rooms: Vec<_> = run.clock.simulated().rooms().collect();
    let sum: f64 = rooms.iter().map(|it| it.air_flow).sum();
    let unit = run.clock.simulated().points();
    let unit = unit.values(&point("ahu-1/air-flow"));
    let Some(Value::Number(unit)) = unit.and_then(|it| it.true_value) else {
        panic!("the unit measures its air flow");
    };
    assert_near(sum, unit, 1e-6);
    // The shortest ducts give the most air.
    let flows: Vec<_> = rooms.iter().map(|it| it.air_flow).collect();
    assert!(flows[3] > flows[0] && flows[0] > flows[1], "{flows:?} l/s");
    assert_near(flows[1], flows[2], 1e-6);
}

#[test]
fn used_air_can_go_on_through_the_next_room() {
    let building = changed(|files| {
        let connections = files.get_mut("connections.json").unwrap()["connections"]
            .as_array_mut()
            .unwrap();
        // The meeting room has no extract air. Its air leaves through the south office.
        let extract = "extract-air-meeting-room";
        let door = connections.iter_mut().find(|it| it["id"] == extract);
        let door = door.unwrap();
        door["to"] = json!({ "id": "south-office", "port": "air" });
        door["sizes"]["diameter"]["value"] = json!(300);
        door["sizes"]["length"]["value"] = json!(0.1);
    });
    let mut run = Run::new(building.expect("a valid building"));
    run.set_people("south-office", 0.0);
    run.run(13 * HOUR);
    let (meeting, south) = (run.room("meeting-room"), run.room("south-office"));
    assert!(south.air_flow > 1.5 * meeting.air_flow);
    // The rest of its air is fresh.
    let used = meeting.air_flow / south.air_flow;
    let expected = 420.0 + used * (meeting.co2 - 420.0);
    assert_near(south.co2, expected, 0.02);
    assert_balance(&mut run.clock, 2 * HOUR);
}

// The building files.

#[test]
fn one_room_has_neither_sun_nor_people() {
    let building = file::load(&folder("one-room"), &library()).expect("a valid building");
    let mut run = Run::new(building);
    run.run(12 * HOUR);
    let room = run.room("room-1");
    assert_eq!((room.people, room.heat_from_sun), (0.0, 0.0));
    assert_near(room.co2, 420.0, 1e-9);
    // Someone can still put people there. They then stay.
    run.set_people("room-1", 7.0);
    run.run(12 * HOUR);
    let room = run.room("room-1");
    assert_eq!(room.people, 7.0);
    assert_near(
        room.co2,
        420.0 + 7.0 * 20.0 / 3600.0 / room.air_flow * 1e6,
        0.02,
    );
}

#[test]
fn saving_it_gives_the_same_files() {
    let to = TempDir::new().expect("a temporary folder");
    file::save(&four_rooms(), to.path()).expect("it can be written");
    for entry in fs::read_dir(folder("four-rooms")).expect("the folder") {
        let path = entry.expect("a file").path();
        let saved = to.path().join(path.file_name().expect("a name"));
        let read = |path: &Path| fs::read_to_string(path).expect("a text");
        assert_eq!(read(&saved), read(&path), "{path:?}");
    }
}

#[test]
fn both_rooms_must_describe_the_same_wall() {
    fn side<'a>(files: &'a mut BTreeMap<String, Json>, room: usize, side: &str) -> &'a mut Json {
        &mut files.get_mut("rooms.json").unwrap()["rooms"][room]["sides"][side]
    }
    type Change = fn(&mut BTreeMap<String, Json>);
    let cases: [(Change, &str); 4] = [
        (
            |files| side(files, 1, "south")["faces"] = json!("same-temperature"),
            "the south side of \"north-office\" does not face \"south-office\"",
        ),
        (
            |files| files.get_mut("rooms.json").unwrap()["rooms"][1]["size"]["width_m"] = json!(9),
            "the south side of \"north-office\" is 9 × 3 m, but this one is 8 × 3 m",
        ),
        (
            |files| side(files, 2, "west")["windows"][0]["width_m"] = json!(1),
            "the west side of \"meeting-room\" has other windows",
        ),
        (
            |files| side(files, 3, "floor")["construction"] = json!("ceiling"),
            "the floor side of \"upper-office\" does not have the same layers in the other order",
        ),
    ];
    for (change, message) in cases {
        let problems = changed(change).expect_err("the building is broken");
        assert!(
            problems.iter().any(|it| it.message == message),
            "{problems:#?}"
        );
    }
}

#[test]
fn with_a_location_every_window_needs_a_g_value() {
    let without = |files: &mut BTreeMap<String, Json>| {
        let windows = &mut files.get_mut("constructions.json").unwrap()["window_types"];
        windows[0].as_object_mut().unwrap().remove("g_value");
    };
    let problems = changed(without).expect_err("the building is broken");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0].field, "window_types[0].g_value");
}
