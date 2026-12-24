//! Recording a run, the CSV file of a batch run, and the energy balance.

mod common;

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, Moment, STEP, Simulated};
use bsim_core::equipment::library;
use bsim_core::model::Id;
use bsim_core::model::file::load;
use bsim_core::model::values::{Value, ValueSpec};
use bsim_core::physics::balance::{Balance, Balanced, HeatReport, Side, TOLERANCE};
use bsim_core::points::{Kind, PointSpec, Points, Sensor};
use bsim_core::random::Random;
use bsim_core::recorder::{Channel, Interval, NotRecordable, Recorder, Version};
use bsim_core::simulation::Simulation;
use chrono::{NaiveDate, NaiveDateTime};
use common::assert_balance;
use tempfile::TempDir;

const ONE_ROOM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room");
const HOUR: Duration = Duration::from_secs(3600);

fn monday() -> NaiveDateTime {
    let date = NaiveDate::from_ymd_opt(2026, 1, 12).expect("a valid date");
    date.and_hms_opt(0, 0, 0).expect("a valid time")
}

// The recorder.

/// A device whose air gets 1 °C warmer in each step. Its sensor shows 0.5 °C too
/// much.
struct Warming(Points);

impl Warming {
    fn new() -> Self {
        let id = |text: &str| Id::try_from(text.to_owned()).expect("a valid id");
        let sensor = Sensor {
            offset: 0.5,
            ..Sensor::default()
        };
        let mut points = Points::default();
        for (value, kind, first) in [
            (
                ValueSpec::number("air", "°C", -50.0, 50.0),
                Kind::Sensor(sensor),
                Value::Number(0.0),
            ),
            (
                ValueSpec::number("setpoint", "°C", 5.0, 35.0),
                Kind::Setpoint,
                Value::Number(21.0),
            ),
            (
                ValueSpec::switch("alarm"),
                Kind::Status,
                Value::Switch(false),
            ),
        ] {
            points.add(id("unit-1"), PointSpec::new(value, kind), first);
        }
        Self(points)
    }
}

impl Simulated for Warming {
    type Command = ();

    fn apply(&mut self, _: Moment, _: u64, (): ()) {}

    fn step(&mut self, now: Moment, random: &mut Random) {
        let air = "unit-1/air".parse().expect("a point");
        let warmer = (now.step() + 1) as f64;
        self.0.set_true(&air, Value::Number(warmer));
        self.0.measure(random);
    }
}

fn channels(texts: &[&str]) -> Vec<Channel> {
    let channels = texts.iter().map(|it| it.parse());
    channels.collect::<Result<_, _>>().expect("valid channels")
}

fn seconds(seconds: f64) -> Interval {
    Interval::from_seconds(seconds).expect("a valid interval")
}

/// Runs [`Warming`] for some steps, and offers every one of them to a recorder.
fn record(chosen: &[&str], interval: Interval, steps: u64) -> Recorder {
    let mut clock = Clock::new(Warming::new(), monday(), 1);
    let points = &clock.simulated().0;
    let mut recorder = Recorder::new(points, channels(chosen), interval).expect("known points");
    let control = clock.control();
    control.set_mode(Mode::Batch);
    for step in 0..=steps {
        clock.run_until(step);
        let now = control.status().now;
        recorder.record(now, &clock.simulated().0);
        // The same moment again changes nothing.
        recorder.record(now, &clock.simulated().0);
    }
    recorder
}

#[test]
fn it_samples_the_chosen_values_at_the_chosen_interval() {
    let recorder = record(&["unit-1/air", "unit-1/air:measured"], seconds(1.5), 7);

    let steps: Vec<_> = recorder.times().iter().map(|it| it.step()).collect();
    assert_eq!(steps, [0, 3, 6]);
    let numbers = |numbers: [f64; 3]| numbers.map(|it| Some(Value::Number(it))).to_vec();
    let columns: Vec<_> = recorder.columns().map(|(_, it)| it.to_vec()).collect();
    assert_eq!(
        columns,
        [numbers([0.0, 3.0, 6.0]), numbers([0.5, 3.5, 6.5])]
    );
}

#[test]
fn the_csv_has_a_time_column_and_one_column_per_value_with_its_unit() {
    let chosen = [
        "unit-1/alarm",
        "unit-1/air:measured",
        "unit-1/air",
        "unit-1/setpoint",
    ];
    let mut csv = Vec::new();
    let recorder = record(&chosen, seconds(0.5), 2);
    recorder.write_csv(&mut csv).expect("memory is writable");
    let expected = "\
time,unit-1/alarm,unit-1/air:measured [°C],unit-1/air [°C],unit-1/setpoint [°C]
2026-01-12T00:00:00,false,0.5,0,21
2026-01-12T00:00:00.500,false,1.5,1,21
2026-01-12T00:00:01,false,2.5,2,21
";
    assert_eq!(String::from_utf8(csv).expect("text"), expected);
}

