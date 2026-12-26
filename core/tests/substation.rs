//! The district heating substation: its heat exchanger on its own, and the whole
//! substation in `buildings/district-heating`.

mod common;

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::connection::{Connection, End, Medium};
use bsim_core::model::values::{Quantity, Value};
use bsim_core::model::{Building, Id, Problem, file};
use bsim_core::physics::balance::{Balance, Balanced, HeatReport, TOLERANCE};
use bsim_core::physics::heat_source::{ImpossibleCurve, SupplyCurve};
use bsim_core::physics::media::{WATER_DENSITY, WATER_HEAT_CAPACITY, Water};
use bsim_core::physics::plate_exchanger::{
    ImpossiblePlateExchanger, PlateExchanger, PlateExchangerSize,
};
use bsim_core::points::{PointId, Sender, Values};
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{Place, Servers, Table};
use bsim_core::simulation::{Command, Request, Simulation};
use common::{assert_balance, assert_balance_within};
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio_modbus::ExceptionCode;
use tokio_modbus::client::sync::{Reader, Writer, tcp};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// What the building asks for, in °C.
const SETPOINT: f64 = 55.0;

#[track_caller]
fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    let off = (actual - expected).abs();
    assert!(
        off <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

// The heat exchanger on its own.

/// As in the building.
const SIZE: PlateExchangerSize = PlateExchangerSize {
    power: 40_000.0,
    primary_in: 100.0,
    primary_out: 48.0,
    secondary_in: 45.0,
    secondary_out: 55.0,
    primary_water: 1.0,
    secondary_water: 1.0,
    metal_mass: 7.0,
};

fn exchanger(temperature: f64) -> PlateExchanger {
    PlateExchanger::new(SIZE, temperature).expect("a possible heat exchanger")
}

fn water(flow: f64, temperature: f64) -> Water {
    Water { flow, temperature }
}

/// The waters that leave after ten minutes.
fn settled(size: PlateExchangerSize, primary: Water, secondary: Water) -> (Water, Water) {
    let mut exchanger = PlateExchanger::new(size, 20.0).expect("a possible heat exchanger");
    for _ in 0..steps_in(10 * MINUTE) {
        exchanger.step(primary, secondary);
    }
    exchanger.step(primary, secondary)
}

#[test]
fn it_gives_the_power_and_the_temperatures_that_it_is_built_for() {
    // Radiators at 60/40 °C in a new building, and a network at its break point.
    let others = [(100.0, 43.0, 40.0, 60.0), (65.0, 48.0, 45.0, 55.0)];
    let others =
        others.map(
            |(primary_in, primary_out, secondary_in, secondary_out)| PlateExchangerSize {
                primary_in,
                primary_out,
                secondary_in,
                secondary_out,
                ..SIZE
            },
        );
    for size in others.into_iter().chain([SIZE]) {
        let (primary, secondary) = settled(
            size,
            water(size.primary_flow(), size.primary_in),
            water(size.secondary_flow(), size.secondary_in),
        );
        assert_close(primary.temperature, size.primary_out, 0.01);
        assert_close(secondary.temperature, size.secondary_out, 0.01);
    }
}

#[test]
fn it_follows_the_equation_for_counterflow_at_other_flows() {
    let design_1 = SIZE.primary_flow() * WATER_HEAT_CAPACITY;
    let design_2 = SIZE.secondary_flow() * WATER_HEAT_CAPACITY;
    // The conductance at the temperatures it is built for, from their logarithmic
    // mean difference.
    let (warm_end, cold_end) = (100.0 - 55.0, 48.0 - 45.0_f64);
    let mean = (warm_end - cold_end) / (warm_end / cold_end).ln();
    let design = SIZE.power / mean;
    // How the resistance is shared: the same channels on both sides.
    let ratio = (design_1 / design_2).powf(0.7);
    for (share_1, share_2) in [(1.0, 1.0), (0.5, 0.5), (0.3, 1.0), (1.0, 0.5), (2.0, 1.0)] {
        let resistance = resistance_at(share_1) / (design * (1.0 + ratio))
            + resistance_at(share_2) / (design * (1.0 + 1.0 / ratio));
        let (flow_1, flow_2) = (design_1 * share_1, design_2 * share_2);
        let (least, most) = (flow_1.min(flow_2), flow_1.max(flow_2));
        let transfer = 1.0 / resistance / least;
        let left = (-transfer * (1.0 - least / most)).exp();
        let efficiency = (1.0 - left) / (1.0 - least / most * left);
        let by_hand = efficiency * least * (90.0 - 40.0);

        let primary = water(SIZE.primary_flow() * share_1, 90.0);
        let secondary = water(SIZE.secondary_flow() * share_2, 40.0);
        let (_, out) = settled(SIZE, primary, secondary);
        let given = out.heat() - secondary.heat();
        assert_close(given / by_hand, 1.0, 0.01);
    }
}

/// How much larger the resistance of one side is at this share of its flow.
fn resistance_at(share: f64) -> f64 {
    share.powf(-0.7)
}

#[test]
fn district_heat_is_building_heat_plus_what_is_stored() {
    let mut exchanger = exchanger(20.0);
    let first = exchanger.stored();
    let (mut given, mut taken) = (0.0, 0.0);
    let seconds = STEP.as_secs_f64();
    for step in 0..steps_in(2 * HOUR) {
        let time = step as f64 * seconds;
        // Both flows and both temperatures move all the time. The district side is
        // shut in every fourth quarter of an hour, and the pump stops once.
        let is_shut = (step / steps_in(15 * MINUTE)) % 4 == 3;
        let has_stopped = (6000.0..6600.0).contains(&time);
        let flow_1 = if is_shut {
            0.0
        } else {
            0.18 + 0.12 * (time / 97.0).sin()
        };
        let flow_2 = if has_stopped {
            0.0
        } else {
            0.9 + 0.4 * (time / 61.0).sin()
        };
        let primary = water(flow_1, 85.0 + 15.0 * (time / 700.0).sin());
        let secondary = water(flow_2, 42.0 + 6.0 * (time / 310.0).sin());
        let (primary_out, secondary_out) = exchanger.step(primary, secondary);
        given += (primary.heat() - primary_out.heat()) * seconds;
        taken += (secondary_out.heat() - secondary.heat()) * seconds;

        // At every moment, and not only in the end.
        let stored = exchanger.stored() - first;
        assert!(
            (given - taken - stored).abs() <= 0.005 * given.abs().max(1.0),
            "{given} J given, {taken} J taken and {stored} J stored after {time} s"
        );
    }
    // It is about real heat: more than 20 kW on average.
    assert!(given > 20_000.0 * 7200.0, "{given}");
}

#[test]
fn it_reacts_with_a_delay() {
    let mut exchanger = exchanger(45.0);
    let mut after = |seconds: u32| {
        let mut out = 0.0;
        for _ in 0..steps_in(seconds * SECOND) {
            let primary = water(SIZE.primary_flow(), 100.0);
            let secondary = water(SIZE.secondary_flow(), 45.0);
            out = exchanger.step(primary, secondary).1.temperature;
        }
        out
    };
    // The primary water needs five seconds to pass, and the metal has to warm up.
    let (soon, later) = (after(1), after(9));
    assert!(soon < 50.0, "{soon}");
    assert!(later > 54.5, "{later}");
}

/// A heat exchanger whose water stands still.
struct Still(PlateExchanger);

impl Balanced for Still {
    fn heat_reports(&self) -> Vec<HeatReport> {
        vec![self.0.heat_report("heat exchanger")]
    }
}

#[test]
fn a_larger_one_keeps_the_temperatures_and_brings_heat() {
    let mut still = Still(exchanger(60.0));
    let mut balance = Balance::default();
    balance.record(&still);
    let before = still.0.stored();
    let larger = PlateExchangerSize {
        power: 60_000.0,
        metal_mass: 14.0,
        ..SIZE
    };
    let mut larger = PlateExchanger::new(larger, 20.0).expect("a possible heat exchanger");
    larger.replace(&still.0);
    still.0 = larger;
    // 7 kg more steel of 60 °C.
    assert_close(still.0.stored() - before, 7.0 * 500.0 * 60.0, 1.0);
    let (primary, secondary) = still.0.step(water(0.0, 60.0), water(0.0, 60.0));
    assert_close(primary.temperature, 60.0, 1e-9);
    assert_close(secondary.temperature, 60.0, 1e-9);
    balance.record(&still);
    assert_eq!(balance.check(TOLERANCE), Ok(()));
}

#[test]
fn still_waters_reach_the_same_temperature() {
    let mut exchanger = exchanger(20.0);
    for _ in 0..steps_in(MINUTE) {
        exchanger.step(water(0.2, 90.0), water(0.9, 40.0));
    }
    let stored = exchanger.stored();
    for _ in 0..steps_in(HOUR) {
        exchanger.step(water(0.0, 90.0), water(0.0, 40.0));
    }
    // Nothing is lost while they stand still.
    assert_close(exchanger.stored() / stored, 1.0, 1e-9);
    let (primary, secondary) = exchanger.step(water(1e-6, 90.0), water(1e-6, 40.0));
    let near_the_end = (primary.temperature - secondary.temperature).abs();
    assert!(near_the_end < 30.0, "{near_the_end}");
}

#[test]
fn a_heat_exchanger_that_cannot_be_is_refused() {
    let wrong = [
        // Colder than what it is to heat.
        PlateExchangerSize {
            primary_in: 54.0,
            ..SIZE
        },
        PlateExchangerSize {
            primary_out: 45.0,
            ..SIZE
        },
        PlateExchangerSize { power: 0.0, ..SIZE },
        PlateExchangerSize {
            metal_mass: f64::NAN,
            ..SIZE
        },
    ];
    for size in wrong {
        let refused = PlateExchanger::new(size, 20.0).err();
        assert_eq!(refused, Some(ImpossiblePlateExchanger), "{size:?}");
    }
}

#[test]
fn district_heating_is_hottest_in_the_coldest_weather() {
    let curve = SupplyCurve {
        highest: 100.0,
        coldest_outdoor: -13.3,
        lowest: 65.0,
        mildest_outdoor: 15.0,
    };
    assert_eq!(curve.check(), Ok(()));
    for (outdoor, supply) in [
        (-30.0, 100.0),
        (-13.3, 100.0),
        (0.85, 82.5),
        (15.0, 65.0),
        (30.0, 65.0),
    ] {
        assert_close(curve.at(outdoor), supply, 1e-9);
    }
    let turned = SupplyCurve {
        mildest_outdoor: -20.0,
        ..curve
    };
    assert_eq!(turned.check(), Err(ImpossibleCurve));
}

// The substation in its building.

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/district-heating")
}

