//! The electrical network against hand calculations.
//!
//! They use the formulas of a textbook and none of the code of the engine. The two
//! values of the cable are written here again for that reason.

use std::f64::consts::TAU;

use bsim_core::clock::{STEP, steps_in};
use bsim_core::model::Id;
use bsim_core::model::connection::End;
use bsim_core::physics::electric_network::{
    Branch, Breaker, BreakerState, Cable, Curve, ElectricNetwork, Load, LoadAt, Meter, Motor,
    MotorSize, Part, PartId, Phase, Sockets, Supply, Wiring,
};
use num_complex::Complex64;

/// In %. The card asks it of the power, and it is used for all values.
const LIMIT: f64 = 0.1;

/// One value of one case.
#[derive(Clone, Debug)]
pub struct HandCalculation {
    pub case: &'static str,
    pub value: &'static str,
    pub unit: &'static str,
    pub engine: f64,
    pub by_hand: f64,
    /// For the difference, in %.
    pub limit: f64,
}

impl HandCalculation {
    /// As a share of the hand calculation, in %.
    pub fn difference(&self) -> f64 {
        100.0 * (self.engine - self.by_hand).abs() / self.by_hand
    }

    pub fn passes(&self) -> bool {
        self.difference() < self.limit
    }
}

pub fn results() -> Vec<HandCalculation> {
    let cases = [one_phase, motor, uneven, breaker, meter];
    cases.into_iter().flat_map(|case| case()).collect()
}

const VOLTAGE: f64 = 230.0;

/// Of one conductor, in Ω, for m and mm².
fn impedance(length: f64, cross_section: f64) -> Complex64 {
    Complex64::new(0.0225 * length / cross_section, 0.08e-3 * length)
}

fn reactive(power: f64, power_factor: f64) -> f64 {
    power * power_factor.acos().tan()
}

/// The voltage at a load of `power` (W and var) behind `way`, in Ω.
fn voltage_at(power: Complex64, way: Complex64) -> f64 {
    let half = VOLTAGE * VOLTAGE / 2.0 - (way.re * power.re + way.im * power.im);
    (half + (half * half - way.norm_sqr() * power.norm_sqr()).sqrt()).sqrt()
}

/// The currents in L1, L2, L3 and neutral, and the voltages between each phase and
/// neutral, for loads of `powers` at the end of a cable with a neutral.
pub fn uneven_by_hand(powers: [Complex64; 3], conductor: Complex64) -> ([f64; 4], [f64; 3]) {
    let supply = [0.0, 1.0, 2.0].map(|it| Complex64::from_polar(VOLTAGE, -it * TAU / 3.0));
    let mut voltages = supply;
    let mut currents = [Complex64::ZERO; 3];
    for _ in 0..100 {
        currents = [0, 1, 2].map(|it| (powers[it] / voltages[it]).conj());
        let neutral: Complex64 = currents.iter().sum();
        voltages = [0, 1, 2].map(|it| supply[it] - conductor * (currents[it] + neutral));
    }
    let neutral: Complex64 = currents.iter().sum();
    let [one, two, three] = currents.map(Complex64::norm);
    (
        [one, two, three, neutral.norm()],
        voltages.map(Complex64::norm),
    )
}

// The engine.

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn end(equipment: &str) -> End {
    End {
        id: id(equipment),
        port: id("power"),
    }
}

fn inside(equipment: &str) -> PartId {
    PartId::Inside {
        equipment: id(equipment),
        part: id("part"),
    }
}

/// `part` between the supply and the loads.
fn network(part: Part, loads: Vec<(Wiring, Load)>) -> ElectricNetwork {
    let supply = Supply {
        at: end("supply"),
        voltage: VOLTAGE,
    };
    let branches = vec![
        Branch {
            id: inside("meter"),
            from: end("supply"),
            to: end("board"),
            part: Part::Meter(Meter::new()),
        },
        Branch {
            id: inside("way"),
            from: end("board"),
            to: end("loads"),
            part,
        },
    ];
    let loads = loads.into_iter().enumerate();
    let loads = loads.map(|(index, (wiring, load))| LoadAt {
        id: inside(&format!("load-{index}")),
        at: end("loads"),
        wiring,
        load,
    });
    ElectricNetwork::new(supply, branches, loads.collect()).expect("a tree")
}

fn solve(network: &mut ElectricNetwork) {
    let outcome = network.step();
    assert!(outcome.is_solved(), "{outcome:?}");
}

fn sockets(phase: Phase, power: f64, power_factor: f64) -> (Wiring, Load) {
    let mut sockets = Sockets::new(power_factor);
    sockets.set_power(power);
    (Wiring::Single(phase), Load::Sockets(sockets))
}

fn row(
    case: &'static str,
    limit: f64,
    (value, unit): (&'static str, &'static str),
    engine: f64,
    by_hand: f64,
) -> HandCalculation {
    HandCalculation {
        case,
        value,
        unit,
        engine,
        by_hand,
        limit,
    }
}

const VOLTAGE_AT_LOAD: (&str, &str) = ("Voltage at the load", "V");
const CURRENT: (&str, &str) = ("Current", "A");
const LOSSES: (&str, &str) = ("Heat from the cable", "W");

/// 2 kW with a power factor of 0.9, and its cable.
const SOCKETS: (f64, f64) = (2000.0, 0.9);
const SOCKET_CABLE: (f64, f64) = (30.0, 2.5);

fn socket_network() -> ElectricNetwork {
    let (length, cross_section) = SOCKET_CABLE;
    let cable = Part::Cable(Cable::new(length, cross_section));
    network(cable, vec![sockets(Phase::L2, SOCKETS.0, SOCKETS.1)])
}

