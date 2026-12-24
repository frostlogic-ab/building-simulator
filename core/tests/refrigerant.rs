//! Refrigerant circuits: the tables, the parts, and whole circuits made of them.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bsim_core::clock::{STEP, steps_in};
use bsim_core::model::Id;
use bsim_core::model::connection::End;
use bsim_core::physics::balance::{Balance, Balanced, HeatReport, Side};
use bsim_core::physics::refrigerant::{
    Around, Branch, BranchId, Circuit, Compressor, CompressorSize, ExpansionValve, HeatExchanger,
    HeatExchangerSize, KELVIN, Part, Phase, Pipe, Place, Receiver, Refrigerant, SECTIONS, Stream,
    Width,
};
use serde::Deserialize;

/// How far the table may be from CoolProp, as a share.
const TABLE_TOLERANCE: f64 = 0.005;

const HOUR: Duration = Duration::from_secs(3600);

/// What CoolProp says, from `scripts/make-refrigerant-tables.py`.
#[derive(Deserialize)]
struct FromCoolProp {
    /// Pressure, temperature, enthalpy of liquid and gas, volume of liquid and gas.
    saturation: Vec<[f64; 6]>,
    /// Pressure, enthalpy, temperature, volume, entropy.
    states: Vec<[f64; 5]>,
    cycle: Cycle,
}

/// Four states of a cycle, all from CoolProp.
#[derive(Deserialize)]
struct Cycle {
    evaporating_temperature: f64,
    condensing_temperature: f64,
    superheat: f64,
    low_pressure: f64,
    high_pressure: f64,
    suction_enthalpy: f64,
    suction_density: f64,
    isentropic_enthalpy: f64,
    isentropic_density: f64,
    liquid_enthalpy: f64,
}

/// The text of the table of a refrigerant.
fn table_of(name: &str) -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/refrigerants");
    fs::read_to_string(folder.join(format!("{name}.json"))).expect("the table exists")
}

fn refrigerant(name: &str) -> Arc<Refrigerant> {
    Arc::new(Refrigerant::read(&table_of(name)).expect("the table is right"))
}

fn propane() -> Arc<Refrigerant> {
    refrigerant("propane")
}

