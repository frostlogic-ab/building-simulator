//! How the BMS sets the heating water by the outdoor temperature, and the setpoints of
//! the rooms: first the calculation alone, then with small Modbus devices that are made
//! for it.

mod common;

use std::fs;
use std::time::{Duration, SystemTime};

use bsim_bms::api::{Command, Order};
use bsim_bms::config::{ControlFile, Project};
use bsim_bms::control::heating_curve::{Curve, CurvePoint};
use bsim_bms::run::Bms;
use common::{Behaviour, INTERVAL, TRIES, TestDevice, number, project, switch, write};
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio::sync::oneshot;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

// The calculation.

fn curve(shift: f64) -> Curve {
    let points = [(-10.0, 50.0), (0.0, 40.0), (20.0, 20.0)];
    Curve {
        points: points
            .map(|(outdoor_c, supply_c)| CurvePoint {
                outdoor_c,
                supply_c,
            })
            .to_vec(),
        shift,
        min: 25.0,
        max: 55.0,
    }
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 1e-9, "{value}, not {expected}");
}

#[test]
fn the_water_is_on_a_straight_line_between_two_points() {
    let curve = curve(0.0);
    for (outdoor, supply) in [(-10.0, 50.0), (-5.0, 45.0), (0.0, 40.0), (5.0, 35.0)] {
        assert_near(curve.supply_at(outdoor), supply);
    }
    // Beyond the first point it stays, and it never gets colder than its limit.
    assert_near(curve.supply_at(-25.0), 50.0);
    assert_near(curve.supply_at(18.0), 25.0);
    assert_near(curve.supply_at(30.0), 25.0);
}

#[test]
fn a_shift_moves_the_whole_curve_within_its_limits() {
    let warmer = curve(8.0);
    assert_near(warmer.supply_at(0.0), 48.0);
    assert_near(warmer.supply_at(-10.0), 55.0);
    assert_near(curve(-8.0).supply_at(0.0), 32.0);
}

#[test]
fn the_drawn_line_has_a_corner_where_a_limit_begins() {
    let line = |shift| {
        let corners = curve(shift).line().into_iter();
        corners
            .map(|it| (it.outdoor_c, it.supply_c))
            .collect::<Vec<_>>()
    };
    let level = [(-10.0, 50.0), (0.0, 40.0), (15.0, 25.0), (20.0, 25.0)];
    assert_eq!(line(0.0), level);
    let warmer = [(-10.0, 55.0), (-5.0, 55.0), (0.0, 50.0), (20.0, 30.0)];
    assert_eq!(line(10.0), warmer);
}

// With devices.

const OUTDOOR: u16 = 0;
const SUPPLY: u16 = 0;
const ROOM: u16 = 0;
const ROOM_SETPOINT: u16 = 0;
const AUTO: u16 = 0;
const SUPPLY_AIR: u16 = 1;

fn control_json() -> Json {
    let hours = json!({ "unit_start": "07:00", "start": "07:00", "end": "19:00" });
    let room = |device: &str, setpoint_c: f64, occupied: bool| {
        json!({
            "name": format!("The {device}"),
            "temperature": format!("{device}/temperature"),
            "setpoint": format!("{device}/setpoint"),
            "setpoint_c": setpoint_c,
            "occupied": occupied,
        })
    };
    json!({
        "format_version": 1,
        "schedule": { "monday": hours, "tuesday": hours },
        "supply_air": {
            "unit_on": "unit/auto",
            "unit_running": "unit/running",
            "supply_air_setpoint": "unit/supply-air-setpoint",
            "min_c": 14, "max_c": 21, "gain": 2, "integral_time_s": 3600, "interval_s": 60,
        },
        "heating_curve": {
            "outdoor_temperature": "weather/outdoor",
            "supply_setpoint": "substation/supply-setpoint",
            "points": [
                { "outdoor_c": -10, "supply_c": 50 },
                { "outdoor_c": 0, "supply_c": 40 },
                { "outdoor_c": 20, "supply_c": 20 },
            ],
            "min_c": 25, "max_c": 55, "interval_s": 600,
        },
        "rooms": {
            "night_setback_k": 2,
            "warm_up_h": 3,
            "rooms": [
                room("office", 21.0, true), room("library", 22.0, true), room("cellar", 15.0, false),
            ],
        },
    })
}

