//! How the BMS sets the pressure in the ducts by the dampers of the rooms: first the
//! calculation alone, then with small Modbus devices that are made for it.

mod common;

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use bsim_bms::config::{ControlFile, Project};
use bsim_bms::control::duct_pressure::{DuctPressure, Steps};
use bsim_bms::run::Bms;
use common::{Behaviour, INTERVAL, TRIES, TestDevice, number, project, switch, write};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);

const STEPS: Steps = Steps {
    min: 20.0,
    max: 50.0,
    step: 2.0,
    more_above: 90.0,
    less_below: 80.0,
    interval: MINUTE,
};

fn at(time: Duration) -> SystemTime {
    SystemTime::UNIX_EPOCH + time
}

/// The pressure after so many minutes in which the most open damper stays where it is.
fn after(minutes: u32, open: f64, start: f64) -> f64 {
    let mut pressure = DuctPressure::default();
    let mut setpoint = start;
    for minute in 0..=minutes {
        let adjusted = pressure.adjust(at(minute * MINUTE), open, setpoint, &STEPS);
        setpoint = adjusted.unwrap_or(setpoint);
    }
    setpoint
}

// The calculation.

#[test]
fn the_pressure_goes_down_while_no_damper_is_wide_open_and_up_when_one_is() {
    assert_eq!(after(3, 60.0, 40.0), 34.0);
    assert_eq!(after(3, 95.0, 40.0), 46.0);
    // In between, the pressure is right.
    for open in [80.0, 85.0, 90.0] {
        assert_eq!(after(60, open, 40.0), 40.0);
    }
}

#[test]
fn the_pressure_stays_within_its_limits() {
    assert_eq!(after(60, 10.0, 40.0), STEPS.min);
    assert_eq!(after(60, 100.0, 40.0), STEPS.max);
    // Someone else may have set it to anything.
    assert_eq!(after(1, 85.0, 300.0), STEPS.max);
}

#[test]
fn the_dampers_have_time_to_answer_before_the_next_step() {
    let mut pressure = DuctPressure::default();
    let mut adjust = |seconds| {
        let now = at(Duration::from_secs(seconds));
        pressure.adjust(now, 60.0, 40.0, &STEPS)
    };
    assert_eq!(adjust(1000), None, "the unit has only just started");
    assert_eq!(adjust(1059), None);
    assert_eq!(adjust(1060), Some(38.0));
    assert_eq!(adjust(1119), None);
    assert_eq!(adjust(1120), Some(38.0));
    // The clock was set back.
    assert_eq!(adjust(0), Some(38.0));
    assert_eq!(adjust(59), None);
}

// With devices.

const RUNNING: u16 = 0;
const AUTO: u16 = 0;
const SUPPLY_AIR: u16 = 1;
const PRESSURE: u16 = 2;
const CURTAIN: u16 = 3;
const POSITION: u16 = 0;
const IN_USE: u16 = 0;
const ROOM: u16 = 1;
const ROOM_SETPOINT: u16 = 1;

fn control_json() -> Json {
    json!({
        "format_version": 1,
        "schedule": { "monday": { "unit_start": "07:00", "start": "08:00", "end": "19:00" } },
        "supply_air": {
            "room_temperature": "office/temperature",
            "room_setpoint": "office/setpoint",
            "unit_on": "unit/auto",
            "unit_running": "unit/running",
            "supply_air_setpoint": "unit/supply-air-setpoint",
            "min_c": 14, "max_c": 21, "gain": 2, "integral_time_s": 3600, "interval_s": 60,
        },
        "duct_pressure": {
            "setpoint": "unit/duct-pressure-setpoint",
            "dampers": [
                { "position": "office/damper", "in_use": "office/in-use" },
                { "position": "library/damper", "in_use": "library/in-use" },
            ],
            "min_pa": 20, "max_pa": 50, "step_pa": 2,
            "more_above_percent": 90, "less_below_percent": 80, "interval_s": 60,
        },
        "on_when_open": ["unit/curtain"],
    })
}

/// A unit with two rooms, and a BMS with a clock that only moves when the test says so.
struct Building {
    unit: TestDevice,
    /// The office and the library.
    rooms: [TestDevice; 2],
    folder: TempDir,
    bms: Bms,
    now: SystemTime,
}

