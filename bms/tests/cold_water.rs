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
    let unit = TestDevice::start(&[(0, 210), (1, 0)], &[(0, 0), (1, 190), (2, 210)]);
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
                    switch("auto", "holding", 0),
                    number("supply-air-setpoint", "holding", 1, 0.1, "°C"),
                    number("room-setpoint", "holding", 2, 0.1, "°C"),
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
}