/// The voltage at the sockets, their current and the heat from the cable.
fn sockets_by_hand() -> [f64; 3] {
    let power = Complex64::new(SOCKETS.0, reactive(SOCKETS.0, SOCKETS.1));
    let way = 2.0 * impedance(SOCKET_CABLE.0, SOCKET_CABLE.1);
    let voltage = voltage_at(power, way);
    let current = power.norm() / voltage;
    [voltage, current, way.re * current * current]
}

fn one_phase() -> Vec<HandCalculation> {
    let case = "Sockets: 2 kW on one phase, 30 m of 2.5 mm²";
    let [voltage, current, losses] = sockets_by_hand();
    let mut network = socket_network();
    solve(&mut network);
    let flow = network.flow(&inside("load-0")).expect("the load");
    let heat = network.losses(&inside("way")).expect("the cable");
    vec![
        row(case, LIMIT, VOLTAGE_AT_LOAD, flow.voltages[1], voltage),
        row(case, LIMIT, CURRENT, flow.currents[1], current),
        row(case, LIMIT, LOSSES, heat, losses),
    ]
}

fn motor() -> Vec<HandCalculation> {
    let case = "Motor: 7.5 kW at full load, 50 m of 4 mm²";
    let size = MotorSize {
        power: 7500.0,
        efficiency: 0.88,
        power_factor: 0.85,
    };
    let electricity = size.power / size.efficiency;
    let power = Complex64::new(electricity, reactive(electricity, size.power_factor)) / 3.0;
    let way = impedance(50.0, 4.0);
    let voltage = voltage_at(power, way);
    let current = power.norm() / voltage;

    let mut motor = Motor::new(size);
    motor.set_running(true);
    let cable = Part::Cable(Cable::new(50.0, 4.0));
    let mut network = network(cable, vec![(Wiring::Three, Load::Motor(motor))]);
    solve(&mut network);
    let flow = network.flow(&inside("load-0")).expect("the load");
    let heat = network.losses(&inside("way")).expect("the cable");
    let losses = 3.0 * way.re * current * current;
    vec![
        row(case, LIMIT, VOLTAGE_AT_LOAD, flow.voltages[0], voltage),
        row(case, LIMIT, CURRENT, flow.currents[0], current),
        row(case, LIMIT, LOSSES, heat, losses),
    ]
}

fn uneven() -> Vec<HandCalculation> {
    let case = "Uneven load: 4, 2 and 0.5 kW, 40 m of 6 mm²";
    let loads = [(4000.0, 0.95), (2000.0, 0.9), (500.0, 1.0)];
    let powers = loads.map(|(power, factor)| Complex64::new(power, reactive(power, factor)));
    let (currents, voltages) = uneven_by_hand(powers, impedance(40.0, 6.0));

    let phases = [Phase::L1, Phase::L2, Phase::L3].into_iter().zip(loads);
    let sockets = phases.map(|(phase, (power, factor))| sockets(phase, power, factor));
    let cable = Part::Cable(Cable::new(40.0, 6.0));
    let mut network = network(cable, sockets.collect());
    solve(&mut network);
    let flow = network.flow(&inside("way")).expect("the cable");
    let at_loads = network.voltages(&end("loads")).expect("the loads");
    let [one, two, three] = flow.currents;
    let engine = [one, two, three, flow.neutral_current];
    let names = [
        "Current in L1",
        "Current in L2",
        "Current in L3",
        "Current in neutral",
    ];
    let rows = names.into_iter().zip(engine).zip(currents);
    let mut rows: Vec<_> = rows
        .map(|((name, engine), by_hand)| row(case, LIMIT, (name, "A"), engine, by_hand))
        .collect();
    let names = ["Voltage of L1", "Voltage of L2", "Voltage of L3"];
    let voltages = names.into_iter().zip(at_loads).zip(voltages);
    rows.extend(
        voltages.map(|((name, engine), by_hand)| row(case, LIMIT, (name, "V"), engine, by_hand)),
    );
    rows
}

fn breaker() -> Vec<HandCalculation> {
    [
        ("Breaker: B16 at 1.45 times its rating", 1.45),
        ("Breaker: B16 at 2 times its rating", 2.0),
        ("Breaker: B16 at 2.55 times its rating", 2.55),
    ]
    .map(|(case, times)| {
        let load = sockets(Phase::L1, times * 16.0 * VOLTAGE, 1.0);
        let part = Part::Breaker(Breaker::new(16.0, Curve::B));
        let mut network = network(part, vec![load]);
        let mut steps = 0;
        let is_on = |network: &ElectricNetwork| match network.part(&inside("way")) {
            Some(Part::Breaker(it)) => it.state() == BreakerState::On,
            other => panic!("the breaker is {other:?}"),
        };
        while is_on(&network) {
            solve(&mut network);
            steps += 1;
            assert!(steps < 7200, "it trips within an hour");
        }
        let time = f64::from(steps) * STEP.as_secs_f64();
        let square: f64 = times * times;
        let by_hand = 100.0 * (square / (square - 1.3 * 1.3)).ln();
        // It trips at the end of a step.
        let limit = 100.0 * STEP.as_secs_f64() / by_hand;
        row(case, limit, ("Trips after", "s"), time, by_hand)
    })
    .to_vec()
}

fn meter() -> Vec<HandCalculation> {
    let [_, _, losses] = sockets_by_hand();
    let hour = std::time::Duration::from_secs(3600);
    let mut network = socket_network();
    for _ in 0..steps_in(hour) {
        solve(&mut network);
    }
    let Some(Part::Meter(meter)) = network.part(&inside("meter")) else {
        panic!("the meter is gone");
    };
    vec![row(
        "Meter: the sockets above for 1 h",
        LIMIT,
        ("Energy", "kWh"),
        meter.energy(),
        (SOCKETS.0 + losses) / 1000.0,
    )]
}
