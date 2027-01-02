//! The heat recovery wheel, the heating coil, its valves and its heating water.

mod common;

use std::fs;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, Moment, STEP, Simulated, steps_in};
use bsim_core::physics::air_content::Content;
use bsim_core::physics::balance::{Balanced, HeatReport, Side};
use bsim_core::physics::coil::{Coil, CoilSize, ImpossibleCoil};
use bsim_core::physics::heat_source::HeatSource;
use bsim_core::physics::media::{AIR_DENSITY, Air, WATER_DENSITY, Water};
use bsim_core::physics::valve::{ControlValve, FlowCoefficient, ShutOffValve};
use bsim_core::physics::wheel::{ImpossibleWheel, Wheel, WheelSize};
use bsim_core::random::Random;
use chrono::NaiveDate;
use common::assert_balance;

// The values of `buildings/one-room`.

const OUTDOOR: f64 = -10.0;
const EXTRACT: f64 = 21.0;
const SUPPLY_WATER: f64 = 65.0;
const WHEEL: WheelSize = WheelSize {
    efficiency: 0.8,
    air_flow: litres(150.0),
};
const COIL: CoilSize = CoilSize {
    power: 4000.0,
    air_flow: litres(150.0),
    air_in: 5.0,
    water_in: SUPPLY_WATER,
    water_out: 40.0,
    water_mass: WATER_DENSITY / 1000.0,
    metal_mass: 4.0,
};

/// An air flow in l/s as kg/s.
const fn litres(litres_per_second: f64) -> f64 {
    litres_per_second / 1000.0 * AIR_DENSITY
}

fn minutes(minutes: u64) -> Duration {
    Duration::from_secs(60 * minutes)
}

#[track_caller]
fn assert_near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected} ± {tolerance}"
    );
}

/// Wheel, coil, valves and heating water, between outdoor air and a room that
/// always has the same temperature. The pressures are those of the reference
/// curves, listed in `validation/README.md`.
#[derive(Clone)]
struct Unit {
    // What a test sets.
    outdoor: f64,
    supply_flow: f64,
    extract_flow: f64,
    wheel_speed: f64,
    valve_opening: f64,
    shut_off_opening: f64,

    wheel: Wheel,
    coil: Coil,
    source: HeatSource,
    valve: ControlValve,
    shut_off: ShutOffValve,
    coil_and_pipes: FlowCoefficient,

    // The last step.
    after_wheel: Air,
    supply: Air,
    extract: Air,
    exhaust: Air,
    return_water: Water,
}

impl Unit {
    /// Everything is as warm as the room.
    fn new() -> Self {
        let through = |pressure_drop| FlowCoefficient::at(COIL.water_flow(), pressure_drop);
        Self {
            outdoor: OUTDOOR,
            supply_flow: WHEEL.air_flow,
            extract_flow: WHEEL.air_flow,
            wheel_speed: 1.0,
            valve_opening: 0.0,
            shut_off_opening: 1.0,
            wheel: Wheel::new(WHEEL, EXTRACT).expect("a possible wheel"),
            coil: Coil::new(COIL, EXTRACT).expect("a possible coil"),
            source: HeatSource::new(SUPPLY_WATER, 10_500.0),
            valve: ControlValve {
                open: through(5000.0),
            },
            shut_off: ShutOffValve {
                open: through(500.0),
            },
            coil_and_pipes: through(5000.0),
            after_wheel: Air::default(),
            supply: Air::default(),
            extract: Air::default(),
            exhaust: Air::default(),
            return_water: Water::default(),
        }
    }

    fn send_water(&mut self) -> Water {
        let valves = self.shut_off.at(self.shut_off_opening);
        let valves = valves.then(self.valve.at(self.valve_opening));
        self.source.send(valves.then(self.coil_and_pipes))
    }

    /// The heat that the coil gives to the air, in W.
    fn coil_power(&self) -> f64 {
        self.supply.heat() - self.after_wheel.heat()
    }

    fn start(self) -> Clock<Self> {
        let date = NaiveDate::from_ymd_opt(2026, 1, 12).expect("a valid date");
        let clock = Clock::new(self, date.and_hms_opt(0, 0, 0).expect("a valid time"), 1);
        clock.control().set_mode(Mode::Batch);
        clock
    }
}