fn from_coolprop(name: &str) -> FromCoolProp {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/refrigerants");
    let path = folder.join(format!("{name}.json"));
    let text = fs::read_to_string(path).expect("the values exist");
    serde_json::from_str(&text).expect("the values are right")
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn end(port: &str) -> End {
    End {
        id: id("unit"),
        port: id(port),
    }
}

fn part_id(part: &str) -> BranchId {
    BranchId::Inside {
        equipment: id("unit"),
        part: id(part),
        path: id("refrigerant"),
    }
}

fn branch(name: &str, from: &str, to: &str, part: Part) -> Branch {
    Branch {
        id: part_id(name),
        from: end(from),
        to: end(to),
        part,
    }
}

fn compressor() -> Part {
    Part::Compressor(Compressor::new(CompressorSize {
        displacement: 12.0 / 3600.0,
        clearance: 0.04,
        efficiency: 0.65,
    }))
}

fn valve() -> Part {
    Part::ExpansionValve(ExpansionValve::new(Width::from_kvs(0.08)))
}

fn pipe(length: f64, diameter: f64) -> Part {
    Part::Pipe(Pipe::new(length, diameter))
}

fn exchanger(size: HeatExchangerSize) -> Part {
    let exchanger = HeatExchanger::new(size, &propane(), 20.0);
    Part::HeatExchanger(Box::new(exchanger.expect("it can be built")))
}

const EVAPORATOR: HeatExchangerSize = HeatExchangerSize {
    around: Around::Air,
    power: 5000.0,
    capacity_flow: 1006.0,
    entering: 2.0,
    refrigerant: -6.0,
    pressure_drop: 10_000.0,
    volume: 0.002,
    metal_mass: 8.0,
    water_mass: 0.0,
};

const CONDENSER: HeatExchangerSize = HeatExchangerSize {
    around: Around::Air,
    power: 12_000.0,
    capacity_flow: 2012.0,
    entering: 25.0,
    refrigerant: 38.0,
    pressure_drop: 20_000.0,
    volume: 0.004,
    metal_mass: 6.0,
    water_mass: 0.0,
};

const RECEIVER: Receiver = Receiver {
    volume: 0.008,
    charge: 2.5,
};

/// Two compressors side by side, a condenser, a receiver, and two evaporators that each have
/// an expansion valve.
fn cooling_plant(receiver: Receiver) -> Circuit {
    let branches = vec![
        branch("compressor-1", "suction", "discharge", compressor()),
        branch("compressor-2", "suction", "discharge", compressor()),
        branch("hot-pipe", "discharge", "hot", pipe(10.0, 0.016)),
        branch("condenser", "hot", "condensed", exchanger(CONDENSER)),
        branch("receiver", "condensed", "liquid", Part::Receiver(receiver)),
        branch("liquid-pipe", "liquid", "far", pipe(20.0, 0.010)),
        branch("valve-1", "far", "cold-1", valve()),
        branch("evaporator-1", "cold-1", "gas", exchanger(EVAPORATOR)),
        branch("valve-2", "far", "cold-2", valve()),
        branch("evaporator-2", "cold-2", "gas", exchanger(EVAPORATOR)),
        branch("gas-pipe", "gas", "suction", pipe(20.0, 0.028)),
    ];
    Circuit::new(propane(), branches, 20.0)
}

fn set_speed(circuit: &mut Circuit, name: &str, speed: f64) {
    match circuit.part_mut(&part_id(name)) {
        Some(Part::Compressor(it)) => it.set_speed(speed),
        other => panic!("{name} is {other:?}"),
    }
}

fn set_opening(circuit: &mut Circuit, name: &str, opening: f64) {
    match circuit.part_mut(&part_id(name)) {
        Some(Part::ExpansionValve(it)) => it.set_opening(opening),
        other => panic!("{name} is {other:?}"),
    }
}

/// Lets air pass, and returns the heat that it gives, in W.
fn blow(circuit: &mut Circuit, name: &str, capacity_flow: f64, temperature: f64) -> f64 {
    let stream = Stream {
        capacity_flow,
        temperature,
    };
    capacity_flow * (temperature - circuit.pass(&part_id(name), stream))
}

/// The state where parts meet.
#[track_caller]
fn state_at(circuit: &Circuit, port: &str) -> bsim_core::physics::refrigerant::State {
    let place = Place::Between(end(port));
    *circuit.state(&place).expect("the place exists")
}

/// Every state is one that refrigerant can have, and the refrigerant fills its volume.
#[track_caller]
fn assert_is_possible(circuit: &Circuit) {
    let (lowest, highest) = circuit.refrigerant().pressures();
    for (place, state) in circuit.states() {
        let numbers = [
            state.pressure,
            state.enthalpy,
            state.temperature,
            state.volume,
            state.entropy,
            state.gas_share,
        ];
        assert!(
            numbers.iter().all(|it| it.is_finite()),
            "{place:?}: {state:?}"
        );
        assert!(
            (lowest..=highest).contains(&state.pressure),
            "{place:?}: {state:?}"
        );
        assert!(state.volume > 0.0, "{place:?}: {state:?}");
    }
    assert!(circuit.is_in_table());
    assert!(circuit.error() < 0.051, "{}", circuit.error());
}

#[track_caller]
fn assert_near(what: &str, found: f64, expected: f64, tolerance: f64) {
    let off = (found / expected - 1.0).abs();
    assert!(
        off < tolerance,
        "{what}: {found}, not {expected}: {:.3}%",
        off * 100.0
    );
}

#[test]
fn the_table_agrees_with_coolprop_between_its_own_points() {
    agrees_with_coolprop("propane");
}

/// Its fixture also has states on isotherms up to 2 K from the critical one.
#[test]
fn a_table_agrees_with_coolprop_around_the_critical_point_too() {
    agrees_with_coolprop("carbon-dioxide");
}

#[track_caller]
fn agrees_with_coolprop(name: &str) {
    let refrigerant = refrigerant(name);
    let expected = from_coolprop(name);
    assert!(expected.saturation.len() > 50 && expected.states.len() > 500);
    // The largest difference of each value, and where it is.
    let mut worst: BTreeMap<&str, (f64, String)> = BTreeMap::new();
    let mut check = |what: &'static str, at: &str, found: f64, right: f64| {
        let off = (found / right - 1.0).abs();
        let largest = worst.entry(what).or_default();
        if off >= largest.0 {
            *largest = (off, format!("{found}, not {right}, at {at}"));
        }
    };
    for [
        pressure,
        temperature,
        liquid,
        gas,
        liquid_volume,
        gas_volume,
    ] in expected.saturation
    {
        let found = refrigerant.saturation(pressure);
        let at = format!("{pressure} Pa");
        let kelvin = (found.temperature + KELVIN, temperature + KELVIN);
        check("boiling temperature", &at, kelvin.0, kelvin.1);
        check("liquid enthalpy", &at, found.liquid_enthalpy, liquid);
        check("gas enthalpy", &at, found.gas_enthalpy, gas);
        check("liquid volume", &at, found.liquid_volume, liquid_volume);
        check("gas volume", &at, found.gas_volume, gas_volume);
    }
    for [pressure, enthalpy, temperature, volume, entropy] in expected.states {
        let found = refrigerant.state(pressure, enthalpy);
        let at = format!("{pressure} Pa and {enthalpy} J/kg");
        let kelvin = (found.temperature + KELVIN, temperature + KELVIN);
        check("temperature", &at, kelvin.0, kelvin.1);
        check("volume", &at, found.volume, volume);
        check("entropy", &at, found.entropy, entropy);
    }
    println!("{worst:#?}");
    let is_near = worst.values().all(|(off, _)| *off < TABLE_TOLERANCE);
    assert!(is_near, "too far from CoolProp: {worst:#?}");
}

