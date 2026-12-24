//! How the BMS adjusts the supply air: first the calculation alone, then with
//! small Modbus devices that are made for it.

mod common;

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use bsim_bms::config::{ControlFile, ControlSettings, Limits, Project};
use bsim_bms::control::Control;
use bsim_bms::control::supply_air::SupplyAir;
use bsim_bms::modbus_client::Poller;
use bsim_bms::schedule::Period;
use common::{Behaviour, INTERVAL, TRIES, TestDevice, number, project, switch};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const LIMITS: Limits = Limits {
    min: 16.0,
    max: 35.0,
    gain: 2.0,
    integral_time: HOUR,
    interval: MINUTE,
};

fn at(time: Duration) -> SystemTime {
    SystemTime::UNIX_EPOCH + time
}

/// Adjusts once a minute for `time` while the room stays `missing` K too cold, and
/// returns the last setpoint.
fn adjust_for(supply_air: &mut SupplyAir, now: &mut Duration, time: Duration, missing: f64) -> f64 {
    let end = *now + time;
    let mut setpoint = None;
    while *now < end {
        // The unit has 24 °C from the start.
        setpoint = supply_air.adjust(at(*now), missing, 24.0, &LIMITS);
        *now += MINUTE;
    }
    setpoint.expect("a setpoint every minute")
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 0.05, "{value}, not {expected}");
}

// The calculation.

#[test]
fn a_cold_room_gets_warmer_air_and_a_warm_room_colder_air() {
    for (missing, expected) in [(0.0, 24.0), (1.0, 26.0), (-1.5, 21.0)] {
        let mut supply_air = SupplyAir::default();
        supply_air.stopped(Some(24.0));
        let setpoint = supply_air.adjust(at(HOUR), missing, 24.0, &LIMITS);
        assert_near(setpoint.expect("a setpoint"), expected);
    }
}

#[test]
fn while_the_room_stays_cold_the_air_gets_warmer_and_warmer() {
    let mut supply_air = SupplyAir::default();
    supply_air.stopped(Some(24.0));
    let mut now = Duration::ZERO;
    let first = adjust_for(&mut supply_air, &mut now, MINUTE, 0.5);
    assert_near(first, 25.0);
    // As much again in the integral time.
    let later = adjust_for(&mut supply_air, &mut now, HOUR, 0.5);
    assert_near(later, 26.0);
    // What was added stays when the room is as it should be.
    let done = adjust_for(&mut supply_air, &mut now, HOUR, 0.0);
    assert_near(done, 25.0);
}

#[test]
fn the_air_stays_within_its_limits_and_comes_back_at_once() {
    for (missing, limit) in [(9.0, LIMITS.max), (-9.0, LIMITS.min)] {
        let mut supply_air = SupplyAir::default();
        supply_air.stopped(Some(24.0));
        let mut now = Duration::ZERO;
        let setpoint = adjust_for(&mut supply_air, &mut now, 10 * HOUR, missing);
        assert_near(setpoint, limit);
        // Ten hours at the limit have not been added up.
        let setpoint = adjust_for(&mut supply_air, &mut now, MINUTE, 0.0);
        assert_near(setpoint, 24.0);
    }
}

#[test]
fn a_bms_that_starts_while_the_unit_runs_goes_on_from_its_setpoint() {
    let mut supply_air = SupplyAir::default();
    let setpoint = supply_air.adjust(at(HOUR), 1.0, 28.0, &LIMITS);
    assert_near(setpoint.expect("a setpoint"), 28.0);
}

#[test]
fn the_air_is_adjusted_only_once_in_each_interval() {
    let mut supply_air = SupplyAir::default();
    let mut adjust = |time| supply_air.adjust(at(time), 0.0, 24.0, &LIMITS);
    assert!(adjust(HOUR).is_some());
    assert_eq!(adjust(HOUR + MINUTE / 2), None);
    assert!(adjust(HOUR + MINUTE).is_some());
    // The clock was set back.
    assert!(adjust(Duration::ZERO).is_some());
    assert_eq!(adjust(MINUTE / 2), None);
}

#[test]
fn time_without_a_known_room_does_not_count() {
    let mut supply_air = SupplyAir::default();
    supply_air.stopped(Some(24.0));
    let mut now = Duration::ZERO;
    adjust_for(&mut supply_air, &mut now, MINUTE, 0.5);
    supply_air.blind();
    now += 10 * HOUR;
    assert_near(adjust_for(&mut supply_air, &mut now, MINUTE, 0.5), 25.0);
}

// With devices.

const AUTO: u16 = 0;
const SUPPLY_AIR: u16 = 1;
const ROOM_SETPOINT: u16 = 0;