impl Simulated for Unit {
    type Command = fn(&mut Self);

    fn apply(&mut self, _: Moment, _: u64, command: Self::Command) {
        command(self);
    }

    fn step(&mut self, _: Moment, _: &mut Random) {
        let air = |flow, temperature| Air { flow, temperature };
        self.extract = air(self.extract_flow, EXTRACT);
        let outdoor = air(self.supply_flow, self.outdoor);
        (self.after_wheel, self.exhaust) = self.wheel.step(self.wheel_speed, outdoor, self.extract);

        let water = self.send_water();
        (self.supply, self.return_water) = self.coil.step(self.after_wheel, water);
        self.source.take_back(self.return_water);
    }
}

impl Balanced for Unit {
    fn heat_reports(&self) -> Vec<HeatReport> {
        let (supply, extract) = (self.supply.heat(), self.extract.heat());
        let outdoor = Air {
            flow: self.after_wheel.flow,
            temperature: self.outdoor,
        };
        let (outdoor, exhaust) = (outdoor.heat(), self.exhaust.heat());
        vec![
            self.wheel.heat_report("wheel"),
            self.coil.heat_report("coil"),
            self.source.heat_report("heat-source"),
            HeatReport::new("outdoor air", 0.0)
                .heat_in(Side::Outside, outdoor)
                .heat_out(Side::Part, outdoor)
                .heat_in(Side::Part, exhaust)
                .heat_out(Side::Outside, exhaust),
            // Something outside keeps the room at its temperature.
            HeatReport::new("room", 0.0)
                .heat_in(Side::Part, supply)
                .heat_out(Side::Part, extract)
                .heat_out(Side::Outside, supply - extract),
        ]
    }
}

/// Runs for `time` and returns the clock's unit after it.
fn run(clock: &mut Clock<Unit>, time: Duration) -> &Unit {
    let now = clock.control().status().now.step();
    clock.run_until(now + steps_in(time));
    clock.simulated()
}