#[test]
fn only_values_that_exist_can_be_recorded() {
    let points = Warming::new().0;
    let problem = |text: &str| {
        let recorder = Recorder::new(&points, channels(&[text]), seconds(1.0));
        recorder.expect_err("there is no such value")
    };
    let id = |text: &str| text.parse().expect("a point");
    assert_eq!(
        problem("unit-2/air"),
        NotRecordable::UnknownPoint(id("unit-2/air"))
    );
    assert_eq!(
        problem("unit-1/air:commanded"),
        NotRecordable::NoSuchVersion(id("unit-1/air"), Version::Commanded)
    );
    for text in ["air", "unit-1/", "Unit/air", "unit-1/air:felt"] {
        assert!(text.parse::<Channel>().is_err(), "{text}");
    }
}

#[test]
fn an_interval_is_one_or_more_whole_steps() {
    assert_eq!(seconds(0.5).steps(), 1);
    assert_eq!(seconds(3600.0).steps(), 7200);
    for wrong in [0.0, 0.3, 0.75, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(Interval::from_seconds(wrong), None, "{wrong}");
    }
}

// Batch runs from the command line.

fn run_one_room(options: &[&str], out: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(["run", ONE_ROOM, "--batch", "--days", "1"])
        .args(options)
        .arg("--out")
        .arg(out)
        .output()
        .expect("bsim-core should start")
}

#[test]
fn a_batch_run_of_one_day_writes_the_chosen_points() {
    let folder = TempDir::new().expect("a temporary folder");
    let out = folder.path().join("run.csv");
    let options = ["--record", "outdoor/temperature", "--interval", "600"];
    let output = run_one_room(&options, &out);
    assert!(output.status.success(), "{output:?}");

    let text = fs::read_to_string(&out).expect("the file should be written");
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 1 + 24 * 6 + 1);
    assert_eq!(lines[0], "time,outdoor/temperature [°C]");
    assert_eq!(lines[1], "2026-01-12T00:00:00,-10");
    assert_eq!(lines[2], "2026-01-12T00:10:00,-10");
    assert_eq!(lines[145], "2026-01-13T00:00:00,-10");
}

#[test]
fn a_batch_run_refuses_wrong_options_and_writes_nothing() {
    let folder = TempDir::new().expect("a temporary folder");
    let out = folder.path().join("run.csv");
    for (options, message) in [
        (
            ["--record", "outdoor/wind"],
            "there is no point outdoor/wind",
        ),
        (["--record", "outdoor"], "\"outdoor\" is not a point"),
        (["--interval", "0.7"], "must be a multiple of 0.5 seconds"),
    ] {
        let output = run_one_room(&options, &out);
        assert!(!output.status.success(), "{output:?}");
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains(message), "{text}");
        assert!(!out.exists());
    }
}

// The energy balance.

/// Two tanks of water in a row. A heater of 1 kW warms the first, which warms the
/// second, which warms the air outside. Each tank keeps `keeps` of the heat that
/// it gets, and gives the next one `gives` of the heat that it says.
struct Tanks {
    temperatures: [f64; 2],
    keeps: [f64; 2],
    gives: f64,
    /// Into the first, from the first to the second, and out of the second, in W.
    flows: [f64; 3],
}

impl Tanks {
    /// J/K, about 100 l of water.
    const CAPACITY: f64 = 420_000.0;
    /// W/K.
    const CONDUCTANCE: f64 = 50.0;

    fn start(keeps: [f64; 2], gives: f64) -> Clock<Self> {
        let tanks = Self {
            temperatures: [40.0, 30.0],
            keeps,
            gives,
            flows: [0.0; 3],
        };
        Clock::new(tanks, monday(), 1)
    }
}

impl Simulated for Tanks {
    type Command = ();

    fn apply(&mut self, _: Moment, _: u64, (): ()) {}

    fn step(&mut self, _: Moment, _: &mut Random) {
        let [first, second] = self.temperatures;
        let [heater, between, out] = [
            1000.0,
            Self::CONDUCTANCE * (first - second),
            Self::CONDUCTANCE * second,
        ];
        self.flows = [heater, between, out];
        let warm = |watts: f64| watts * STEP.as_secs_f64() / Self::CAPACITY;
        self.temperatures[0] += warm(heater * self.keeps[0] - between);
        self.temperatures[1] += warm(between * self.gives * self.keeps[1] - out);
    }
}