fn control_json() -> Json {
    json!({
        "format_version": 1,
        "schedule": {},
        "supply_air": {
            "room_temperature": "room/temperature",
            "room_setpoint": "room/setpoint",
            "unit_on": "unit/auto",
            "unit_running": "unit/running",
            "supply_air_setpoint": "unit/supply-air-setpoint",
            "min_c": 16, "max_c": 35, "gain": 2, "integral_time_s": 3600, "interval_s": 60,
        },
    })
}

/// A room and a unit, and the BMS with a clock that only moves when the test says
/// so.
struct Building {
    room: TestDevice,
    unit: TestDevice,
    folder: TempDir,
    project: Project,
    settings: ControlSettings,
    poller: Poller,
    control: Control,
    now: SystemTime,
}

impl Building {
    /// The unit runs with a setpoint of 24.0 °C, and the room should be 21.0 °C.
    fn new(room: u16) -> Self {
        let room = TestDevice::start(&[(0, room)], &[(ROOM_SETPOINT, 210)]);
        let unit = TestDevice::start(&[(0, 1)], &[(AUTO, 1), (SUPPLY_AIR, 240)]);
        let room_points = vec![
            number("temperature", "input", 0, 0.1, "°C"),
            number("setpoint", "holding", ROOM_SETPOINT, 0.1, "°C"),
        ];
        let unit_points = vec![
            switch("running", "input", 0),
            switch("auto", "holding", AUTO),
            number("supply-air-setpoint", "holding", SUPPLY_AIR, 0.1, "°C"),
        ];
        let folder = project(
            0.7,
            &[
                ("room", room.address, room_points),
                ("unit", unit.address, unit_points),
            ],
        );
        let file = folder.path().join("control.json");
        fs::write(file, control_json().to_string()).expect("a file");
        let project = Project::load(folder.path()).expect("a project");
        let settings = ControlFile::new(folder.path()).changed(&project);
        let settings = settings.expect("new settings").expect("good settings");
        let now = SystemTime::UNIX_EPOCH;
        Self {
            room,
            unit,
            poller: Poller::new(&project, now),
            folder,
            project,
            settings,
            control: Control::default(),
            now,
        }
    }

    /// As `bsim-bms run` does it: it reads, writes and then decides.
    async fn run(&mut self, period: Period, time: Duration) {
        let end = self.now + time;
        while self.poller.next() < end {
            self.now = self.poller.next();
            self.poller.poll(self.now).await;
            let points = self.poller.points_mut();
            self.control.run(&self.settings, self.now, period, points);
        }
        self.now = end;
    }

    /// What the unit was given since the last time.
    fn setpoints(&self) -> Vec<u16> {
        let writes = self.unit.writes().into_iter();
        let setpoints = writes.filter(|&(address, _)| address == SUPPLY_AIR);
        setpoints.map(|(_, register)| register).collect()
    }
}

#[tokio::test]
async fn a_setpoint_is_written_only_when_the_decision_changes() {
    let mut it = Building::new(210);
    it.run(Period::Open, HOUR).await;
    // The first decision, and then the same one 59 times.
    assert_eq!(it.unit.writes(), [(AUTO, 1), (SUPPLY_AIR, 240)]);

    // Someone else changes it. That is no reason for the BMS to decide again.
    it.unit.set(SUPPLY_AIR, 300);
    it.run(Period::Open, HOUR).await;
    assert_eq!(it.unit.writes(), []);
    assert_eq!(it.unit.holding(SUPPLY_AIR), 300);

    // The room gets colder. The setpoint jumps, and creeps on from there. Every
    // write is another value than the one before it.
    it.room.set_input(0, 205);
    it.run(Period::Open, HOUR).await;
    let setpoints = it.setpoints();
    assert_eq!(setpoints[0], 250);
    assert!(setpoints.is_sorted_by(|a, b| a < b), "{setpoints:?}");
    let last = setpoints.last().expect("a setpoint");
    assert!((259..=260).contains(last), "{setpoints:?}");
    // It was adjusted 60 times, by 1 K in all, in steps of 0.1 K.
    assert!(setpoints.len() <= 11, "{setpoints:?}");
}

#[tokio::test]
async fn the_room_follows_the_setpoint_of_its_room_unit() {
    let mut it = Building::new(210);
    it.run(Period::Open, MINUTE).await;
    it.room.set(ROOM_SETPOINT, 220);
    it.run(Period::Open, 2 * MINUTE).await;
    assert!(it.unit.holding(SUPPLY_AIR) >= 260);
    assert_eq!(it.room.writes(), []);
}