/// The unit with the valve where the supply air gets 24 °C, in steady state.
fn heating_to_24_degrees() -> Clock<Unit> {
    let settled = |opening: f64| {
        let mut unit = Unit::new();
        unit.valve_opening = opening;
        let mut clock = unit.start();
        run(&mut clock, minutes(60));
        clock
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let middle = f64::midpoint(low, high);
        if settled(middle).simulated().supply.temperature < 24.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    settled(high)
}

// The wheel.

/// The temperature after a wheel that has run for ten minutes.
fn after_wheel(change: impl FnOnce(&mut Unit)) -> f64 {
    let mut unit = Unit::new();
    change(&mut unit);
    run(&mut unit.start(), minutes(10)).after_wheel.temperature
}

#[test]
fn a_wheel_of_80_percent_gives_14_8_degrees() {
    assert_near(after_wheel(|_| ()), 14.8, 0.01);
}

#[test]
fn every_wheel_reaches_the_efficiency_that_it_is_built_for() {
    for efficiency in [0.0, 0.3, 0.5, 0.7, 0.9, 0.95] {
        let size = WheelSize {
            efficiency,
            ..WHEEL
        };
        let temperature =
            after_wheel(|unit| unit.wheel = Wheel::new(size, EXTRACT).expect("a possible wheel"));
        let reached = (temperature - OUTDOOR) / (EXTRACT - OUTDOOR);
        assert_near(reached, efficiency, 0.001);
    }
    for (efficiency, air_flow) in [(1.0, 0.18), (-0.1, 0.18), (f64::NAN, 0.18), (0.8, 0.0)] {
        let size = WheelSize {
            efficiency,
            air_flow,
        };
        assert_eq!(Wheel::new(size, 20.0).err(), Some(ImpossibleWheel));
    }
}

#[test]
fn less_air_gives_the_wheel_a_higher_efficiency() {
    let efficiency = |share: f64| {
        let temperature = after_wheel(|unit| {
            unit.supply_flow *= share;
            unit.extract_flow *= share;
        });
        (temperature - OUTDOOR) / (EXTRACT - OUTDOOR)
    };
    // A counterflow exchanger with NTU 4 / 0.75, as in `validation/README.md`.
    assert_near(efficiency(0.75), 0.842, 0.005);
    assert!(efficiency(0.5) > efficiency(0.75));
    assert!(efficiency(1.5) < efficiency(1.0));
}

#[test]
fn more_extract_air_than_outdoor_air_gives_warmer_supply_air() {
    let even = after_wheel(|_| ());
    assert!(after_wheel(|unit| unit.extract_flow *= 0.8) < even);
    let more = after_wheel(|unit| unit.extract_flow *= 1.2);
    assert!(more > even && more < EXTRACT);
}

#[test]
fn the_wheel_follows_the_reference_at_part_speed() {
    let columns = reference("wheel-stop.csv");
    let speeds: Vec<_> = columns
        .iter()
        .filter(|row| (600.0..=660.0).contains(&row[0]))
        .map(|row| (row[4], row[5]))
        .collect();
    assert_eq!(speeds.len(), 7);
    for (speed, expected) in speeds {
        assert_near(after_wheel(|unit| unit.wheel_speed = speed), expected, 0.2);
    }
}

#[test]
fn a_wheel_that_stops_gives_its_heat_away_gradually() {
    let mut clock = Unit::new().start();
    let mut last = run(&mut clock, minutes(10)).after_wheel.temperature;
    clock.control().send(|unit| unit.wheel_speed = 0.0);
    let mut after_ten_seconds = 0.0;
    for step in 1..=steps_in(minutes(5)) {
        let now = run(&mut clock, STEP).after_wheel.temperature;
        assert!(now <= last, "{now} after {last}");
        assert!(last - now < 2.0, "from {last} to {now} in one step");
        last = now;
        if step == 20 {
            after_ten_seconds = now;
        }
    }
    // Ten seconds after a sudden stop it still gives some heat.
    assert!(after_ten_seconds > OUTDOOR + 3.0, "{after_ten_seconds}");
    assert_near(last, OUTDOOR, 0.1);
}

// The coil.

#[test]
fn the_coil_gives_its_power_at_the_temperatures_it_is_built_for() {
    for size in [
        COIL,
        CoilSize {
            power: 8000.0,
            air_flow: litres(400.0),
            ..COIL
        },
        CoilSize {
            air_in: 15.0,
            water_in: 55.0,
            water_out: 30.0,
            water_mass: 0.1,
            ..COIL
        },
    ] {
        let mut coil = Coil::new(size, 20.0).expect("a possible coil");
        let air = Air {
            flow: size.air_flow,
            temperature: size.air_in,
        };
        let water = Water {
            flow: size.water_flow(),
            temperature: size.water_in,
        };
        let (mut air_out, mut water_out) = (air, water);
        for _ in 0..steps_in(minutes(60)) {
            (air_out, water_out) = coil.step(air, water);
        }
        assert_near(air_out.heat() - air.heat(), size.power, 1.0);
        assert_near(water_out.temperature, size.water_out, 0.01);
    }
}

#[test]
fn a_coil_cannot_break_the_laws_of_physics() {
    for size in [
        // The air would leave warmer than the water comes in.
        CoilSize {
            power: 12_000.0,
            ..COIL
        },
        CoilSize {
            water_out: 4.0,
            ..COIL
        },
        CoilSize {
            water_out: 70.0,
            ..COIL
        },
        CoilSize {
            air_flow: 0.0,
            ..COIL
        },
        CoilSize {
            metal_mass: 0.0,
            ..COIL
        },
        CoilSize {
            power: f64::NAN,
            ..COIL
        },
    ] {
        assert_eq!(
            Coil::new(size, 20.0).err(),
            Some(ImpossibleCoil),
            "{size:?}"
        );
    }
}

#[test]
fn lifting_the_air_from_the_wheel_to_24_degrees_takes_1_7_kilowatts() {
    let clock = heating_to_24_degrees();
    let unit = clock.simulated();
    assert_near(unit.after_wheel.temperature, 14.8, 0.3);
    assert_near(unit.supply.temperature, 24.0, 0.05);
    assert_near(unit.coil_power(), 1700.0, 0.05 * 1700.0);
    // In steady state the heating water gives the same.
    assert_near(unit.source.power(), unit.coil_power(), 1.0);
}

/// The time constant stated in `core/src/physics/coil.rs`.
#[test]
fn after_the_valve_closes_supply_air_falls_with_a_time_constant_of_270_seconds() {
    let mut clock = heating_to_24_degrees();
    clock.control().send(|unit| unit.valve_opening = 0.0);

    let mut falls = vec![clock.simulated().coil_power()];
    for _ in 0..steps_in(minutes(15)) {
        let unit = run(&mut clock, STEP);
        falls.push(unit.supply.temperature - unit.after_wheel.temperature);
    }
    let start = 24.0 - 14.8;
    falls[0] = start;
    for pair in falls.windows(2) {
        assert!(pair[1] < pair[0], "{pair:?}");
        assert!(pair[0] - pair[1] < 0.1 * start, "a jump: {pair:?}");
    }
    let at = |seconds: u64| falls[steps_in(Duration::from_secs(seconds)) as usize];

    // First the metal, by far the most of the way in half a minute.
    assert!(at(5) > 0.4 * start, "{}", at(5));
    assert!(at(30) < 0.4 * start, "{}", at(30));
    // Then the still water. Two time constants from 120 s on.
    let time_constant = |from: u64, to: u64| (to - from) as f64 / (at(from) / at(to)).ln();
    assert_near(time_constant(120, 390), 270.0, 0.05 * 270.0);
    assert_near(time_constant(390, 660), 270.0, 0.05 * 270.0);
}

#[test]
fn without_heat_and_with_the_wheel_stopped_the_return_water_falls_towards_freezing() {
    let mut clock = heating_to_24_degrees();
    clock.control().send(|unit| {
        unit.valve_opening = 0.0;
        unit.wheel_speed = 0.0;
    });
    let mut last = clock.simulated().return_water.temperature;
    assert!(last > 10.0, "{last}");
    let mut seconds = 0.0;
    while last >= 2.0 {
        let now = run(&mut clock, STEP).return_water.temperature;
        assert!(now < last, "{now} after {last}");
        assert!(last - now < 0.5, "from {last} to {now} in one step");
        last = now;
        seconds += STEP.as_secs_f64();
        assert!(seconds < 1800.0, "still {last} °C after half an hour");
    }
    // Not at once: frost protection has time to act.
    assert!(seconds > 60.0, "{seconds}");
}

#[test]
fn the_shut_off_valve_stops_the_heat_whatever_the_control_valve_does() {
    let mut unit = Unit::new();
    unit.valve_opening = 1.0;
    unit.shut_off_opening = 0.0;
    let mut clock = unit.start();
    let unit = run(&mut clock, minutes(60));
    assert_eq!(unit.return_water.flow, 0.0);
    assert_eq!(unit.source.power(), 0.0);
    assert_near(unit.coil_power(), 0.0, 0.1);
}

#[test]
fn a_coil_can_be_replaced_by_a_larger_one_while_it_runs() {
    let mut clock = heating_to_24_degrees();
    let before = clock.simulated().clone();
    clock.control().send(|unit| {
        let larger = CoilSize {
            power: 6000.0,
            water_out: 35.0,
            water_mass: 2.0,
            metal_mass: 8.0,
            ..COIL
        };
        unit.coil.resize(larger).expect("a possible coil");
    });
    // The water keeps its temperature. The air has no mass of its own, and feels
    // the larger surface at once.
    let after = run(&mut clock, STEP);
    let (now, then) = (after.return_water, before.return_water);
    assert_near(now.temperature, then.temperature, 1.0);
    let settled = run(&mut clock, minutes(60)).supply.temperature;
    assert!(settled > before.supply.temperature + 1.0, "{settled}");

    // An impossible size changes nothing.
    let mut coil = clock.simulated().coil.clone();
    let as_it_was = coil.heat_report("coil");
    let impossible = CoilSize { power: 1e6, ..COIL };
    assert_eq!(coil.resize(impossible), Err(ImpossibleCoil));
    assert_eq!(coil.heat_report("coil"), as_it_was);
}

/// The reference opens the valve from 0% to 100%, to 50% and back to 0%.
#[test]
fn the_coil_follows_the_reference() {
    let rows = reference("valve-step.csv");
    let mut unit = Unit::new();
    let mut coil = Coil::new(COIL, 20.0).expect("a possible coil");
    for pair in rows.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        let air = Air {
            flow: litres(to[2]),
            temperature: to[1],
        };
        let steps = ((to[0] - from[0]) / STEP.as_secs_f64()).round() as u32;
        let (mut supply, mut back) = (Air::default(), Water::default());
        for step in 1..=steps {
            unit.valve_opening = from[3] + (to[3] - from[3]) * f64::from(step) / f64::from(steps);
            (supply, back) = coil.step(air, unit.send_water());
        }
        assert_near(back.flow, to[4], 1e-4);
        assert_near(supply.temperature, to[7], 0.5);
        assert_near(back.temperature, to[5], 0.8);
    }
}