#[test]
fn a_table_that_is_not_whole_is_refused() {
    let table: serde_json::Value = serde_json::from_str(&table_of("propane")).expect("it is JSON");
    let refused = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut table = table.clone();
        change(&mut table);
        Refrigerant::read(&table.to_string()).expect_err("it should be refused")
    };
    assert!(refused(&|it| it["format_version"] = 2.into()).contains("version"));
    assert!(refused(&|it| it["pressures"][3] = 1.into()).contains("must rise"));
    assert!(refused(&|it| it["range"]["lowest_pressure"] = 1.into()).contains("range"));
    let short = refused(&|it| it["gas"]["volume"][5] = serde_json::json!([1.0]));
    assert!(short.contains("not whole"), "{short}");
}

/// The hand calculation: with the pressures, the superheat and the subcooling of the cycle,
/// and nothing but values from CoolProp.
#[test]
fn a_cycle_at_fixed_pressures_agrees_with_a_hand_calculation() {
    let cycle = from_coolprop("propane").cycle;
    let size = CompressorSize {
        displacement: 12.0 / 3600.0,
        clearance: 0.04,
        efficiency: 0.65,
    };
    let expands = cycle.isentropic_density / cycle.suction_density;
    let filled = 1.0 - size.clearance * (expands - 1.0);
    let flow = size.displacement * filled * cycle.suction_density;
    let work = (cycle.isentropic_enthalpy - cycle.suction_enthalpy) / size.efficiency;
    let power = flow * work;
    let cooling = flow * (cycle.suction_enthalpy - cycle.liquid_enthalpy);

    // Hardly any pressure is lost in the heat exchangers, so the two pressures are fixed.
    let evaporator = HeatExchangerSize {
        pressure_drop: 10.0,
        refrigerant: cycle.evaporating_temperature,
        ..EVAPORATOR
    };
    let condenser = HeatExchangerSize {
        pressure_drop: 10.0,
        refrigerant: cycle.condensing_temperature,
        ..CONDENSER
    };
    let branches = vec![
        branch("compressor", "suction", "discharge", compressor()),
        branch("condenser", "discharge", "liquid", exchanger(condenser)),
        branch("valve", "liquid", "cold", valve()),
        branch("evaporator", "cold", "suction", exchanger(evaporator)),
    ];
    let mut circuit = Circuit::new(propane(), branches, 20.0);
    circuit.hold(&end("suction"), cycle.low_pressure, cycle.suction_enthalpy);
    circuit.hold(&end("liquid"), cycle.high_pressure, cycle.liquid_enthalpy);
    set_speed(&mut circuit, "compressor", 1.0);

    // The valve is set until the evaporator gets as much as the compressor takes, and the
    // air until the gas leaves with the superheat of the cycle.
    let (mut opening, mut air) = (0.5, cycle.evaporating_temperature + 8.0);
    let mut heat = 0.0;
    let last = Place::Inside(part_id("evaporator"), SECTIONS - 1);
    let wanted = cycle.evaporating_temperature + cycle.superheat;
    for _ in 0..steps_in(HOUR) {
        let through = circuit.flow(&part_id("valve")).expect("it exists");
        let drawn = circuit.flow(&part_id("compressor")).expect("it exists");
        opening += 0.02 * (drawn - through) / flow;
        let leaving = circuit.state(&last).expect("it exists").temperature;
        air += 0.001 * (wanted - leaving);
        set_opening(&mut circuit, "valve", opening);
        heat = blow(&mut circuit, "evaporator", 1006.0, air);
        blow(&mut circuit, "condenser", 2012.0, 25.0);
        circuit.step();
        assert_is_possible(&circuit);
    }
    let found = circuit.flow(&part_id("compressor")).expect("it exists");
    println!(
        "flow {found} {flow}, cooling {heat} {cooling}, power {} {power}",
        circuit.power()
    );
    assert_near(
        "low pressure",
        state_at(&circuit, "cold").pressure,
        cycle.low_pressure,
        0.01,
    );
    let high = state_at(&circuit, "discharge").pressure;
    assert_near("high pressure", high, cycle.high_pressure, 0.01);
    assert_near("flow", found, flow, 0.01);
    assert_near("cooling", heat, cooling, 0.01);
    assert_near("power", circuit.power(), power, 0.01);
    assert_near("efficiency", heat / circuit.power(), cooling / power, 0.01);
}