/// A floor with three rooms, and a BMS with a clock that only moves when the test says
/// so.
struct Building {
    weather: TestDevice,
    substation: TestDevice,
    unit: TestDevice,
    /// The office, the library and the cellar.
    rooms: [TestDevice; 3],
    folder: TempDir,
    bms: Bms,
    now: SystemTime,
}

impl Building {
    /// It is −5.0 °C on Monday 2026-01-12 at `hour`, and nothing is read yet.
    fn new(hour: u64) -> Self {
        let weather = TestDevice::start(&[(OUTDOOR, signed(-50))], &[]);
        let substation = TestDevice::start(&[], &[(SUPPLY, 550)]);
        let unit = TestDevice::start(&[(0, 1)], &[(AUTO, 0), (SUPPLY_AIR, 190)]);
        let rooms =
            [210, 220, 150].map(|warm| TestDevice::start(&[(ROOM, warm)], &[(ROOM_SETPOINT, 180)]));
        let room_points = || {
            vec![
                number("temperature", "input", ROOM, 0.1, "°C"),
                number("setpoint", "holding", ROOM_SETPOINT, 0.1, "°C"),
            ]
        };
        let folder = project(
            0.7,
            &[
                (
                    "weather",
                    weather.address,
                    vec![number("outdoor", "input", OUTDOOR, 0.1, "°C")],
                ),
                (
                    "substation",
                    substation.address,
                    vec![number("supply-setpoint", "holding", SUPPLY, 0.1, "°C")],
                ),
                (
                    "unit",
                    unit.address,
                    vec![
                        switch("running", "input", 0),
                        switch("auto", "holding", AUTO),
                        number("supply-air-setpoint", "holding", SUPPLY_AIR, 0.1, "°C"),
                    ],
                ),
                ("office", rooms[0].address, room_points()),
                ("library", rooms[1].address, room_points()),
                ("cellar", rooms[2].address, room_points()),
            ],
        );
        write(folder.path(), "control.json", &control_json());
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_176_000 + hour * 3600);
        let project = Project::load(folder.path()).expect("a project");
        let bms = Bms::new(folder.path(), project, now).expect("a good project");
        Self {
            weather,
            substation,
            unit,
            rooms,
            folder,
            bms,
            now,
        }
    }

    /// Runs for `time`. What was decided last is then written too.
    async fn run(&mut self, time: Duration) {
        self.now += time;
        while self.bms.next() <= self.now {
            let now = self.bms.next();
            self.bms.poll(now, now).await;
        }
    }

    fn command(&mut self, command: Json) -> Result<(), String> {
        let command: Command = serde_json::from_value(command).expect("a command");
        let (answer, mut answered) = oneshot::channel();
        self.bms.answer(Order::Do(Box::new(command), answer));
        let answer = answered.try_recv().expect("an answer");
        answer.map(drop)
    }

    /// What the app is told.
    fn state(&mut self) -> Json {
        let (answer, mut answered) = oneshot::channel();
        self.bms.answer(Order::Look(answer));
        let state = answered.try_recv().expect("an answer");
        serde_json::to_value(state).expect("JSON")
    }

    fn supply(&self) -> u16 {
        self.substation.holding(SUPPLY)
    }

    fn setpoints(&self) -> [u16; 3] {
        [0, 1, 2].map(|it| self.rooms[it].holding(ROOM_SETPOINT))
    }

    fn stored(&self) -> Json {
        let text = fs::read_to_string(self.folder.path().join("control.json"));
        serde_json::from_str(&text.expect("a file")).expect("JSON")
    }
}

fn signed(register: i16) -> u16 {
    register.cast_unsigned()
}