impl Building {
    /// On Monday 2026-01-12 at `hour`. Both dampers are half open.
    fn new(hour: u64) -> Self {
        let unit = TestDevice::start(
            &[(RUNNING, 1)],
            &[(AUTO, 0), (SUPPLY_AIR, 190), (PRESSURE, 400), (CURTAIN, 0)],
        );
        let rooms = [(); 2].map(|()| {
            TestDevice::start(
                &[(POSITION, 500), (ROOM, 210)],
                &[(IN_USE, 0), (ROOM_SETPOINT, 210)],
            )
        });
        let room_points = || {
            vec![
                number("damper", "input", POSITION, 0.1, "%"),
                number("temperature", "input", ROOM, 0.1, "°C"),
                switch("in-use", "holding", IN_USE),
                number("setpoint", "holding", ROOM_SETPOINT, 0.1, "°C"),
            ]
        };
        let folder = project(
            0.7,
            &[
                (
                    "unit",
                    unit.address,
                    vec![
                        switch("running", "input", RUNNING),
                        switch("auto", "holding", AUTO),
                        number("supply-air-setpoint", "holding", SUPPLY_AIR, 0.1, "°C"),
                        number("duct-pressure-setpoint", "holding", PRESSURE, 0.1, "Pa"),
                        switch("curtain", "holding", CURTAIN),
                    ],
                ),
                ("office", rooms[0].address, room_points()),
                ("library", rooms[1].address, room_points()),
            ],
        );
        write(folder.path(), "control.json", &control_json());
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_176_000 + hour * 3600);
        let project = Project::load(folder.path()).expect("a project");
        let bms = Bms::new(folder.path(), project, now).expect("a good project");
        Self {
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

    fn pressure(&self) -> u16 {
        self.unit.holding(PRESSURE)
    }

    fn in_use(&self) -> [u16; 2] {
        [0, 1].map(|it| self.rooms[it].holding(IN_USE))
    }
}

#[tokio::test]
async fn the_room_that_needs_most_decides_the_pressure() {
    let mut it = Building::new(9);
    it.run(30 * MINUTE).await;
    assert_eq!(it.pressure(), 200);
    // One wide open damper is enough.
    it.rooms[1].set_input(POSITION, 960);
    it.run(5 * MINUTE).await;
    let pressure = it.pressure();
    assert!((280..=300).contains(&pressure), "{pressure}");
    it.rooms[1].set_input(POSITION, 850);
    it.run(2 * MINUTE).await;
    let found = it.pressure();
    it.run(30 * MINUTE).await;
    assert_eq!(it.pressure(), found);
}

#[tokio::test]
async fn a_silent_damper_gets_all_the_pressure_there_is() {
    let mut it = Building::new(9);
    it.run(10 * MINUTE).await;
    assert!(it.pressure() < 400);
    it.rooms[0].behave(Behaviour::Closes);
    it.run(INTERVAL * TRIES + 30 * MINUTE).await;
    assert_eq!(it.pressure(), 500);
}

#[tokio::test]
async fn the_dampers_are_in_use_while_the_unit_runs_for_people() {
    let mut it = Building::new(6);
    it.run(30 * MINUTE).await;
    assert_eq!(it.in_use(), [0, 0]);
    assert_eq!(it.pressure(), 400, "the unit is stopped");
    // It blows fresh air into the rooms before the people come.
    it.run(40 * MINUTE).await;
    assert_eq!(it.in_use(), [1, 1]);
    it.run(12 * 60 * MINUTE).await;
    assert_eq!(it.in_use(), [0, 0]);
}

/// Such as the air curtain at the entrance of a store.
#[tokio::test]
async fn what_runs_in_the_opening_hours_goes_on_and_off_with_the_unit() {
    let mut it = Building::new(6);
    it.run(30 * MINUTE).await;
    assert_eq!(it.unit.holding(CURTAIN), 0);
    it.run(40 * MINUTE).await;
    assert_eq!(it.unit.holding(CURTAIN), 1);
    it.run(12 * 60 * MINUTE).await;
    assert_eq!(it.unit.holding(CURTAIN), 0);
}

#[tokio::test]
async fn a_unit_that_protects_itself_leaves_the_pressure_as_it_is() {
    let mut it = Building::new(9);
    it.unit.set_input(RUNNING, 0);
    it.run(30 * MINUTE).await;
    assert_eq!(it.pressure(), 400);
}

#[test]
fn a_mistake_in_the_file_is_found_at_once() {
    let it = Building::new(9);
    let folder = it.folder.path();
    for (name, value, expected) in [
        (
            "min_pa",
            json!(60),
            "duct_pressure.min_pa: is more than max_pa",
        ),
        (
            "max_pa",
            json!(5000),
            "duct_pressure.max_pa: the unit takes",
        ),
        (
            "step_pa",
            json!(0),
            "duct_pressure.step_pa: must be more than 0",
        ),
        (
            "less_below_percent",
            json!(90),
            "duct_pressure.less_below_percent: must be less than",
        ),
        ("dampers", json!([]), "duct_pressure.dampers: there must be"),
        (
            "dampers",
            json!([{ "position": "office/damper", "in_use": "office/setpoint" }]),
            "duct_pressure.dampers.in_use: ",
        ),
        (
            "setpoint",
            json!("unit/pressure"),
            "duct_pressure.setpoint: ",
        ),
    ] {
        let problem = problem_with(folder, name, &value);
        assert!(problem.starts_with(expected), "{name}: {problem}");
    }
}

/// What is wrong when this setting has this value.
fn problem_with(folder: &Path, name: &str, value: &Json) -> String {
    let mut control = control_json();
    control["duct_pressure"][name] = value.clone();
    let file = folder.join("control.json");
    fs::write(file, control.to_string()).expect("a file");
    let project = Project::load(folder).expect("a project");
    let settings = ControlFile::new(folder).changed(&project);
    settings.expect("new settings").expect_err("a mistake").text
}