/// One way to run the [`cooling_plant`].
#[derive(Clone, Copy)]
struct Conditions {
    /// The air at the evaporators and at the condenser, in °C.
    cold_side: f64,
    warm_side: f64,
    /// The air through them, in W/K.
    evaporator_air: f64,
    condenser_air: f64,
    /// The opening of the first valve while a compressor runs, and of both when none does.
    opening: f64,
    opening_at_rest: f64,
    receiver: Receiver,
}

const NORMAL: Conditions = Conditions {
    cold_side: 2.0,
    warm_side: 25.0,
    evaporator_air: 1006.0,
    condenser_air: 2012.0,
    opening: 0.5,
    opening_at_rest: 0.0,
    receiver: RECEIVER,
};

/// Heat in one step or in many, in J.
#[derive(Clone, Copy, Debug, Default)]
struct Heat {
    taken: f64,
    given: f64,
    electricity: f64,
}

/// Takes one step with both compressors, one or none, in turns that repeat every 480 s.
fn run_in_turns(circuit: &mut Circuit, step: u64, it: &Conditions) -> Heat {
    let seconds = (step as f64 * STEP.as_secs_f64()) % 480.0;
    let (first, second) = (seconds < 240.0, seconds < 120.0);
    set_speed(circuit, "compressor-1", if first { 1.0 } else { 0.0 });
    set_speed(circuit, "compressor-2", if second { 1.0 } else { 0.0 });
    let openings = if first {
        [it.opening, it.opening * 0.5]
    } else {
        [it.opening_at_rest; 2]
    };
    set_opening(circuit, "valve-1", openings[0]);
    set_opening(circuit, "valve-2", openings[1]);
    let taken = blow(circuit, "evaporator-1", it.evaporator_air, it.cold_side)
        + blow(circuit, "evaporator-2", it.evaporator_air, it.cold_side);
    let given = -blow(circuit, "condenser", it.condenser_air, it.warm_side);
    circuit.step();
    let seconds = STEP.as_secs_f64();
    Heat {
        taken: taken * seconds,
        given: given * seconds,
        electricity: circuit.power() * seconds,
    }
}

/// Heat out is heat in plus the power of the compressors.
#[test]
fn heat_adds_up_over_an_hour_with_starts_and_stops() {
    let mut circuit = cooling_plant(RECEIVER);
    let turn = steps_in(Duration::from_secs(480));
    // After some turns, each one is as the one before, and nothing more is stored.
    let first = 10 * turn;
    let last = first + steps_in(HOUR).next_multiple_of(turn);
    let mut balance = Balance::default();
    let mut sum = Heat::default();
    for step in 0..last {
        let heat = run_in_turns(&mut circuit, step, &NORMAL);
        if step >= first {
            sum.taken += heat.taken;
            sum.given += heat.given;
            sum.electricity += heat.electricity;
        }
        balance.record(&Alone(&circuit, heat));
        assert_is_possible(&circuit);
    }
    println!("{sum:?}");
    assert!(sum.electricity > 2e6 && sum.taken > 1e7, "{sum:?}");
    assert_near("heat out", sum.given, sum.taken + sum.electricity, 0.005);
    // With what is stored, it adds up from the first step, and far more closely.
    balance
        .check(1e-6)
        .unwrap_or_else(|wrong| panic!("{wrong:?}"));
}