fn building() -> Building {
    file::load(&folder(), &library()).expect("the building should be valid")
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn number(value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{other:?} is not a number"),
    }
}

/// The building at work. Points of the substation are named without
/// `substation-1/`.
struct Run {
    clock: Clock<Simulation>,
}

/// Something that a test does to the building.
type Change = fn(&mut Run);

impl Run {
    /// At −10 °C outdoors, with everything standing still.
    fn new() -> Self {
        let clock = Simulation::start(building());
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    /// When it has been warm for a while.
    fn warm() -> Self {
        let mut run = Self::new();
        run.run(HOUR);
        run
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// Looks after each second of `time`, with the number of seconds.
    fn watch(&mut self, time: Duration, mut look: impl FnMut(&Self, u64)) {
        for second in 1..=time.as_secs() {
            self.run(SECOND);
            look(self, second);
        }
    }

    fn change(&mut self, command: Command) {
        let text = format!("{command:?}");
        let answer = Box::new(move |outcome: Result<(), _>| {
            outcome.unwrap_or_else(|refused| panic!("{text}: {refused}"));
        });
        self.clock.control().send(Request::Change(command, answer));
        self.run(STEP);
    }

    fn write(&mut self, id: &str, value: f64) {
        self.change(Command::Write {
            who: Sender::You,
            point: point(id),
            value: Value::Number(value),
        });
    }

    fn set_hand(&mut self, id: &str, percent: f64) {
        self.change(Command::SetHand {
            point: point(id),
            value: Value::Number(percent),
        });
    }

    fn set_outdoor(&mut self, temperature: f64) {
        self.change(Command::ChangePhysically {
            point: point("outdoor/temperature"),
            value: Value::Number(temperature),
        });
    }

    fn set_district_valve(&mut self, is_open: bool) {
        self.change(Command::ChangePhysically {
            point: point("substation-1/district-valve"),
            value: Value::Switch(is_open),
        });
    }

    fn values(&self, name: &str) -> Values {
        let points = self.clock.simulated().points();
        let values = points.values(&point(&format!("substation-1/{name}")));
        values.unwrap_or_else(|| panic!("there is no {name}"))
    }

    fn truth(&self, name: &str) -> f64 {
        number(self.values(name).true_value)
    }

    fn measured(&self, name: &str) -> f64 {
        number(self.values(name).measured)
    }

    /// The heat that the district water really leaves behind, in W.
    fn true_heat(&self) -> f64 {
        let cooled = self.truth("district-supply") - self.truth("district-return");
        let flow = self.truth("district-flow") / 1000.0 * WATER_DENSITY;
        flow * WATER_HEAT_CAPACITY * cooled
    }
}

#[test]
fn heat_adds_up_in_the_whole_building_while_everything_changes() {
    // Each water is counted from 0 °C, so ten times more heat passes than what goes
    // from one side to the other. A tenth of the normal tolerance is then the
    // normal one for that.
    let mut run = Run::new();
    assert_balance_within(&mut run.clock, 4 * HOUR, 0.0005);
    run.set_outdoor(3.0);
    assert_balance_within(&mut run.clock, 2 * HOUR, 0.0005);
    run.set_district_valve(false);
    assert_balance_within(&mut run.clock, 2 * HOUR, 0.0005);
    run.set_district_valve(true);
    run.write("substation-1/pump-speed-setpoint", 0.0);
    assert_balance_within(&mut run.clock, HOUR, 0.0005);
}

#[test]
fn the_controller_holds_the_supply_temperature_after_a_load_step() {
    let mut run = Run::warm();
    assert_close(run.truth("building-supply"), SETPOINT, 1.0);
    let full = run.true_heat();

    // Less air, more air, milder and colder weather.
    let steps: [(&str, Change); 4] = [
        ("60% air", |run| run.write("ahu-1/fan-speed-setpoint", 60.0)),
        ("100% air", |run| {
            run.write("ahu-1/fan-speed-setpoint", 100.0);
        }),
        ("2 °C", |run| run.set_outdoor(2.0)),
        ("−13 °C", |run| run.set_outdoor(-13.0)),
    ];
    let mut loads = vec![full];
    for (name, step) in steps {
        step(&mut run);
        let mut largest: f64 = 0.0;
        let (mut low, mut high) = (f64::MAX, f64::MIN);
        run.watch(HOUR, |run, second| {
            let supply = run.truth("building-supply");
            let off = (supply - SETPOINT).abs();
            largest = largest.max(off);
            // It is back within ±1 °C in five minutes, and stays there.
            if second > 300 {
                assert!(off <= 1.0, "{name}: {supply} °C after {second} s");
            }
            // Nothing swings on: in the last half hour it is almost still.
            if second > 1800 {
                low = low.min(supply);
                high = high.max(supply);
            }
        });
        // On the way there, too, no radiator would notice.
        assert!(largest < 3.0, "{name}: {largest} K off");
        assert!(high - low < 0.4, "{name}: from {low} to {high} °C");
        loads.push(run.true_heat());
    }
    // They were steps of the load: each changed it by a quarter or more.
    for pair in loads.windows(2) {
        let change = (pair[1] - pair[0]).abs() / full;
        assert!(change > 0.25, "{loads:?}");
    }
}

#[test]
fn it_follows_the_network_from_65_to_100_degrees() {
    let mut run = Run::warm();
    for (outdoor, district) in [(-13.3, 100.0), (15.0, 65.0)] {
        run.set_outdoor(outdoor);
        run.run(HOUR);
        // The pipe from the street loses a little.
        let supply = run.truth("district-supply");
        assert!((district - 2.0..=district).contains(&supply), "{supply}");
        assert_close(run.truth("building-supply"), SETPOINT, 1.0);
    }
}

#[test]
fn it_uses_what_the_guideline_allows() {
    let mut run = Run::warm();
    run.set_outdoor(-13.3);
    run.run(HOUR);
    // F:101, section 5.4.1: district water leaves at most 3 °C warmer than what
    // comes back from the building.
    let above = run.truth("district-return") - run.truth("building-return");
    assert!((0.0..=3.0).contains(&above), "{above}");
}

/// The largest error that class 2 permits, as a share: Directive 2014/32/EU, annex
/// VI (MI-004), sections 3 and 7. `flow` is in l/s and `difference` in K.
fn permitted_error(flow: f64, difference: f64) -> f64 {
    // 1.5 m³/h, as in the equipment file.
    let permanent = 1.5 / 3.6;
    let least_difference = 3.0;
    let of_flow = (2.0 + 0.02 * permanent / flow).min(5.0);
    let of_sensors = 0.5 + 3.0 * least_difference / difference;
    let of_calculator = 0.5 + least_difference / difference;
    (of_flow + of_sensors + of_calculator) / 100.0
}

#[test]
fn the_heat_meter_counts_the_true_heat_within_its_class() {
    let mut run = Run::warm();
    let first = run.measured("energy");
    let (mut true_heat, mut permitted) = (0.0, 0.0);
    let changes: [Change; 6] = [
        |_| (),
        |run| run.write("ahu-1/fan-speed-setpoint", 60.0),
        // Not colder, or the frost protection stops the load when the valve is shut.
        |run| run.set_outdoor(5.0),
        |run| run.write("ahu-1/fan-speed-setpoint", 100.0),
        |run| run.set_district_valve(false),
        |run| run.set_district_valve(true),
    ];
    let seconds = STEP.as_secs_f64();
    let mut count = |run: &Run| {
        let heat = run.true_heat() * seconds;
        true_heat += heat;
        if heat > 0.0 {
            let difference = run.truth("district-supply") - run.truth("district-return");
            permitted += heat * permitted_error(run.truth("district-flow"), difference);
        }
    };
    for change in changes {
        change(&mut run);
        count(&run);
        for _ in 0..steps_in(2 * HOUR) {
            run.run(STEP);
            count(&run);
        }
    }
    let counted = (run.measured("energy") - first) * 3.6e9;
    let error = counted - true_heat;
    assert!(
        error.abs() <= permitted,
        "{counted} J counted, {true_heat} J given, {permitted} J permitted"
    );
    // About 200 kWh, and a class that asks for something.
    assert!(true_heat > 100.0 * 3.6e6, "{true_heat}");
    assert!(permitted < 0.05 * true_heat, "{permitted} of {true_heat}");
    // It measures, and does not know the truth.
    assert!(error.abs() > 1e-5 * true_heat, "{error}");
    // What it shows now is right too.
    let heat = run.measured("heat") * 1000.0;
    assert_close(heat / run.true_heat(), 1.0, 0.05);
}

#[test]
fn the_heat_meter_counts_nothing_when_the_valve_is_shut() {
    let mut run = Run::warm();
    run.set_district_valve(false);
    run.run(MINUTE);
    let first = run.measured("energy");
    assert!(first > 0.0);
    run.run(HOUR);
    assert_eq!(run.measured("heat"), 0.0);
    assert_eq!(run.measured("energy"), first);
}

/// With the wheel stopped, the coil valve open and full air flow, the coil takes
/// heat in proportion to how much warmer the water is than the air.
///
/// By hand, the time constant is the heat capacity of the building side, divided by
/// what the coil takes for each degree:
///
/// - The water: 2 · 30 m of 50 mm pipe hold 117 kg and 2 · 30 m of 25 mm pipe 29 kg.
///   With 10 l in the coil and 1 l in the heat exchanger it is 157 kg, or 657 kJ/K.
///   40 kg of copper adds 15 kJ/K, and the heat exchanger 8 kJ/K: 680 kJ/K.
/// - The coil is built to give 40 kW with 0 °C air and water of 50 °C on average:
///   800 W/K. The insulated pipes lose about 25 W/K.
///
/// That is 680 000 / 825 = 824 s, or about 14 minutes. The water goes round in more
/// than two minutes, so a real curve has steps and is a little later. The test allows
/// 15%.
#[test]
fn a_shut_valve_cools_the_building_side_gradually() {
    const TIME_CONSTANT: f64 = 824.0;
    // The air, warmed by the fan and the pump by almost a degree.
    const END: f64 = 10.9;
    let mut run = Run::new();
    run.set_outdoor(10.0);
    run.set_hand("ahu-1/wheel", 0.0);
    run.set_hand("ahu-1/heating-valve", 100.0);
    // The coil takes more than normal, so the water is a little colder than asked.
    run.run(2 * HOUR);
    assert!(run.truth("building-supply") > 50.0);

    // What comes back from the building shows how warm its water is. The heat
    // exchanger itself is empty of heat within a minute.
    run.set_district_valve(false);
    let mut minutes = vec![run.truth("building-return")];
    let first = minutes[0] - END;
    let mut reached = [None; 2];
    run.watch(90 * MINUTE, |run, second| {
        let now = run.truth("building-return");
        if second % 60 == 0 {
            minutes.push(now);
        }
        // After one and two time constants, 37% and 14% are left.
        for (reached, times) in reached.iter_mut().zip([1.0_f64, 2.0]) {
            if reached.is_none() && now - END < first * (-times).exp() {
                *reached = Some(second as f64 / times);
            }
        }
    });
    for reached in reached {
        assert_close(reached.expect("it cools") / TIME_CONSTANT, 1.0, 0.15);
    }
    // It never jumps, and never warms up again.
    for pair in minutes.windows(2) {
        let fall = pair[0] - pair[1];
        assert!((-0.1..5.0).contains(&fall), "{minutes:?}");
    }
    assert_close(minutes[90], END, 0.2);
}

#[test]
fn it_warms_up_again_when_the_valve_opens() {
    let mut run = Run::warm();
    // Not colder, or the frost protection of the air handling unit stops the load.
    run.set_outdoor(5.0);
    run.set_district_valve(false);
    run.run(HOUR);
    assert!(run.truth("building-supply") < 25.0);
    // The controller has asked for all it can get.
    assert_eq!(run.truth("control-valve"), 100.0);
    run.set_district_valve(true);
    run.run(30 * MINUTE);
    run.watch(30 * MINUTE, |run, _| {
        assert_close(run.truth("building-supply"), SETPOINT, 1.0);
    });
}

#[test]
fn the_control_valve_shuts_when_the_pump_stops() {
    let mut run = Run::warm();
    // By the network, and by a hand on the pump itself.
    let stops: [(Change, Change); 2] = [
        (
            |run| run.write("substation-1/pump-speed-setpoint", 0.0),
            |run| run.write("substation-1/pump-speed-setpoint", 100.0),
        ),
        (
            |run| run.set_hand("substation-1/pump", 0.0),
            |run| {
                run.change(Command::SetAuto {
                    point: point("substation-1/pump"),
                });
            },
        ),
    ];
    for (stop, start) in stops {
        stop(&mut run);
        run.run(2 * MINUTE);
        assert_eq!(run.truth("control-valve"), 0.0);
        assert_eq!(run.truth("district-flow"), 0.0);
        start(&mut run);
        run.run(HOUR);
        assert_close(run.truth("building-supply"), SETPOINT, 1.0);
    }
}

#[test]
fn resizing_it_keeps_its_temperatures() {
    let mut run = Run::warm();
    let names = ["building-supply", "building-return", "district-return"];
    let before = names.map(|it| run.truth(it));
    let energy = run.measured("energy");
    run.change(Command::Edit(Edit::Resize {
        equipment: id("substation-1"),
        sizes: [
            (id("heating-power"), Value::Number(60.0)),
            (id("exchanger-metal-mass"), Value::Number(10.0)),
        ]
        .into(),
    }));
    for (name, before) in names.into_iter().zip(before) {
        assert_close(run.truth(name), before, 1.5);
    }
    assert!(run.measured("energy") >= energy);
    assert_balance(&mut run.clock, HOUR);
    assert_close(run.truth("building-supply"), SETPOINT, 1.0);
}

/// District water for the hot water exchanger of a later slice is taken before the
/// control valve, and goes through the heat meter. Here a valve stands in for it.
#[test]
fn district_water_can_be_taken_for_hot_water() {
    let mut run = Run::warm();
    let flow = run.truth("district-flow");
    let quantity = |value, unit: &str| Quantity {
        value,
        unit: Some(unit.to_owned()),
        source: None,
    };
    let sizes = |diameter, other: &str, value, unit: &str| {
        [
            (id("diameter"), quantity(Value::Number(diameter), "mm")),
            (id(other), quantity(Value::Number(value), unit)),
        ]
        .into()
    };
    let building = building();
    let mut equipment = building.equipment().iter();
    let bypass = equipment.find(|it| it.id == id("bypass-1"));
    let mut valve = bypass.expect("the bypass").clone();
    valve.id = id("hot-water");
    valve.sizes = sizes(15.0, "kvs", 0.25, "m³/h");
    let pipe = |name: &str, from: (&str, &str), to: (&str, &str)| Connection {
        id: id(name),
        medium: Medium::Water,
        from: End {
            id: id(from.0),
            port: id(from.1),
        },
        to: End {
            id: id(to.0),
            port: id(to.1),
        },
        sizes: sizes(15.0, "length", 1.0, "m"),
        route: vec![],
    };
    let substation = "substation-1";
    run.change(Command::Edit(Edit::Add {
        equipment: valve,
        connections: vec![
            pipe(
                "hot-water-supply-pipe",
                (substation, "to-hot-water-exchanger"),
                ("hot-water", "inlet"),
            ),
            pipe(
                "hot-water-return-pipe",
                ("hot-water", "outlet"),
                (substation, "from-hot-water-exchanger"),
            ),
        ],
    }));
    run.run(HOUR);
    // 0.25 m³/h at 1 bar is 0.07 l/s, and there is more pressure here.
    let more = run.truth("district-flow") - flow;
    assert!((0.06..0.12).contains(&more), "{more} l/s");
    assert_close(run.truth("building-supply"), SETPOINT, 1.0);
}

// On the network.

/// The points in the order of the design, and how many steps there are to one unit.
const INPUT: [(&str, f64); 8] = [
    ("district-supply", 10.0),
    ("district-return", 10.0),
    ("building-supply", 10.0),
    ("building-return", 10.0),
    ("control-valve", 10.0),
    ("pump", 10.0),
    ("heat", 10.0),
    ("energy", 10.0),
];
const HOLDING: [(&str, f64); 2] = [("supply-setpoint", 10.0), ("pump-speed-setpoint", 10.0)];

#[test]
fn a_client_reads_the_points_and_writes_the_supply_setpoint() {
    let mut run = Run::warm();
    let control = run.clock.control();
    let register = |value: f64, steps: f64| (value * steps).round() as u16;
    let inputs = INPUT.map(|(name, steps)| register(run.measured(name), steps));
    assert!(inputs[..7].iter().all(|it| *it > 0), "{inputs:?}");

    let servers = Servers::start(&[&Modbus::new(0)], run.clock.simulated(), control.clone());
    let servers = servers.expect("the servers should start");
    let mut lists = servers.address_lists().iter();
    let list = lists.find(|it| it.device == id("substation-1"));
    let list = list.expect("the substation has an address").clone();
    // The shut-off valve and the flow sensor are not on the network.
    let offered = |table: Table| {
        let points = list.points.iter().filter_map(|it| match it.place {
            Place::Register {
                table: in_table,
                scale,
                ..
            } => (in_table == table).then(|| (it.point.to_string(), 1.0 / scale)),
            Place::Object { .. } | Place::Node { .. } => None,
        });
        points.collect::<Vec<_>>()
    };
    let named = |table: &[(&str, f64)]| {
        let table = table
            .iter()
            .map(|(name, steps)| ((*name).to_owned(), *steps));
        table.collect::<Vec<_>>()
    };
    assert_eq!(offered(Table::Holding), named(&HOLDING));
    assert_eq!(offered(Table::Input), named(&INPUT));

    control.set_mode(Mode::Paused);
    let address = SocketAddr::from((list.host, list.port));
    let client = thread::spawn({
        let control = control.clone();
        move || {
            // Also when a check below fails, the clock must end.
            let checked = std::panic::catch_unwind(|| {
                let mut client = tcp::connect(address).expect("a connection");
                client.set_timeout(Some(Duration::from_secs(20)));
                let read = client.read_input_registers(0, 8).expect("an answer");
                assert_eq!(read, Ok(inputs.to_vec()));
                let read = client.read_holding_registers(0, 2).expect("an answer");
                assert_eq!(read, Ok(vec![550, 1000]));

                let written = client.write_single_register(0, 455).expect("an answer");
                assert_eq!(written, Ok(()));
                let read = client.read_holding_registers(0, 1).expect("an answer");
                assert_eq!(read, Ok(vec![455]));
                // Above 80 °C.
                let refused = client.write_single_register(0, 801).expect("an answer");
                assert_eq!(refused, Err(ExceptionCode::IllegalDataValue));
            });
            control.stop();
            checked
        }
    });
    run.clock.run();
    drop(servers);
    if let Err(panic) = client.join().expect("the client ends") {
        std::panic::resume_unwind(panic);
    }
    let activity = run.clock.simulated().points().activity();
    let last = activity.last().expect("the write is listed");
    assert!(matches!(last.who, Sender::Address(_)), "{last:?}");
    assert_eq!(number(run.values("supply-setpoint").commanded), 45.5);
}

#[test]
fn the_building_gets_the_temperature_that_is_written() {
    let mut run = Run::warm();
    run.write("substation-1/supply-setpoint", 45.5);
    run.run(30 * MINUTE);
    run.watch(30 * MINUTE, |run, _| {
        assert_close(run.truth("building-supply"), 45.5, 1.0);
    });
}

// What an equipment file can get wrong.

/// The problems of the substation after a change to its file.
fn problems_after(change: impl FnOnce(&mut Json)) -> Vec<Problem> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../equipment");
    let text = fs::read_to_string(root.join("district-heating-substation/equipment.json"));
    let mut json = serde_json::from_str(&text.expect("a file")).expect("JSON");
    change(&mut json);
    // The name of a temporary folder may not be an id.
    let outer = TempDir::new().expect("a temporary folder");
    let folder = outer.path().join("substation");
    fs::create_dir_all(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    load(&folder).err().unwrap_or_default()
}

#[track_caller]
fn assert_problem(change: impl FnOnce(&mut Json), field: &str, message: &str) {
    let problems = problems_after(change);
    let found = problems
        .iter()
        .any(|it| it.field == field && it.message.contains(message));
    assert!(found, "{problems:#?}");
}

#[test]
fn mistakes_in_the_new_parts_and_functions_are_found() {
    assert_eq!(problems_after(|_| ()), []);
    assert_problem(
        |json| json["sensors"][4]["measures"]["water-flow"]["path"] = json!("air"),
        "sensors[4].measures.water-flow.path",
        "\"heat-meter\" has no path \"air\" for water",
    );
    let writes = "controller.functions[2].writes";
    assert_problem(
        |json| json["points"][6]["status"]["kind"]["number"]["unit"] = json!("W"),
        &format!("{writes}.heat"),
        "must be a status in kW",
    );
    assert_problem(
        |json| json["points"][7]["status"]["kind"] = json!("switch"),
        &format!("{writes}.energy"),
        "must be a status in MWh",
    );
    assert_problem(
        |json| {
            let motor = &mut json["actuators"][2]["by"]["motor"];
            motor
                .as_object_mut()
                .expect("a motor")
                .remove("position_sensor");
        },
        "controller.functions[1].reads.pump",
        "no position sensor",
    );
}

#[test]
fn sizes_that_cannot_be_are_refused_with_the_part_that_is_wrong() {
    let folder = TempDir::new().expect("a temporary folder");
    file::save(&building(), folder.path()).expect("the building should be saved");
    let path = folder.path().join("equipment.json");
    let text = fs::read_to_string(&path).expect("a file");
    let mut json: Json = serde_json::from_str(&text).expect("JSON");
    json["equipment"][2]["sizes"]["district-water-out"]["value"] = json!(44);
    json["equipment"][1]["settings"]["mildest-outdoor"]["value"] = json!(-20);
    fs::write(&path, json.to_string()).expect("a file");
    let problems = file::load(folder.path(), &library()).expect_err("it is impossible");
    let messages: Vec<_> = problems.iter().map(|it| &*it.message).collect();
    assert_eq!(
        messages,
        [
            "the part \"network\" is impossible: the supply must be hottest in the coldest weather",
            "the part \"heat-exchanger\" is impossible: no heat exchanger can pass that power at those temperatures",
        ]
    );
}