#[tokio::test]
async fn the_heating_water_follows_the_outdoor_temperature() {
    let mut it = Building::new(8);
    it.run(MINUTE).await;
    assert_eq!(it.supply(), 450);

    // It is adjusted every ten minutes, and written only when that changes something.
    it.weather.set_input(OUTDOOR, signed(-80));
    it.substation.asked();
    it.run(5 * MINUTE).await;
    assert_eq!(it.substation.writes(), []);
    it.run(HOUR).await;
    assert_eq!(it.substation.writes(), [(SUPPLY, 480)]);

    // Someone else changes it. That is no reason for the BMS to decide again.
    it.substation.set(SUPPLY, 600);
    it.run(HOUR).await;
    assert_eq!(it.supply(), 600);
}

#[tokio::test]
async fn while_the_weather_station_is_silent_the_last_value_counts_and_there_is_an_alarm() {
    let mut it = Building::new(8);
    it.run(MINUTE).await;
    assert_eq!(it.supply(), 450);
    assert_eq!(it.state()["alarms"], json!([]));

    // It gets milder, but nobody hears of it.
    it.weather.behave(Behaviour::Closes);
    it.weather.set_input(OUTDOOR, 100);
    it.substation.asked();
    it.run(INTERVAL * TRIES).await;
    let state = it.state();
    let alarm = &state["alarms"][0];
    assert_eq!(alarm["id"], "contact/weather");
    assert_eq!(alarm["state"], "active");
    assert_eq!(alarm["priority"], "high");
    it.run(3 * HOUR).await;
    assert_eq!(it.substation.writes(), []);
    let place = json!({ "outdoor_c": -5.0, "supply_c": 45.0 });
    assert_eq!(it.state()["control"]["heating_curve"]["now"], place);

    // A person can still shift the curve, from the last outdoor temperature.
    it.command(json!({ "type": "shift-heating-curve", "shift_k": 4 }))
        .expect("accepted");
    it.run(MINUTE).await;
    assert_eq!(it.supply(), 490);

    it.weather.behave(Behaviour::Answers);
    it.run(11 * MINUTE).await;
    assert_eq!(it.supply(), 340);
    assert_eq!(it.state()["alarms"][0]["state"], "back-to-normal");
}

#[tokio::test]
async fn a_station_that_never_answered_leaves_the_substation_as_it_is() {
    let mut it = Building::new(8);
    it.weather.behave(Behaviour::Closes);
    it.run(HOUR).await;
    assert_eq!(it.substation.writes(), []);
    assert_eq!(it.supply(), 550);
    let state = it.state();
    assert!(state["control"]["heating_curve"].get("now").is_none());
}

#[tokio::test]
async fn a_shift_of_the_curve_counts_at_once_and_is_stored() {
    let mut it = Building::new(8);
    it.run(MINUTE).await;
    it.command(json!({ "type": "shift-heating-curve", "shift_k": 3 }))
        .expect("accepted");
    // It is decided at the next reading, and written at the one after that.
    it.run(2 * INTERVAL).await;
    assert_eq!(it.supply(), 480);

    let mut expected = control_json();
    expected["heating_curve"]["shift_k"] = json!(3.0);
    assert_eq!(it.stored(), expected);
    let state = it.state();
    let curve = &state["control"]["heating_curve"];
    assert_eq!(curve["shift_k"], 3.0);
    let corner = json!({ "outdoor_c": 0.0, "supply_c": 43.0 });
    let line = curve["line"].as_array().expect("a line");
    assert!(line.contains(&corner), "{line:?}");
}

#[tokio::test]
async fn the_rooms_are_colder_at_night_and_warm_before_people_come() {
    let mut it = Building::new(3);
    it.run(MINUTE).await;
    assert_eq!(it.setpoints(), [190, 200, 150]);
    assert_eq!(it.state()["control"]["rooms"]["mode"], "night");
    it.run(HOUR).await;
    assert_eq!(it.setpoints(), [210, 220, 150]);
    assert_eq!(it.state()["control"]["rooms"]["mode"], "warm-up");
    // The radiators do that alone.
    assert_eq!(it.unit.holding(AUTO), 0);
    it.run(3 * HOUR).await;
    assert_eq!(it.state()["control"]["rooms"]["mode"], "day");
    assert_eq!(it.unit.holding(AUTO), 1);
    it.run(12 * HOUR).await;
    assert_eq!(it.setpoints(), [190, 200, 150]);
    assert_eq!(it.unit.holding(AUTO), 0);

    // On Tuesday evening the building closes for the rest of the week.
    it.run(24 * HOUR).await;
    it.run(24 * HOUR).await;
    assert_eq!(it.setpoints(), [190, 200, 150]);
}