/// A circuit without a building, and the heat that air gave and took in the last step.
struct Alone<'a>(&'a Circuit, Heat);

impl Balanced for Alone<'_> {
    fn heat_reports(&self) -> Vec<HeatReport> {
        let Self(circuit, heat) = self;
        let seconds = STEP.as_secs_f64();
        let air = HeatReport::new("air", 0.0)
            .heat_in(Side::Outside, heat.taken / seconds)
            .heat_out(Side::Part, heat.taken / seconds)
            .heat_in(Side::Part, heat.given / seconds)
            .heat_out(Side::Outside, heat.given / seconds);
        vec![circuit.heat_report("circuit"), air]
    }
}

/// Some hard ways to run a circuit.
const CONDITIONS: [(&str, Conditions); 12] = [
    ("normal", NORMAL),
    (
        "valves wide open",
        Conditions {
            opening: 1.0,
            ..NORMAL
        },
    ),
    (
        "valves shut",
        Conditions {
            opening: 0.0,
            ..NORMAL
        },
    ),
    (
        "valves open at rest",
        Conditions {
            opening_at_rest: 0.5,
            ..NORMAL
        },
    ),
    (
        "no air at the condenser",
        Conditions {
            condenser_air: 0.0,
            ..NORMAL
        },
    ),
    (
        "no air at the evaporators",
        Conditions {
            evaporator_air: 0.0,
            ..NORMAL
        },
    ),
    (
        "cold everywhere",
        Conditions {
            cold_side: -30.0,
            warm_side: -30.0,
            opening_at_rest: 0.3,
            ..NORMAL
        },
    ),
    (
        "hot everywhere",
        Conditions {
            cold_side: 60.0,
            warm_side: 60.0,
            ..NORMAL
        },
    ),
    (
        "far too hot at the condenser",
        Conditions {
            warm_side: 90.0,
            ..NORMAL
        },
    ),
    (
        "warmer at the evaporators",
        Conditions {
            cold_side: 40.0,
            warm_side: -10.0,
            opening_at_rest: 1.0,
            ..NORMAL
        },
    ),
    (
        "hardly any refrigerant",
        Conditions {
            receiver: Receiver {
                charge: 0.1,
                ..RECEIVER
            },
            ..NORMAL
        },
    ),
    (
        "a full receiver",
        Conditions {
            opening: 1.0,
            receiver: Receiver {
                volume: 0.0018,
                charge: 0.8,
            },
            ..NORMAL
        },
    ),
];

#[test]
fn starts_and_stops_never_give_impossible_values() {
    std::thread::scope(|scope| {
        for (name, conditions) in CONDITIONS {
            scope.spawn(move || {
                println!("{name}");
                let mut circuit = cooling_plant(conditions.receiver);
                let mass = circuit.mass();
                let mut balance = Balance::default();
                for step in 0..steps_in(Duration::from_secs(1440)) {
                    let heat = run_in_turns(&mut circuit, step, &conditions);
                    balance.record(&Alone(&circuit, heat));
                    assert_is_possible(&circuit);
                }
                assert_near(name, circuit.mass(), mass, 1e-9);
                let result = balance.check(1e-6);
                result.unwrap_or_else(|wrong| panic!("{name}: {wrong:?}"));
            });
        }
    });
}