/// The rows of a reference curve, without its header.
fn reference(file: &str) -> Vec<Vec<f64>> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../validation/reference/");
    let text = fs::read_to_string(format!("{folder}{file}")).expect("the curve should be there");
    let rows = text.lines().filter(|it| !it.starts_with('#')).skip(1);
    rows.map(|row| {
        let numbers = row.split(',').map(|it| it.parse().expect("a number"));
        numbers.collect()
    })
    .collect()
}

// The valves.

#[test]
fn the_control_valve_has_an_equal_percentage_curve_and_shuts() {
    assert_eq!(ControlValve::curve(1.0), 1.0);
    assert_eq!(ControlValve::curve(0.0), 0.0);
    // The same step in opening always multiplies the flow by the same number.
    let step = |from: f64| ControlValve::curve(from + 0.2) / ControlValve::curve(from);
    assert_near(step(0.1), step(0.7), 1e-9);
    assert_near(ControlValve::curve(0.5), 0.141, 0.001);
    let openings = (0..=100).map(|it| ControlValve::curve(f64::from(it) / 100.0));
    assert!(openings.clone().zip(openings.skip(1)).all(|(a, b)| a < b));
    // Outside its travel it stays at the end.
    assert_eq!(ControlValve::curve(1.2), 1.0);
    assert_eq!(ControlValve::curve(-0.1), 0.0);
}