impl Balanced for Tanks {
    fn heat_reports(&self) -> Vec<HeatReport> {
        let [heater, between, out] = self.flows;
        let [first, second] = self.temperatures.map(|it| it * Self::CAPACITY);
        vec![
            HeatReport::new("first-tank", first)
                .heat_in(Side::Outside, heater)
                .heat_out(Side::Part, between),
            // The same as a flow in from the first and a flow out.
            HeatReport::new("second-tank", second)
                .heat_out(Side::Part, -between * self.gives)
                .heat_out(Side::Outside, out),
        ]
    }
}

/// What the helper says about tanks that do not add up.
fn complaint(mut clock: Clock<Tanks>) -> String {
    let result = catch_unwind(AssertUnwindSafe(|| assert_balance(&mut clock, HOUR)));
    let panic = result.expect_err("the heat should not add up");
    *panic.downcast::<String>().expect("a message")
}

#[test]
fn the_balance_accepts_parts_that_conserve_energy() {
    assert_balance(&mut Tanks::start([1.0, 1.0], 1.0), HOUR);
}

#[test]
fn the_balance_names_the_part_that_loses_one_percent() {
    let first = complaint(Tanks::start([0.99, 1.0], 1.0));
    assert!(first.contains("first-tank: 3600.000 kJ in"), "{first}");
    assert!(first.contains("36.000 kJ (1.00%) went missing"), "{first}");
    assert!(!first.contains("second-tank"), "{first}");

    let second = complaint(Tanks::start([1.0, 0.99], 1.0));
    assert!(second.contains("second-tank: "), "{second}");
    assert!(!second.contains("first-tank"), "{second}");
}

#[test]
fn the_balance_finds_heat_that_comes_from_nowhere() {
    let text = complaint(Tanks::start([1.01, 1.0], 1.0));
    assert!(
        text.contains("36.000 kJ (1.00%) came from nowhere"),
        "{text}"
    );
}

#[test]
fn the_balance_finds_heat_that_is_lost_between_two_parts() {
    let text = complaint(Tanks::start([1.0, 1.0], 0.9));
    assert!(text.contains("the whole building: "), "{text}");
    assert!(!text.contains("tank"), "{text}");
}

/// One part that only stores heat, and says so without flows.
struct Store(f64);

impl Balanced for Store {
    fn heat_reports(&self) -> Vec<HeatReport> {
        vec![HeatReport::new("store", self.0)]
    }
}

#[test]
fn the_balance_overlooks_rounding_but_not_a_number_that_is_none() {
    let after = |stored: f64| {
        let mut balance = Balance::default();
        balance.record(&Store(1e8));
        balance.record(&Store(stored));
        balance.check(TOLERANCE)
    };
    assert_eq!(after(1e8 + 1e-6), Ok(()));
    assert!(after(1e8 + 1.0).is_err());
    assert!(after(f64::NAN).is_err());
}

/// As a building starts, with its unit in Auto.
#[test]
fn one_room_keeps_its_energy_balance() {
    let building = load(Path::new(ONE_ROOM), &library()).expect("one-room should be valid");
    assert_balance(&mut Simulation::start(building), HOUR);
}

#[test]
fn a_batch_run_reports_the_heat_and_the_temperature_of_each_hour() {
    let folder = TempDir::new().expect("a temporary folder");
    let file = folder.path().join("report.json");
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(["run", ONE_ROOM, "--batch", "--days", "1", "--report"])
        .arg(&file)
        .output()
        .expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");

    let text = fs::read_to_string(&file).expect("the file should be written");
    let report: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(report["steps"], 172_800);
    assert_eq!(report["to"], "2026-01-13T00:00:00");
    let energy = |field: &str| report["energy"][field].as_f64().expect("a number");
    assert_eq!(report["energy"]["wrong"], serde_json::json!([]));
    assert!(energy("in_kwh") > 10.0);
    let missing = energy("in_kwh") - energy("out_kwh") - energy("stored_kwh");
    assert!((missing - energy("missing_kwh")).abs() < 1e-6, "{missing}");

    let rooms = report["rooms"].as_array().expect("a list");
    assert_eq!(rooms.len(), 1);
    assert_eq!(rooms[0]["id"], "room-1");
    let hours = rooms[0]["hours"].as_array().expect("a list");
    assert_eq!(hours.len(), 24);
    assert_eq!(hours[0]["from"], "2026-01-12T00:00:00");
    assert_eq!(hours[23]["from"], "2026-01-12T23:00:00");
    for hour in hours {
        let mean = hour["mean_c"].as_f64().expect("a number");
        assert!((20.0..22.0).contains(&mean), "{hour}");
    }
}