/// The pressures become equal again, and the heat exchangers as warm as the air. Nothing
/// cools the gas in the pipes.
#[test]
fn a_circuit_at_rest_comes_to_rest() {
    let mut circuit = cooling_plant(RECEIVER);
    let same = Conditions {
        cold_side: 20.0,
        warm_side: 20.0,
        opening_at_rest: 1.0,
        ..NORMAL
    };
    for step in 0..steps_in(Duration::from_secs(230)) {
        run_in_turns(&mut circuit, step, &same);
    }
    assert!(
        state_at(&circuit, "discharge").pressure > 2.0 * state_at(&circuit, "suction").pressure
    );
    // A step in the middle of the time in which both compressors rest.
    let resting = steps_in(Duration::from_secs(300));
    for _ in 0..steps_in(2 * HOUR) {
        run_in_turns(&mut circuit, resting, &same);
        assert_is_possible(&circuit);
    }
    assert!(circuit.power() == 0.0);
    let boiling = propane().boiling_pressure(20.0).expect("it boils then");
    for (place, state) in circuit.states() {
        assert!(
            !matches!(place, Place::Inside(..)) || (state.temperature - 20.0).abs() < 0.5,
            "{place:?}: {state:?}"
        );
        assert!(
            (state.pressure / boiling - 1.0).abs() < 0.02,
            "{place:?}: {state:?}"
        );
    }
    for branch in circuit.branches() {
        let flow = circuit.flow(&branch.id).expect("it exists");
        assert!(flow.abs() < 1e-4, "{:?}: {flow} kg/s", branch.id);
    }
}

/// The diagram and the 3D view show the state everywhere.
#[test]
fn every_place_has_a_state_that_fits_the_cycle() {
    let mut circuit = cooling_plant(RECEIVER);
    for _ in 0..steps_in(Duration::from_secs(1800)) {
        run_in_turns(&mut circuit, 0, &NORMAL);
    }
    let inside = |part: &str, section| {
        let place = Place::Inside(part_id(part), section);
        *circuit.state(&place).expect("the place exists")
    };
    assert_eq!(circuit.states().count(), 9 + 3 * SECTIONS + 1);

    let (hot, liquid) = (
        state_at(&circuit, "discharge"),
        state_at(&circuit, "liquid"),
    );
    let (cold, gas) = (state_at(&circuit, "cold-1"), state_at(&circuit, "suction"));
    assert_eq!(hot.phase, Phase::Gas);
    assert!(hot.temperature > 50.0, "{hot:?}");
    assert!(liquid.gas_share < 0.05, "{liquid:?}");
    assert!((25.0..45.0).contains(&liquid.temperature), "{liquid:?}");
    assert_eq!(cold.phase, Phase::Mixture);
    assert!(cold.temperature < 2.0, "{cold:?}");
    assert!(gas.pressure < cold.pressure && cold.pressure < liquid.pressure);
    // The refrigerant condenses on its way in one and boils in the other.
    let shares = |part| (0..SECTIONS).map(move |it| inside(part, it).gas_share);
    assert!(shares("condenser").is_sorted_by(|a, b| a >= b));
    assert!(shares("evaporator-1").is_sorted());
    let through: f64 = ["valve-1", "valve-2"]
        .iter()
        .map(|it| circuit.flow(&part_id(it)).expect("it exists"))
        .sum();
    let drawn: f64 = ["compressor-1", "compressor-2"]
        .iter()
        .map(|it| circuit.flow(&part_id(it)).expect("it exists"))
        .sum();
    assert_near("flow", through, drawn, 0.01);
}

/// A heat exchanger of water works as one of air, and a heavier one responds more slowly.
#[test]
fn heat_exchangers_respond_slowly() {
    let steps_until_cold = |around, water_mass: f64| {
        let size = HeatExchangerSize {
            around,
            water_mass,
            ..EVAPORATOR
        };
        let branches = vec![
            branch("valve", "liquid", "cold", valve()),
            branch("evaporator", "cold", "suction", exchanger(size)),
        ];
        let mut circuit = Circuit::new(propane(), branches, 20.0);
        let refrigerant = propane();
        let low = refrigerant.boiling_pressure(-6.0).expect("it boils");
        let high = refrigerant.boiling_pressure(38.0).expect("it boils");
        let near = refrigerant.saturation(low);
        circuit.hold(&end("suction"), low, near.gas_enthalpy);
        circuit.hold(&end("liquid"), high, refrigerant.enthalpy_at(high, 33.0));
        set_opening(&mut circuit, "valve", 0.5);
        let mut heats = Vec::new();
        for _ in 0..steps_in(HOUR) {
            // First the heat of the metal goes into the refrigerant.
            heats.push(blow(&mut circuit, "evaporator", 1006.0, 2.0));
            circuit.step();
            assert_is_possible(&circuit);
        }
        let last = heats[heats.len() - 1];
        assert!((4000.0..6000.0).contains(&last), "{around:?}: {last} W");
        heats
            .iter()
            .position(|it| *it > 0.9 * last)
            .expect("it gets there")
    };
    let light = steps_until_cold(Around::Air, 0.0);
    let heavy = steps_until_cold(Around::Air, 5.0);
    println!("{light} {heavy}");
    assert!(
        light > steps_in(Duration::from_secs(10)) as usize,
        "{light} steps"
    );
    assert!(heavy > 2 * light, "{heavy} and {light} steps");
    steps_until_cold(Around::Water, 5.0);
}