#[tokio::test]
async fn every_setpoint_can_be_moved_and_the_night_made_colder() {
    let mut it = Building::new(8);
    it.run(MINUTE).await;
    assert_eq!(it.setpoints(), [210, 220, 150]);
    it.command(json!({ "type": "shift-rooms", "shift_k": -1.5 }))
        .expect("accepted");
    it.run(MINUTE).await;
    assert_eq!(it.setpoints(), [195, 205, 135]);

    it.command(json!({ "type": "set-night-setback", "setback_k": 4 }))
        .expect("accepted");
    it.run(12 * HOUR).await;
    assert_eq!(it.setpoints(), [155, 165, 135]);

    let mut expected = control_json();
    expected["rooms"]["shift_k"] = json!(-1.5);
    expected["rooms"]["night_setback_k"] = json!(4.0);
    assert_eq!(it.stored(), expected);
}

#[tokio::test]
async fn a_setpoint_changed_at_the_room_unit_stays_until_the_evening() {
    let mut it = Building::new(8);
    it.run(MINUTE).await;
    it.rooms[0].set(ROOM_SETPOINT, 235);
    it.run(9 * HOUR).await;
    assert_eq!(it.setpoints(), [235, 220, 150]);
    it.run(3 * HOUR).await;
    assert_eq!(it.setpoints(), [190, 200, 150]);
}

#[tokio::test]
async fn what_the_devices_cannot_take_is_refused_and_changes_nothing() {
    let mut it = Building::new(8);
    it.run(MINUTE).await;
    for (command, reason) in [
        (json!({ "type": "shift-rooms", "shift_k": 90 }), "takes -50"),
        (
            json!({ "type": "set-night-setback", "setback_k": -1 }),
            "night_setback_k: must not be less than 0",
        ),
        (
            json!({ "type": "set-setpoint", "point": "office/setpoint", "value": 20 }),
            "the BMS adjusts this one itself",
        ),
        (
            json!({ "type": "set-setpoint", "point": "substation/supply-setpoint", "value": 50 }),
            "the BMS adjusts this one itself",
        ),
    ] {
        let refused = it.command(command).expect_err(reason);
        assert!(refused.contains(reason), "{refused}");
    }
    assert_eq!(it.stored(), control_json());
    it.run(MINUTE).await;
    assert_eq!(it.setpoints(), [210, 220, 150]);
}

#[tokio::test]
async fn the_supply_air_cools_the_room_that_is_most_too_warm() {
    let mut it = Building::new(8);
    // Its first decision still sees the setpoints that the room units had before.
    it.run(2 * MINUTE).await;
    assert_eq!(it.unit.holding(SUPPLY_AIR), 210);
    // The office is cold, which is for its radiators. The library is 1 K too warm. The
    // cellar is far too warm, but nobody works there.
    it.rooms[0].set_input(ROOM, 190);
    it.rooms[1].set_input(ROOM, 230);
    it.rooms[2].set_input(ROOM, 250);
    it.run(3 * MINUTE).await;
    let supply_air = it.unit.holding(SUPPLY_AIR);
    assert!((185..=190).contains(&supply_air), "{supply_air}");

    // When every room is cold, the air does not cool them more. It does not heat either.
    it.rooms[1].set_input(ROOM, 190);
    it.run(HOUR).await;
    assert_eq!(it.unit.holding(SUPPLY_AIR), 210);
}

// The settings.