#[test]
fn resistances_in_a_row_share_the_pressure() {
    let part = |pressure_drop| FlowCoefficient::at(0.04, pressure_drop);
    let all = part(5000.0).then(part(5000.0)).then(part(500.0));
    assert_near(all.flow(10_500.0), 0.04, 1e-12);
    assert_eq!(all.flow(0.0), 0.0);
    let shut = ShutOffValve { open: part(500.0) }.at(0.0);
    assert_eq!(part(5000.0).then(shut).flow(10_500.0), 0.0);
}

// The energy balance.

#[test]
fn heat_adds_up_in_the_wheel_and_the_coil_through_every_change() {
    let mut unit = Unit::new();
    unit.valve_opening = 0.6;
    let mut clock = unit.start();
    let changes: [fn(&mut Unit); 9] = [
        |_| (),
        |unit| unit.valve_opening = 0.0,
        |unit| unit.wheel_speed = 0.0,
        |unit| unit.wheel_speed = 0.4,
        |unit| {
            unit.supply_flow = 0.0;
            unit.extract_flow = 0.0;
        },
        |unit| {
            unit.supply_flow = litres(200.0);
            unit.extract_flow = litres(90.0);
        },
        |unit| unit.valve_opening = 1.0,
        |unit| {
            let larger = CoilSize {
                power: 6000.0,
                water_mass: 3.0,
                metal_mass: 12.0,
                ..COIL
            };
            unit.coil.resize(larger).expect("a possible coil");
        },
        |unit| {
            unit.source.supply_temperature = 90.0;
            unit.outdoor = 5.0;
        },
    ];
    for change in changes {
        clock.control().send(change);
        assert_balance(&mut clock, minutes(20));
    }
}

// Moisture.

