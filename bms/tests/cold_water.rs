//! How the BMS sets the temperature of the cold water, with small Modbus devices that are
//! made for it.

mod common;

use std::time::{Duration, SystemTime};

use bsim_bms::config::{ControlFile, Project};
use bsim_bms::run::Bms;
use common::{TestDevice, number, project, switch, write};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);

const SETPOINT: u16 = 0;
/// Of the dew point, in the device with the room.
const DEW_POINT: u16 = 2;
const COOLING_SETPOINT: u16 = 3;
/// Where the room unit takes how cold the water is.
const TOLD: u16 = 4;

fn control_json(setpoint_c: f64) -> Json {
    json!({
        "format_version": 1,
        "schedule": {},
        "supply_air": {
            "room_temperature": "unit/room",
            "room_setpoint": "unit/room-setpoint",
            "unit_on": "unit/auto",
            "unit_running": "unit/running",
            "supply_air_setpoint": "unit/supply-air-setpoint",
            "min_c": 14, "max_c": 21, "gain": 2, "integral_time_s": 3600, "interval_s": 60,
        },
        "cold_water": { "setpoint": "chiller/cold-water-setpoint", "setpoint_c": setpoint_c },
    })
}

/// A chiller that begins with 10.0 °C, and the unit that every BMS runs.
fn plant() -> (TestDevice, TestDevice, TempDir) {
    let chiller = TestDevice::start(&[], &[(SETPOINT, 100)]);
    let unit = TestDevice::start(
        &[(0, 210), (1, 0), (2, 100)],
        &[(0, 0), (1, 190), (2, 210), (3, 250), (4, 100)],
    );
    let mut setpoint = number("cold-water-setpoint", "holding", SETPOINT, 0.1, "°C");
    setpoint["min"] = json!(5);
    setpoint["max"] = json!(20);
    let folder = project(
        0.7,
        &[
            ("chiller", chiller.address, vec![setpoint]),
            (
                "unit",
                unit.address,
                vec![
                    number("room", "input", 0, 0.1, "°C"),
                    switch("running", "input", 1),
                    number("dew-point", "input", DEW_POINT, 0.1, "°C"),
                    switch("auto", "holding", 0),
                    number("supply-air-setpoint", "holding", 1, 0.1, "°C"),
                    number("room-setpoint", "holding", 2, 0.1, "°C"),
                    number("cooling-setpoint", "holding", COOLING_SETPOINT, 0.1, "°C"),
                    number("cold-water", "holding", TOLD, 0.1, "°C"),
                ],
            ),
        ],
    );
    (chiller, unit, folder)
}

async fn run(bms: &mut Bms, time: Duration) {
    let end = bms.next() + time;
    while bms.next() <= end {
        let now = bms.next();
        bms.poll(now, now).await;
    }
}

#[tokio::test]
async fn it_writes_the_cold_water_setpoint_once_and_again_when_it_is_changed() {
    let (chiller, _unit, folder) = plant();
    write(folder.path(), "control.json", &control_json(14.5));
    let project = Project::load(folder.path()).expect("a project");
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_176_000);
    let mut bms = Bms::new(folder.path(), project, now).expect("a good project");
    run(&mut bms, MINUTE).await;
    assert_eq!(chiller.writes(), [(SETPOINT, 145)]);

    // Someone else changes it. That is no reason for the BMS to decide again.
    chiller.set(SETPOINT, 120);
    chiller.asked();
    run(&mut bms, 10 * MINUTE).await;
    assert_eq!(chiller.holding(SETPOINT), 120);

    write(folder.path(), "control.json", &control_json(16.0));
    run(&mut bms, MINUTE).await;
    assert_eq!(chiller.holding(SETPOINT), 160);
}