/// Changes while it runs: the parts that stay keep their state.
#[test]
fn a_changed_circuit_goes_on_where_it_was() {
    let mut circuit = cooling_plant(RECEIVER);
    for step in 0..steps_in(Duration::from_secs(200)) {
        run_in_turns(&mut circuit, step, &NORMAL);
    }
    let mut same = cooling_plant(RECEIVER);
    same.continue_from(std::slice::from_ref(&circuit), |_| true);
    for (place, state) in circuit.states() {
        assert_eq!(same.state(place), Some(state), "{place:?}");
    }
    assert_near("mass", same.mass(), circuit.mass(), 1e-12);

    // More refrigerant and a larger receiver.
    let larger = Receiver {
        volume: 0.012,
        charge: 4.0,
    };
    let mut changed = cooling_plant(larger);
    changed.continue_from(std::slice::from_ref(&circuit), |_| true);
    assert_near("mass", changed.mass() - circuit.mass(), 1.5, 0.05);
    for port in ["suction", "discharge", "liquid"] {
        assert_eq!(state_at(&changed, port), state_at(&circuit, port));
    }
    let mut balance = Balance::default();
    balance.record(&Alone(&circuit, Heat::default()));
    for step in 400..steps_in(Duration::from_secs(600)) {
        let heat = run_in_turns(&mut changed, step, &NORMAL);
        balance.record(&Alone(&changed, heat));
        assert_is_possible(&changed);
    }
    balance
        .check(1e-6)
        .unwrap_or_else(|wrong| panic!("{wrong:?}"));
}

#[test]
fn a_receiver_can_be_too_full() {
    assert_eq!(RECEIVER.check(&propane()), Ok(()));
    let too_full = Receiver {
        charge: 4.0,
        ..RECEIVER
    };
    let error = too_full.check(&propane()).expect_err("it does not fit");
    // 0.9 of 8 l, with 0.5 kg in each.
    assert!((3.5..3.7).contains(&error.most), "{error}");
}

/// A receiver with an outlet for gas. Everything around it is held.
fn receiver_with_gas_outlet() -> Circuit {
    let branches = vec![
        branch("feed", "source", "inlet", valve()),
        branch("receiver", "inlet", "liquid", Part::Receiver(RECEIVER)),
        branch("gas-outlet", "inlet", "gas", Part::GasOutlet),
        branch("gas-valve", "gas", "gas-sink", valve()),
        branch("liquid-valve", "liquid", "liquid-sink", valve()),
    ];
    let mut circuit = Circuit::new(propane(), branches, 20.0);
    let near = circuit.refrigerant().saturation(12e5);
    let mixture = 0.8 * near.liquid_enthalpy + 0.2 * near.gas_enthalpy;
    circuit.hold(&end("source"), 12e5, mixture);
    for sink in ["gas-sink", "liquid-sink"] {
        circuit.hold(&end(sink), 5e5, near.gas_enthalpy);
    }
    circuit
}