#[tokio::test]
async fn the_schedule_starts_and_stops_the_unit() {
    let mut it = Building::new(200);
    it.run(Period::Closed, HOUR).await;
    // The unit is still said to run, but its supply air is left alone.
    assert_eq!(it.unit.writes(), [(AUTO, 0)]);
    it.run(Period::WarmUp, MINUTE).await;
    assert_eq!(it.unit.writes(), [(AUTO, 1), (SUPPLY_AIR, 260)]);
    it.run(Period::Open, MINUTE / 2).await;
    assert_eq!(it.unit.writes(), []);
}

#[tokio::test]
async fn a_unit_that_does_not_run_keeps_its_setpoint() {
    let mut it = Building::new(200);
    // Its own protection has stopped it.
    it.unit.set_input(0, 0);
    it.run(Period::Open, HOUR).await;
    assert_eq!(it.unit.writes(), [(AUTO, 1)]);
}

#[tokio::test]
async fn while_the_room_unit_is_silent_the_setpoint_stays() {
    let mut it = Building::new(200);
    it.run(Period::Open, MINUTE).await;
    it.room.behave(Behaviour::Closes);
    it.run(Period::Open, INTERVAL * TRIES).await;
    it.unit.writes();
    it.run(Period::Open, HOUR / 2).await;
    assert_eq!(it.unit.writes(), []);

    it.room.behave(Behaviour::Answers);
    it.run(Period::Open, HOUR / 2).await;
    let setpoints = it.setpoints();
    assert!(setpoints.is_sorted(), "{setpoints:?}");
    assert!(setpoints[0] <= 242, "the silent time counts: {setpoints:?}");
}

// The settings.

#[test]
fn the_settings_of_one_room_are_valid() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room/bms");
    let project = Project::load(&folder).expect("a project");
    let settings = ControlFile::new(&folder).changed(&project);
    let settings = settings.expect("new settings").expect("good settings");
    assert_eq!(settings.supply_air.limits, LIMITS);
    let hours = |day: u64, hour: u64| {
        // 2026-01-12, a Monday.
        let time = 1_768_176_000 + (day * 24 + hour) * 3600;
        settings.schedule.at(at(Duration::from_secs(time)))
    };
    for day in 0..7 {
        let is_weekday = day < 5;
        for hour in 0..24 {
            let is_open = hours(day, hour) == Period::Open;
            assert_eq!(is_open, is_weekday && (7..19).contains(&hour));
        }
        assert_eq!(hours(day, 6) == Period::WarmUp, is_weekday);
    }
}

#[tokio::test]
async fn a_change_of_the_settings_is_found_once() {
    let it = Building::new(210);
    let path = it.folder.path().join("control.json");
    let mut file = ControlFile::new(it.folder.path());
    assert_eq!(file.changed(&it.project), Some(Ok(it.settings.clone())));
    assert_eq!(file.changed(&it.project), None);

    let mut new = control_json();
    new["supply_air"]["max_c"] = json!(30);
    fs::write(&path, new.to_string()).expect("a file");
    let settings = file.changed(&it.project).expect("a change");
    assert_eq!(settings.expect("good settings").supply_air.limits.max, 30.0);
    assert_eq!(file.changed(&it.project), None);

    fs::write(&path, "{").expect("a file");
    let problem = file.changed(&it.project).expect("a change");
    assert!(
        problem
            .expect_err("half a file")
            .file
            .ends_with("control.json")
    );
    assert_eq!(file.changed(&it.project), None);
}

#[tokio::test]
async fn settings_with_a_mistake_say_where_it_is() {
    let it = Building::new(210);
    for (place, value, expected) in [
        ("/format_version", json!(2), "format_version: "),
        ("/schedule", json!({ "moonday": null }), "moonday"),
        ("/supply_air/unit_on", json!("auto"), "supply_air.unit_on: "),
        ("/supply_air/unit_on", json!("unit/on"), "no such point"),
        ("/supply_air/unit_on", json!("unit/running"), "only be read"),
        (
            "/supply_air/unit_on",
            json!("room/setpoint"),
            "must be a switch",
        ),
        (
            "/supply_air/room_setpoint",
            json!("unit/auto"),
            "must be a number",
        ),
        ("/supply_air/min_c", json!(36), "is more than max_c"),
        ("/supply_air/max_c", json!(101), "takes -50 to 100"),
        ("/supply_air/gain", json!(0), "supply_air.gain: "),
        ("/supply_air/integral_time_s", json!(0), "integral_time_s: "),
        ("/supply_air/interval_s", json!(-1), "interval_s: "),
    ] {
        let mut settings = control_json();
        *settings.pointer_mut(place).expect("a setting") = value;
        let file = it.folder.path().join("control.json");
        fs::write(file, settings.to_string()).expect("a file");
        let problem = ControlFile::new(it.folder.path()).changed(&it.project);
        let problem = problem.expect("a change").expect_err(expected);
        assert!(problem.text.contains(expected), "{problem}");
    }
}