#[tokio::test]
async fn settings_with_a_mistake_say_where_it_is() {
    let it = Building::new(8);
    let project = Project::load(it.folder.path()).expect("a project");
    for (place, value, expected) in [
        (
            "/heating_curve/outdoor_temperature",
            json!("weather/sun"),
            "heating_curve.outdoor_temperature: weather/sun: there is no such point",
        ),
        (
            "/heating_curve/supply_setpoint",
            json!("weather/outdoor"),
            "only be read",
        ),
        ("/heating_curve/points", json!([]), "at least one"),
        (
            "/heating_curve/points/1/outdoor_c",
            json!(-10),
            "each must be milder",
        ),
        ("/heating_curve/points/1/supply_c", json!(51), "not warmer"),
        ("/heating_curve/min_c", json!(56), "is more than max_c"),
        ("/heating_curve/max_c", json!(101), "takes -50 to 100"),
        ("/heating_curve/interval_s", json!(0), "interval_s: "),
        ("/rooms/warm_up_h", json!(-1), "rooms.warm_up_h: "),
        ("/rooms/rooms", json!([]), "one that is occupied"),
        (
            "/rooms/rooms/1/setpoint",
            json!("office/setpoint"),
            "The library: another room has office/setpoint too",
        ),
        ("/rooms/rooms/0/setpoint_c", json!(120), "not 120"),
        (
            "/rooms/rooms/0/cooling_setpoint_c",
            json!(23),
            "only work together",
        ),
        ("/supply_air/warmer_by_k", json!(-1), "warmer_by_k: "),
        (
            "/supply_air/room_setpoint",
            json!("office/setpoint"),
            "it follows the rooms",
        ),
        ("/rooms", Json::Null, "or there must be rooms"),
    ] {
        let mut settings = control_json();
        let (part, name) = place.rsplit_once('/').expect("a place");
        match settings.pointer_mut(part).expect("a part") {
            Json::Array(list) => list[name.parse::<usize>().expect("a number")] = value,
            part => part[name] = value,
        }
        write(it.folder.path(), "control.json", &settings);
        let problem = ControlFile::new(it.folder.path()).changed(&project);
        let problem = problem.expect("a change").expect_err(expected);
        assert!(problem.text.contains(expected), "{problem}");
    }
}

/// Every holding register that the BMS writes.
fn registers(it: &Building) -> Vec<u16> {
    let rooms = it.rooms.iter().map(|room| room.holding(ROOM_SETPOINT));
    let others = [
        it.substation.holding(SUPPLY),
        it.unit.holding(AUTO),
        it.unit.holding(SUPPLY_AIR),
    ];
    rooms.chain(others).collect()
}

fn set_registers(it: &Building, registers: &[u16]) {
    for (room, &register) in it.rooms.iter().zip(registers) {
        room.set(ROOM_SETPOINT, register);
    }
    it.substation.set(SUPPLY, registers[3]);
    it.unit.set(AUTO, registers[4]);
    it.unit.set(SUPPLY_AIR, registers[5]);
}

/// Someone has switched off the unit and wants it warmer in the office. In the film view, a shot
/// then goes on until night, when the BMS decides otherwise, and the building goes back.
#[tokio::test]
async fn a_building_that_goes_back_keeps_what_people_had_set() {
    let mut it = Building::new(16);
    it.run(HOUR).await;
    assert_eq!(it.unit.holding(AUTO), 1);
    it.unit.set(AUTO, 0);
    it.rooms[0].set(ROOM_SETPOINT, 230);
    it.run(MINUTE).await;
    let (before, back) = (registers(&it), it.now);
    assert_eq!(before[..5], [230, 220, 150, 450, 0]);

    // As the film view does before each shot, also when a decision is still to be written.
    for shot in [2 * HOUR, 3 * HOUR + INTERVAL, 30 * HOUR] {
        it.run(shot).await;
        assert_ne!(registers(&it)[0], 230, "it is night, or another day");
        set_registers(&it, &before);
        it.now = back;
        it.bms.poll(back, back).await;
        it.run(10 * MINUTE).await;
        // It still adjusts the supply air, but nothing that it had left alone.
        assert_eq!(registers(&it)[..5], before[..5]);
        set_registers(&it, &before);
        it.now = back;
        it.bms.poll(back, back).await;
    }

    // It goes on as on any other day: at night, the unit stops and the rooms get colder.
    it.run(3 * HOUR).await;
    assert_eq!(registers(&it)[..3], [190, 200, 150]);
    assert_eq!(it.unit.holding(AUTO), 0);
}