/// On a cold day the used air leaves water on the wheel, and the dry outdoor air takes it along
/// again. Nothing is lost, and the supply air is more humid than without that.
#[test]
fn a_wheel_gives_back_moisture_on_a_cold_day() {
    let mut wheel = Wheel::new(WHEEL, EXTRACT).expect("a possible wheel");
    let (outdoor, extract) = (
        Content::outdoors(OUTDOOR, 0.8),
        Content::outdoors(EXTRACT, 0.5),
    );
    let air = |temperature| Air {
        flow: WHEEL.air_flow,
        temperature,
    };
    let seconds = STEP.as_secs_f64();
    let mut missing = 0.0;
    let mut last = (0.0, 0.0);
    for _ in 0..steps_in(minutes(24 * 60)) {
        let before = wheel.water() + wheel.drained();
        let (supply_air, _) = wheel.step(1.0, air(OUTDOOR), air(EXTRACT));
        let (supply, exhaust) = wheel.pass_water(1.0, outdoor.water, extract.water);
        let taken = WHEEL.air_flow * (outdoor.water + extract.water - supply - exhaust);
        missing += taken * seconds - (wheel.water() + wheel.drained() - before);
        last = (supply, supply_air.temperature);
    }
    let (supply, temperature) = last;
    let back = (supply - outdoor.water) / (extract.water - outdoor.water);
    println!(
        "{:.0}% of the moisture comes back at {temperature:.1} °C, {:.1} kg is on the wheel and {:.1} fell off",
        back * 100.0,
        wheel.water(),
        wheel.drained()
    );
    assert!(missing.abs() < 1e-9, "{missing} kg");
    assert!((0.2..0.8).contains(&back), "{back}");
    // Frost grows at its cold end until the matrix holds no more: 0.2 mm on some 40 m².
    assert!(
        wheel.drained() > 0.0 && wheel.water() < 10.0,
        "{} kg",
        wheel.water()
    );
}

/// Used air that is as dry as the outdoor air leaves nothing, and all stays as it was.
#[test]
fn a_wheel_stays_dry_where_the_air_is_dry() {
    let mut wheel = Wheel::new(WHEEL, EXTRACT).expect("a possible wheel");
    let dry = Content::outdoors(OUTDOOR, 0.5).water;
    for _ in 0..steps_in(minutes(30)) {
        let air = |temperature| Air {
            flow: WHEEL.air_flow,
            temperature,
        };
        wheel.step(1.0, air(OUTDOOR), air(EXTRACT));
        assert_eq!(wheel.pass_water(1.0, dry, dry), (dry, dry));
    }
    assert_eq!(wheel.water(), 0.0);
}

/// A coil with water of 6 °C in air of 25 °C and 60%, which has its dew point at 16.7 °C.
#[test]
fn a_cold_coil_takes_water_from_humid_air_and_gets_its_heat() {
    let size = CoilSize {
        power: 4000.0,
        air_flow: litres(300.0),
        air_in: 25.0,
        water_in: 6.0,
        water_out: 12.0,
        water_mass: 2.0,
        metal_mass: 6.0,
    };
    let run = |humidity: f64| {
        let mut coil = Coil::new(size.mirrored(), 20.0).expect("a possible coil");
        let air = Air {
            flow: size.air_flow,
            temperature: size.air_in,
        };
        let water = Water {
            flow: size.power / (4184.0 * 6.0),
            temperature: size.water_in,
        };
        let enters = Content::outdoors(size.air_in, humidity).water;
        let (mut leaves, mut out, mut lost) = (enters, (air, water), 0.0);
        for _ in 0..steps_in(minutes(30)) {
            out = coil.step(air, water);
            leaves = coil.dry(enters);
            lost += size.air_flow * (enters - leaves) * STEP.as_secs_f64();
        }
        assert!((lost - coil.drained()).abs() < 1e-9, "{lost} kg");
        let carries = Content {
            co2: 0.0,
            water: leaves,
        };
        (
            out,
            enters - leaves,
            carries.relative_humidity(out.0.temperature),
        )
    };
    let (dry, lost, _) = run(0.2);
    assert_eq!(lost, 0.0, "air of 20% is drier than the coil");
    let (humid, lost, humidity) = run(0.6);
    println!(
        "{:.1} g of each kg settles. The air leaves with {:.0}%, and {:.1} K warmer than dry air",
        lost * 1000.0,
        humidity * 100.0,
        humid.0.temperature - dry.0.temperature
    );
    assert!(lost > 0.001, "{lost}");
    assert!((0.7..=1.0).contains(&humidity), "{humidity}");
    // The heat of the water warms the coil.
    assert!(humid.0.temperature > dry.0.temperature + 0.5);
    assert!(humid.1.temperature > dry.1.temperature + 0.5);
}