#[test]
fn a_gas_outlet_lets_out_gas_while_liquid_leaves_below() {
    let mut circuit = receiver_with_gas_outlet();
    set_opening(&mut circuit, "feed", 0.6);
    set_opening(&mut circuit, "gas-valve", 0.3);
    set_opening(&mut circuit, "liquid-valve", 0.2);
    let mut balance = Balance::default();
    balance.record(&Alone(&circuit, Heat::default()));
    for _ in 0..steps_in(Duration::from_secs(120)) {
        circuit.step();
        balance.record(&Alone(&circuit, Heat::default()));
        assert_is_possible(&circuit);
    }
    let inside = Place::Inside(part_id("receiver"), 0);
    let inside = *circuit.state(&inside).expect("it exists");
    assert_eq!(inside.phase, Phase::Mixture);
    let near = circuit.refrigerant().saturation(inside.pressure);
    let latent = near.gas_enthalpy - near.liquid_enthalpy;
    let gas = (state_at(&circuit, "gas").enthalpy - near.liquid_enthalpy) / latent;
    let liquid = (state_at(&circuit, "liquid").enthalpy - near.liquid_enthalpy) / latent;
    println!("share of gas: {gas} above, {liquid} below");
    assert!((gas - 1.0).abs() < 0.01 && liquid.abs() < 0.01);
    assert!(circuit.flow(&part_id("gas-outlet")).expect("it exists") > 0.0);
    balance
        .check(1e-6)
        .unwrap_or_else(|wrong| panic!("{wrong:?}"));
}

#[test]
#[should_panic(expected = "a gas outlet must begin where one receiver begins")]
fn a_gas_outlet_needs_a_receiver() {
    let branches = vec![branch("gas-outlet", "inlet", "gas", Part::GasOutlet)];
    Circuit::new(propane(), branches, 20.0);
}

/// Hot gas is cooled at a pressure that slowly rises from below the critical one to above it.
/// Nothing condenses any more then, but the heat must not change at once.
#[test]
fn a_heat_exchanger_has_no_jump_at_the_critical_pressure() {
    let refrigerant = refrigerant("carbon-dioxide");
    let critical = refrigerant.critical().pressure;
    let size = HeatExchangerSize {
        around: Around::Air,
        power: 20_000.0,
        capacity_flow: 4000.0,
        entering: 3.0,
        refrigerant: 10.0,
        pressure_drop: 50_000.0,
        volume: 0.008,
        metal_mass: 40.0,
        water_mass: 0.0,
    };
    let cooler = HeatExchanger::new(size, &refrigerant, 20.0).expect("it can be built");
    let branches = vec![
        branch(
            "cooler",
            "hot",
            "cooled",
            Part::HeatExchanger(Box::new(cooler)),
        ),
        branch("valve", "cooled", "sink", valve()),
    ];
    let mut circuit = Circuit::new(Arc::clone(&refrigerant), branches, 20.0);
    circuit.hold(
        &end("sink"),
        40e5,
        refrigerant.saturation(40e5).gas_enthalpy,
    );
    set_opening(&mut circuit, "valve", 0.5);
    let mut heats = Vec::new();
    for step in 0..=80 {
        let pressure = critical * (0.96 + 0.001 * f64::from(step));
        let gas = refrigerant.enthalpy_at(pressure, 100.0);
        circuit.hold(&end("hot"), pressure, gas);
        let mut heat = 0.0;
        for _ in 0..steps_in(Duration::from_secs(if step == 0 { 1200 } else { 60 })) {
            heat = -blow(&mut circuit, "cooler", 4000.0, 24.0);
            circuit.step();
            assert_is_possible(&circuit);
        }
        heats.push(heat);
    }
    let largest = heats.windows(2).map(|it| (it[1] / it[0] - 1.0).abs());
    let largest = largest.fold(0.0, f64::max);
    println!("from {} to {} W, {largest} at most", heats[0], heats[80]);
    assert!(largest < 0.03, "{heats:?}");
    assert!((heats[80] / heats[0] - 1.0).abs() < 0.5, "{heats:?}");
}

/// The next refrigerant must need nothing but its table.
#[test]
fn no_part_depends_on_one_refrigerant() {
    let physics = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/physics");
    let mut files = vec![physics.join("refrigerant.rs")];
    for file in fs::read_dir(physics.join("refrigerant")).expect("the folder exists") {
        files.push(file.expect("it can be read").path());
    }
    assert!(files.len() > 6, "{files:?}");
    let names = ["propane", "carbon-dioxide"].map(|it| {
        let table: serde_json::Value = serde_json::from_str(&table_of(it)).expect("it is JSON");
        ["name", "designation"].map(|it| table[it].as_str().expect("a text").to_lowercase())
    });
    let names = names.concat();
    for file in files {
        let text = fs::read_to_string(&file)
            .expect("it can be read")
            .to_lowercase();
        for name in names
            .iter()
            .map(String::as_str)
            .chain(["include_str", ".json"])
        {
            assert!(!text.contains(name), "{} mentions {name}", file.display());
        }
    }
}