#[tokio::test]
async fn the_water_is_warmer_than_the_dew_point_of_the_rooms() {
    let (chiller, unit, folder) = plant();
    let mut control = control_json(14.5);
    control["cold_water"]["dew_points"] = json!(["unit/dew-point"]);
    control["cold_water"]["above_dew_point_k"] = json!(1);
    control["cold_water"]["max_c"] = json!(18);
    control["cold_water"]["tell"] = json!(["unit/cold-water"]);
    write(folder.path(), "control.json", &control);
    let project = Project::load(folder.path()).expect("a project");
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_176_000);
    let mut bms = Bms::new(folder.path(), project, now).expect("a good project");
    run(&mut bms, MINUTE).await;
    // At a dew point of 10 °C, the water can be as cold as it should be.
    assert_eq!(chiller.holding(SETPOINT), 145);
    for (dew_point, expected) in [(152, 165), (150, 165), (250, 180), (100, 145)] {
        unit.set_input(DEW_POINT, dew_point);
        run(&mut bms, MINUTE).await;
        assert_eq!(chiller.holding(SETPOINT), expected, "at {dew_point}");
        assert_eq!(unit.holding(TOLD), expected, "at {dew_point}");
    }
}

#[tokio::test]
async fn a_room_gets_the_setpoint_of_its_cooling() {
    let (_chiller, unit, folder) = plant();
    let mut control = control_json(14.5);
    let supply_air = control["supply_air"].as_object_mut().expect("an object");
    supply_air.remove("room_temperature");
    supply_air.remove("room_setpoint");
    control["rooms"] = json!({ "night_setback_k": 2, "rooms": [{
        "name": "The room",
        "temperature": "unit/room",
        "setpoint": "unit/room-setpoint",
        "setpoint_c": 21,
        "cooling_setpoint": "unit/cooling-setpoint",
        "cooling_setpoint_c": 23,
    }] });
    write(folder.path(), "control.json", &control);
    let project = Project::load(folder.path()).expect("a project");
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_176_000);
    let mut bms = Bms::new(folder.path(), project, now).expect("a good project");
    run(&mut bms, MINUTE).await;
    // Nobody is there, so the room may be colder. It may not be warmer.
    assert_eq!(unit.holding(2), 190);
    assert_eq!(unit.holding(COOLING_SETPOINT), 230);

    control["rooms"]["rooms"][0]["cooling_setpoint_c"] = json!(21);
    write(folder.path(), "control.json", &control);
    let project = Project::load(folder.path()).expect("a project");
    let problem = ControlFile::new(folder.path()).changed(&project);
    let problem = problem.expect("settings").expect_err("a problem");
    let expected = "it cannot be cooled to 21 and heated to 21";
    assert!(problem.text.contains(expected), "{problem}");
}

#[test]
fn a_setpoint_that_the_chiller_does_not_take_is_refused() {
    let (_chiller, _unit, folder) = plant();
    let problem = |control: Json| {
        write(folder.path(), "control.json", &control);
        let project = Project::load(folder.path()).expect("a project");
        let control = ControlFile::new(folder.path()).changed(&project);
        control.expect("settings").expect_err("a problem")
    };
    let message = problem(control_json(25.0));
    let expected = "cold_water.setpoint_c: the unit takes 5 to 20, not 25";
    assert!(message.text.contains(expected), "{message}");
    let mut control = control_json(14.5);
    control["cold_water"]["setpoint"] = json!("chiller/water");
    let message = problem(control);
    assert!(message.text.contains("cold_water.setpoint: "), "{message}");
    for (field, value, expected) in [
        (
            "dew_points",
            json!(["unit/humidity"]),
            "cold_water.dew_points: ",
        ),
        ("tell", json!(["unit/room"]), "cold_water.tell: "),
        ("max_c", json!(18), "only work together"),
        ("max_c", json!(14), "cold_water.max_c: "),
        (
            "above_dew_point_k",
            json!(-1),
            "cold_water.above_dew_point_k: ",
        ),
    ] {
        let mut control = control_json(14.5);
        control["cold_water"][field] = value;
        let message = problem(control);
        assert!(message.text.contains(expected), "{message}");
    }
}
