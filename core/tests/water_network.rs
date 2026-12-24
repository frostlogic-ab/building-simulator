//! Pressure, flow and temperature of the water, and the parts it passes.

mod common;
#[path = "common/heating_network.rs"]
mod heating_network;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, Moment, STEP, Simulated, steps_in};
use bsim_core::equipment::{Library, library, load};
use bsim_core::model::connection::End;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Problem, file};
use bsim_core::physics::balance::{Balanced, HeatReport, Side};
use bsim_core::physics::media::{WATER_DENSITY, WATER_HEAT_CAPACITY, Water};
use bsim_core::physics::water_network::{
    Branch, BranchId, LITRE_PER_SECOND, Part, Pump, PumpSize, Surroundings, WaterNetwork,
};
use bsim_core::points::PointId;
use bsim_core::random::Random;
use bsim_core::simulation::{Command, Request, Simulation};
use chrono::NaiveDate;
use common::assert_balance;
use heating_network::{
    LOAD_FLOW, START, balancing_valve, branch, control_valve, exchanger, hand_valve, heat_source,
    heating_network, id, part_id, pipe, place, pump, set_pump, set_valve, valve_name, vessel,
};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

/// Mass must be conserved in each junction within this share: 0.01%.
const MASS_TOLERANCE: f64 = 1e-4;
const HOUR: Duration = Duration::from_secs(3600);
const MINUTE: Duration = Duration::from_secs(60);

/// Takes one step, and checks that there is a solution in which mass is conserved.
#[track_caller]
fn step(network: &mut WaterNetwork) {
    let outcome = network.begin_step();
    network.end_step();
    assert!(outcome.is_solved(), "{outcome:?}");
    assert_mass_is_conserved(network);
}

/// Adds up the flows in and out of every junction.
#[track_caller]
fn assert_mass_is_conserved(network: &WaterNetwork) {
    let mut junctions: BTreeMap<&End, (f64, f64)> = BTreeMap::new();
    for (branch, flow) in network.flows() {
        assert!(flow.is_finite(), "{:?}: {flow}", branch.id);
        let (from, to) = if flow < 0.0 {
            (&branch.to, &branch.from)
        } else {
            (&branch.from, &branch.to)
        };
        junctions.entry(from).or_default().1 += flow.abs();
        junctions.entry(to).or_default().0 += flow.abs();
    }
    for (junction, (inward, outward)) in junctions {
        // One millionth of a gram per second is still water.
        let allowed = MASS_TOLERANCE * inward.max(outward) + 1e-9;
        let missing = (inward - outward).abs();
        assert!(
            missing <= allowed,
            "{junction:?}: {inward} kg/s in, {outward} kg/s out"
        );
    }
}

fn flow(network: &WaterNetwork, name: &str) -> f64 {
    network.flow(&part_id(name)).expect("the branch exists")
}

fn pressure(network: &WaterNetwork, name: &str) -> f64 {
    network.pressure(&place(name)).expect("the place exists")
}

fn temperature(network: &WaterNetwork, name: &str) -> f64 {
    network.temperature(network.find(&place(name)).expect("the place exists"))
}

fn set_source(network: &mut WaterNetwork, temperature: f64) {
    match network.part_mut(&part_id("source")) {
        Some(Part::HeatSource(source)) => source.supply_temperature = temperature,
        other => panic!("the source is {other:?}"),
    }
}

#[track_caller]
fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    let off = (actual - expected).abs();
    assert!(
        off <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

/// A network with loads that each cool their water, on a clock.
struct Circuit {
    network: WaterNetwork,
    loads: Vec<Load>,
    /// Called before each step, with its number.
    change: fn(&mut WaterNetwork, u64),
}

/// A lump of metal with the water in it, which gives heat to a place of 20 °C.
struct Load {
    id: BranchId,
    /// J/K.
    capacity: f64,
    /// W/K.
    conductance: f64,
    temperature: f64,
    entered: Water,
    given: f64,
}

impl Load {
    fn new(name: &str) -> Self {
        Self {
            id: part_id(name),
            capacity: 25_000.0,
            conductance: 33.0,
            temperature: START,
            entered: Water::default(),
            given: 0.0,
        }
    }

    fn step(&mut self, water: Water) -> f64 {
        let seconds = STEP.as_secs_f64();
        let keep = self.capacity / seconds;
        let heat = keep * self.temperature + water.heat() + self.conductance * 20.0;
        self.temperature = heat / (keep + water.capacity_flow() + self.conductance);
        self.entered = water;
        self.given = self.conductance * (self.temperature - 20.0);
        self.temperature
    }

    fn heat_report(&self) -> HeatReport {
        let left = Water {
            temperature: self.temperature,
            ..self.entered
        };
        HeatReport::new(format!("{:?}", self.id), self.capacity * self.temperature)
            .heat_in(Side::Part, self.entered.heat())
            .heat_out(Side::Part, left.heat())
            .heat_out(Side::Outside, self.given)
    }
}

impl Circuit {
    fn start(
        network: WaterNetwork,
        loads: &[&str],
        change: fn(&mut WaterNetwork, u64),
    ) -> Clock<Self> {
        let date = NaiveDate::from_ymd_opt(2026, 1, 12).expect("a date");
        let circuit = Self {
            network,
            loads: loads.iter().map(|it| Load::new(it)).collect(),
            change,
        };
        Clock::new(circuit, date.and_hms_opt(0, 0, 0).expect("a time"), 1)
    }
}

impl Simulated for Circuit {
    type Command = ();

    fn apply(&mut self, _: Moment, _: u64, (): ()) {}

    fn step(&mut self, now: Moment, _: &mut Random) {
        (self.change)(&mut self.network, now.step());
        let outcome = self.network.begin_step();
        assert!(outcome.is_solved(), "{outcome:?} in step {}", now.step());
        for load in &mut self.loads {
            let water = self.network.entering(&load.id).expect("the load exists");
            let leaving = load.step(water);
            self.network.set_leaving(&load.id, leaving);
        }
        self.network.end_step();
        assert_mass_is_conserved(&self.network);
    }
}

impl Balanced for Circuit {
    fn heat_reports(&self) -> Vec<HeatReport> {
        let loads = self.loads.iter().map(Load::heat_report);
        loads.chain(self.network.heat_reports()).collect()
    }
}

/// Three valves side by side, behind a pump and a pipe that all water passes.
fn three_valves() -> WaterNetwork {
    let mut branches = vec![
        branch("pump", "return", "after-pump", pump(0.3, 40_000.0)),
        branch("main", "after-pump", "supply", pipe(20.0, 20.0)),
        branch("vessel", "return", "inside-vessel", vessel(0.02)),
    ];
    for number in 1..=3 {
        let valve = control_valve(0.1, 10_000.0);
        branches.push(branch(
            &format!("valve-{number}"),
            "supply",
            "return",
            valve,
        ));
    }
    WaterNetwork::new(branches, START)
}

/// A heat source that sends water through a pipe, a hand valve and a pipe back.
fn long_pipe(length: f64, diameter: f64, pressure: f64) -> WaterNetwork {
    WaterNetwork::new(
        vec![
            branch("source", "return", "supply", heat_source(START, pressure)),
            branch("pipe", "supply", "end", pipe(length, diameter)),
            branch("valve", "end", "after-valve", hand_valve(0.2, 5000.0)),
            branch("back", "after-valve", "return", pipe(5.0, 25.0)),
        ],
        START,
    )
}

// The flow.

#[test]
fn closing_one_of_three_parallel_valves_raises_the_flow_in_the_other_two() {
    let mut network = three_valves();
    step(&mut network);
    let valves = ["valve-1", "valve-2", "valve-3"];
    let before = valves.map(|it| flow(&network, it));
    assert_close(before[0], before[1], 1e-9);
    let mut last = before;
    for opening in [0.8, 0.6, 0.4, 0.2, 0.0] {
        set_valve(&mut network, "valve-1", opening);
        step(&mut network);
        let now = valves.map(|it| flow(&network, it));
        assert!(now[0] < last[0], "{now:?} after {last:?}");
        assert!(now[1] > last[1], "{now:?} after {last:?}");
        assert!(now[2] > last[2], "{now:?} after {last:?}");
        last = now;
    }
    assert_eq!(last[0], 0.0);
    assert!(last[1] > 1.1 * before[1], "{last:?} after {before:?}");
    // The pump gives less in all.
    assert!(last.iter().sum::<f64>() < before.iter().sum::<f64>());

    set_valve(&mut network, "valve-1", 1.0);
    step(&mut network);
    for (valve, before) in valves.iter().zip(before) {
        assert_close(flow(&network, valve), before, 1e-6);
    }
}

#[test]
fn mass_is_conserved_while_everything_moves() {
    const LOADS: usize = 39;
    let mut network = heating_network(LOADS);
    assert_eq!(network.flows().count(), 200);
    for number in 0..480_usize {
        let position = |number: usize| ((number % 240) as f64 / 120.0 - 1.0).abs();
        set_pump(&mut network, position(number / 2));
        for load in 0..LOADS {
            set_valve(
                &mut network,
                &valve_name(load),
                position(number + 11 * load),
            );
        }
        step(&mut network);
    }
}

#[test]
fn every_load_gets_about_the_flow_it_is_built_for() {
    let mut network = heating_network(10);
    step(&mut network);
    for load in 0..10 {
        let flow = flow(&network, &format!("load-{load}"));
        assert!((0.8..2.5).contains(&(flow / LOAD_FLOW)), "{load}: {flow}");
    }
    // Those far away get less.
    assert!(flow(&network, "load-9") < flow(&network, "load-0"));
}

#[test]
fn a_stopped_pump_has_a_solution() {
    // Without a heat source, nothing else moves the water.
    let mut network = three_valves();
    step(&mut network);
    assert!(flow(&network, "pump") > 0.1);
    set_pump(&mut network, 0.0);
    step(&mut network);
    for (branch, flow) in network.flows() {
        assert_close(flow, 0.0, 1e-6);
        assert!(flow.is_finite(), "{:?}", branch.id);
    }
    // The vessel feels that the pump has warmed the water a little.
    assert_close(pressure(&network, "supply"), 100_000.0, 1.0);
    // From the beginning too.
    let mut network = three_valves();
    set_pump(&mut network, 0.0);
    step(&mut network);
    assert_eq!(flow(&network, "pump"), 0.0);
}

/// A pump that stands still is only in the way.
#[test]
fn water_is_pushed_through_a_stopped_pump() {
    let mut network = heating_network(3);
    step(&mut network);
    let with = flow(&network, "pump");
    set_pump(&mut network, 0.0);
    step(&mut network);
    let without = flow(&network, "pump");
    assert!(without > 0.1 * with && without < 0.9 * with, "{without}");
    let drop = network.pressure_drop(&part_id("pump")).expect("a pump");
    assert!(drop > 0.0, "{drop}");
}

#[test]
fn a_network_where_everything_is_shut_has_a_solution() {
    let mut network = three_valves();
    step(&mut network);
    for speed in [1.0, 0.3, 0.0] {
        set_pump(&mut network, speed);
        for number in 1..=3 {
            set_valve(&mut network, &format!("valve-{number}"), 0.0);
        }
        step(&mut network);
        for (branch, flow) in network.flows() {
            assert_close(flow, 0.0, 1e-9);
            assert!(flow.is_finite(), "{:?}", branch.id);
        }
        // The pump presses against the shut valves.
        let gives = 1.5 * 40_000.0 * speed * speed;
        assert_close(pressure(&network, "supply"), 100_000.0 + gives, 1.0);
        assert_close(pressure(&network, "return"), 100_000.0, 1.0);
    }

    // Also where nothing holds the pressure.
    let mut network = WaterNetwork::new(
        vec![
            branch("first", "a", "b", hand_valve(0.1, 1000.0)),
            branch("pipe", "b", "c", pipe(5.0, 20.0)),
            branch("second", "c", "a", hand_valve(0.1, 1000.0)),
        ],
        START,
    );
    set_valve(&mut network, "first", 0.0);
    set_valve(&mut network, "second", 0.0);
    step(&mut network);
    assert!(network.flows().all(|(_, flow)| flow == 0.0));
}

/// Each circuit must be the same as when it is alone.
#[test]
fn several_circuits_do_not_touch_each_other() {
    let renamed = |network: &WaterNetwork, name: &str| -> Vec<Branch> {
        let at = |end: &End| End {
            id: id(name),
            port: end.port.clone(),
        };
        let branches = network.flows().map(|(it, _)| Branch {
            id: match &it.id {
                BranchId::Inside { part, path, .. } => BranchId::Inside {
                    equipment: id(name),
                    part: part.clone(),
                    path: path.clone(),
                },
                other => panic!("{other:?}"),
            },
            from: at(&it.from),
            to: at(&it.to),
            part: it.part.clone(),
        });
        branches.collect()
    };
    let circuits = [("one", heating_network(3)), ("two", three_valves())];
    let mut alone: Vec<_> = circuits
        .iter()
        .map(|(name, it)| (*name, WaterNetwork::new(renamed(it, name), START)))
        .collect();
    let branches = circuits.iter().flat_map(|(name, it)| renamed(it, name));
    let mut together = WaterNetwork::new(branches.collect(), START);

    let pump_of_two = BranchId::Inside {
        equipment: id("two"),
        part: id("pump"),
        path: id("water"),
    };
    for number in 0..600 {
        // Halfway, the pump of one of them stops.
        if number == 300 {
            for network in [&mut together, &mut alone[1].1] {
                let Some(Part::Pump(pump)) = network.part_mut(&pump_of_two) else {
                    panic!("there is a pump");
                };
                pump.set_speed(0.0);
            }
        }
        step(&mut together);
        for (_, network) in &mut alone {
            step(network);
            for (branch, flow) in network.flows() {
                let same = together.flow(&branch.id).expect("the same branch");
                assert_close(same, flow, 1e-6);
                let of = |it: &WaterNetwork| {
                    (
                        it.temperature(it.find(&branch.from).expect("a place")),
                        it.pressure(&branch.from).expect("a place"),
                    )
                };
                assert_close(of(&together).0, of(network).0, 0.01);
                assert_close(of(&together).1, of(network).1, 0.01);
            }
        }
    }
}

/// The solution may not depend on where the solver starts. This also tries many
/// networks that nobody would build.
#[test]
fn random_networks_have_one_solution() {
    let mut random = Random::new(1);
    let mut between = |low: f64, high: f64| low + (high - low) * random.next_f64();
    for _ in 0..300 {
        let places = between(2.0, 15.0) as usize;
        let mut branches = Vec::new();
        for number in 0..2 * places {
            // The first ones join most places with one before them. The rest can
            // leave a place alone, or more circuits than one.
            let (from, to) = if number + 1 < places && between(0.0, 1.0) < 0.9 {
                (between(0.0, number as f64 + 1.0) as usize, number + 1)
            } else {
                let mut any = || between(0.0, places as f64) as usize;
                (any(), any())
            };
            let flow = 10_f64.powf(between(-2.0, 1.0));
            let pressure = between(100.0, 100_000.0);
            let part = match between(0.0, 6.0) as u32 {
                0 => pump(flow, pressure),
                1 => control_valve(flow, pressure),
                2 => hand_valve(flow, pressure),
                3 => balancing_valve(flow, pressure),
                4 => exchanger(flow, pressure, 1.0),
                _ => pipe(between(0.1, 50.0), between(10.0, 200.0)),
            };
            let place = |number: usize| format!("place-{number}");
            let name = format!("part-{number}");
            branches.push(branch(&name, &place(from), &place(to), part));
        }
        let ids: Vec<_> = branches.iter().map(|it| it.id.clone()).collect();
        let mut network = WaterNetwork::new(branches, START);
        let mut positions = || -> Vec<f64> {
            let any = |_: &BranchId| between(-0.3, 1.2).clamp(0.0, 1.0);
            ids.iter().map(any).collect()
        };
        let set_all = |network: &mut WaterNetwork, positions: &[f64]| {
            for (id, position) in ids.iter().zip(positions) {
                match network.part_mut(id) {
                    Some(Part::Pump(pump)) => pump.set_speed(*position),
                    Some(Part::Valve(valve)) => valve.set_opening(*position),
                    _ => {}
                }
            }
        };
        let (here, there) = (positions(), positions());
        set_all(&mut network, &here);
        step(&mut network);
        let first: Vec<_> = network.flows().map(|(_, flow)| flow).collect();
        // Somewhere else, and back again.
        set_all(&mut network, &there);
        step(&mut network);
        set_all(&mut network, &here);
        step(&mut network);
        for (first, (_, second)) in first.iter().zip(network.flows()) {
            assert_close(second, *first, 1e-5 * first.abs() + 1e-5);
        }
    }
}

// The temperature.

/// The volume of a pipe divided by the flow is the time that a change takes.
#[test]
fn a_change_of_temperature_reaches_the_end_after_volume_divided_by_flow() {
    for (length, pressure) in [(3.0, 2000.0), (12.0, 10_000.0), (40.0, 500.0)] {
        let mut network = long_pipe(length, 25.0, pressure);
        for _ in 0..10 {
            step(&mut network);
        }
        let flow = flow(&network, "pipe");
        assert!(flow > 0.0);
        let volume = std::f64::consts::PI * 0.025_f64.powi(2) / 4.0 * length;
        let seconds = volume / (flow / WATER_DENSITY);

        set_source(&mut network, 60.0);
        let mut steps = 0;
        // Until half of the change is there.
        while temperature(&network, "end") < 40.0 {
            step(&mut network);
            steps += 1;
            assert!(steps < 100_000, "it never arrives");
        }
        let taken = f64::from(steps) * STEP.as_secs_f64();
        assert_close(taken, seconds, STEP.as_secs_f64());
        // Nothing comes early, and all of it comes at once.
        step(&mut network);
        assert!(temperature(&network, "end") > 58.0);
    }
}

#[test]
fn nothing_reaches_the_end_of_the_pipe_early() {
    let mut network = long_pipe(12.0, 25.0, 2000.0);
    step(&mut network);
    let mass = match network.part(&part_id("pipe")) {
        Some(Part::Pipe(pipe)) => pipe.mass(),
        other => panic!("the pipe is {other:?}"),
    };
    let steps = (mass / (flow(&network, "pipe") * STEP.as_secs_f64())) as usize;
    set_source(&mut network, 60.0);
    assert!(steps > 10);
    for _ in 0..steps {
        step(&mut network);
        assert_close(temperature(&network, "end"), START, 1e-6);
    }
}

/// Also when it turns round, the water keeps its order.
#[test]
fn water_that_turns_round_comes_back_as_it_was() {
    let mut network = WaterNetwork::new(
        vec![
            branch("there", "cold", "a", pump(0.1, 5000.0)),
            branch("pipe", "a", "b", pipe(20.0, 25.0)),
            branch("source", "b", "warm", heat_source(60.0, 0.001)),
            branch("back", "cold", "warm", pump(0.1, 5000.0)),
        ],
        START,
    );
    let set = |network: &mut WaterNetwork, name: &str, speed: f64| {
        let Some(Part::Pump(pump)) = network.part_mut(&part_id(name)) else {
            panic!("there is a pump");
        };
        pump.set_speed(speed);
    };
    // Backwards: warm water from the source enters at the end of the pipe.
    set(&mut network, "there", 0.0);
    for _ in 0..40 {
        step(&mut network);
    }
    assert!(flow(&network, "pipe") < 0.0);
    assert_close(temperature(&network, "a"), START, 0.5);
    let Some(Part::Pipe(pipe)) = network.part(&part_id("pipe")) else {
        panic!("there is a pipe");
    };
    let warmed = pipe.temperature();
    assert!(warmed > START + 1.0, "{warmed}");
    // And forwards. The warm water leaves first, where it came in.
    set(&mut network, "there", 1.0);
    set(&mut network, "back", 0.0);
    step(&mut network);
    assert!(flow(&network, "pipe") > 0.0);
    assert_close(temperature(&network, "b"), 60.0, 0.5);
}

/// By hand: what is left of the difference falls with e to the power of the
/// conductance divided by the heat that the flow carries.
#[test]
fn a_pipe_loses_heat_on_the_way() {
    let mut network = long_pipe(40.0, 25.0, 500.0);
    set_source(&mut network, 60.0);
    for _ in 0..4000 {
        step(&mut network);
    }
    let flow = flow(&network, "pipe");
    let (length, inner, outer) = (40.0, 0.025, 0.075_f64);
    let resistance = (outer / inner).ln() / (std::f64::consts::TAU * 0.037)
        + 1.0 / (std::f64::consts::PI * outer * 10.0);
    let left = (-length / resistance / (flow * WATER_HEAT_CAPACITY)).exp();
    let end = temperature(&network, "end");
    assert_close(end, 20.0 + 40.0 * left, 0.02);
    assert!(end < 59.9, "{end}");
    let lost = network.heat_lost(&part_id("pipe"));
    assert_close(lost, flow * WATER_HEAT_CAPACITY * (60.0 - end), 0.02 * lost);

    // Warmer around it, it loses less.
    let warm = Surroundings {
        temperature: 40.0,
        side: Side::Part,
    };
    network.set_surroundings(&part_id("pipe"), warm);
    step(&mut network);
    assert_close(network.heat_lost(&part_id("pipe")), lost / 2.0, 0.05 * lost);
}

#[test]
fn water_that_stands_still_cools() {
    let mut network = long_pipe(12.0, 25.0, 2000.0);
    set_source(&mut network, 60.0);
    for _ in 0..1000 {
        step(&mut network);
    }
    set_valve(&mut network, "valve", 0.0);
    let mut last = temperature(&network, "end");
    assert!(last > 59.0);
    for _ in 0..6 {
        for _ in 0..steps_in(HOUR) {
            step(&mut network);
        }
        let now = temperature(&network, "end");
        assert!(now < last - 1.0 && now > 20.0, "{now} after {last}");
        last = now;
    }
}

#[test]
fn heat_adds_up_while_everything_moves() {
    const LOADS: [&str; 8] = [
        "load-0", "load-1", "load-2", "load-3", "load-4", "load-5", "load-6", "load-7",
    ];
    let change = |network: &mut WaterNetwork, step: u64| {
        // Each phase takes 15 minutes.
        let phase = step / 1800;
        set_pump(network, if phase == 3 { 0.0 } else { 1.0 });
        set_source(network, if phase == 2 { 70.0 } else { 55.0 });
        for load in 0..LOADS.len() {
            let wave = ((step as f64 / 300.0 + load as f64).sin() + 1.0) / 2.0;
            let opening = match phase {
                0 | 3 => 1.0,
                4 => 0.0,
                _ => wave,
            };
            set_valve(network, &valve_name(load), opening);
        }
    };
    let mut clock = Circuit::start(heating_network(LOADS.len()), &LOADS, change);
    assert_balance(&mut clock, 2 * HOUR);
    // Not only because nothing happened.
    let circuit = clock.simulated();
    assert!(circuit.loads.iter().all(|it| it.temperature > 30.0));
}

/// A shunt: some of the return water goes round again. There is no pipe on its way,
/// so the temperatures depend on themselves.
#[test]
fn a_shunt_mixes_supply_and_return_and_its_heat_adds_up() {
    let network = WaterNetwork::new(
        vec![
            branch("source", "return", "supply", heat_source(80.0, 20_000.0)),
            branch("valve", "supply", "mixed", control_valve(0.03, 20_000.0)),
            branch("pump", "mixed", "after-pump", pump(0.1, 20_000.0)),
            branch(
                "load",
                "after-pump",
                "after-load",
                exchanger(0.1, 15_000.0, 5.0),
            ),
            branch("bypass", "after-load", "mixed", hand_valve(0.1, 1000.0)),
            branch("back", "after-load", "return", pipe(10.0, 20.0)),
        ],
        START,
    );
    let mut clock = Circuit::start(network, &["load"], |_, _| {});
    assert_balance(&mut clock, HOUR);
    let network = &clock.simulated().network;
    let (hot, back) = (flow(network, "valve"), flow(network, "bypass"));
    assert!(hot > 0.0 && back > 0.0, "{hot} and {back}");
    let mixed = temperature(network, "mixed");
    let expected = (hot * 80.0 + back * temperature(network, "after-load")) / (hot + back);
    assert_close(mixed, expected, 0.01);
    assert!((25.0..75.0).contains(&mixed), "{mixed}");
}

/// Nothing on the way holds water, and the pump warms what goes round.
#[test]
fn water_that_goes_round_without_a_pipe_has_a_temperature() {
    let mut network = WaterNetwork::new(
        vec![
            branch("pump", "a", "b", pump(0.1, 10_000.0)),
            branch("valve", "b", "a", hand_valve(0.1, 10_000.0)),
        ],
        START,
    );
    for _ in 0..1000 {
        step(&mut network);
    }
    let warm = temperature(&network, "a");
    assert!(warm > START + 1.0 && warm < 100.0, "{warm}");
}

// The parts.

/// The pressure that a part takes at `flow`, measured beside a pump that gives it.
fn loss_at(part: Part, flow: f64) -> f64 {
    let mut network = WaterNetwork::new(
        vec![
            branch("part", "a", "b", part),
            branch("pump", "b", "a", pump(flow, 1000.0)),
        ],
        START,
    );
    // Search for the size of pump that gives this flow.
    let (mut low, mut high) = (1e-3_f64, 1e8_f64);
    for _ in 0..60 {
        let middle = (low * high).sqrt();
        *network.part_mut(&part_id("pump")).expect("the pump") = pump(flow, middle);
        step(&mut network);
        if self::flow(&network, "part") < flow {
            low = middle;
        } else {
            high = middle;
        }
    }
    network.pressure_drop(&part_id("part")).expect("the part")
}

/// Against a friction factor from the Moody chart: 0.0263 for a smooth pipe of
/// 20 mm at a Reynolds number of 25,000, with a roughness of 0.0005.
#[test]
fn a_pipe_takes_the_pressure_that_the_charts_give() {
    let area = std::f64::consts::PI * 0.02 * 0.02 / 4.0;
    let velocity = 25_000.0 * 5.5e-4 / (WATER_DENSITY * 0.02);
    let expected = 0.0263 * 10.0 / 0.02 * WATER_DENSITY * velocity * velocity / 2.0;
    let loss = loss_at(pipe(10.0, 20.0), WATER_DENSITY * area * velocity);
    assert_close(loss, expected, 0.04 * expected);
    // Slow water follows the law of Hagen and Poiseuille.
    let velocity = 500.0 * 5.5e-4 / (WATER_DENSITY * 0.02);
    let expected = 32.0 * 5.5e-4 * velocity * 10.0 / (0.02 * 0.02);
    let loss = loss_at(pipe(10.0, 20.0), WATER_DENSITY * area * velocity);
    assert_close(loss, expected, 0.01 * expected);
}

#[test]
fn valves_follow_their_curves() {
    let share = |part: fn(f64, f64) -> Part, opening: f64| {
        let mut part = part(0.1, 10_000.0);
        if let Part::Valve(valve) = &mut part {
            valve.set_opening(opening);
        }
        // With the pressure that the open valve takes at 0.1 kg/s.
        (10_000.0 / loss_at(part, 0.1)).sqrt()
    };
    assert_close(share(control_valve, 1.0), 1.0, 1e-3);
    assert_close(share(control_valve, 0.5), 50_f64.powf(-0.5), 1e-3);
    assert_close(share(hand_valve, 0.5), 0.5, 1e-3);
    assert_close(share(balancing_valve, 1.0), 1.0, 1e-3);
    assert_close(share(balancing_valve, 0.5), 0.33, 0.01);
}

/// A balancing valve is there so that the loads beside it get more.
#[test]
fn a_balancing_valve_gives_the_others_more() {
    let mut network = heating_network(5);
    step(&mut network);
    let (near, far) = (flow(&network, "load-0"), flow(&network, "load-4"));
    set_valve(&mut network, "balancing-0", 0.5);
    step(&mut network);
    assert!(flow(&network, "load-0") < near);
    assert!(flow(&network, "load-4") > far);
}

#[test]
fn a_pump_gives_its_rated_pressure_and_uses_its_rated_power() {
    let mut pump = Pump::new(
        PumpSize {
            flow: 0.5 * LITRE_PER_SECOND,
            pressure: 50_000.0,
            efficiency: 0.4,
        },
        START,
    );
    assert_eq!(pump.power(0.5), 0.0);
    pump.set_speed(1.0);
    // 0.5 l/s at 50 kPa is 25 W, and 40% of the electricity becomes that.
    let rated = 0.5 * LITRE_PER_SECOND;
    assert_close(pump.power(rated), 62.5, 1e-9);
    let mut last = 0.0;
    for speed in [0.25, 0.5, 0.75, 1.0] {
        pump.set_speed(speed);
        assert_close(pump.power(speed * rated), 62.5 * speed.powi(3), 1e-9);
        assert!(pump.power(0.0) > last);
        last = pump.power(0.0);
    }

    // Beside a valve that takes 50 kPa at 0.5 l/s, it gives just that.
    let mut network = WaterNetwork::new(
        vec![
            branch("pump", "a", "b", Part::Pump(pump)),
            branch("valve", "b", "a", hand_valve(rated, 50_000.0)),
        ],
        START,
    );
    step(&mut network);
    assert_close(flow(&network, "pump"), rated, 1e-4 * rated);
    // Half the speed is half the flow and a quarter of the pressure.
    set_pump(&mut network, 0.5);
    step(&mut network);
    assert_close(flow(&network, "pump"), rated / 2.0, 1e-4 * rated);
    let drop = network.pressure_drop(&part_id("valve")).expect("a valve");
    assert_close(drop, 12_500.0, 5.0);
}

/// Its own electricity warms the water, and it cannot get hotter than a pump does.
#[test]
fn a_pump_against_shut_valves_gets_warm_but_not_endlessly() {
    let mut network = three_valves();
    for number in 1..=3 {
        set_valve(&mut network, &format!("valve-{number}"), 0.0);
    }
    let of = |network: &WaterNetwork| match network.part(&part_id("pump")) {
        Some(Part::Pump(pump)) => pump.temperature(),
        other => panic!("the pump is {other:?}"),
    };
    for _ in 0..steps_in(6 * HOUR) {
        step(&mut network);
    }
    let settled = of(&network);
    assert_close(settled, 20.0 + 30.0, 0.5);
}

#[test]
fn an_expansion_vessel_holds_the_pressure_and_feels_the_heat() {
    let mut network = heating_network(5);
    step(&mut network);
    let cold = pressure(&network, "return-0");
    // All water has 20 °C, except what the source has just sent.
    assert_close(cold, 100_000.0, 500.0);
    // The pump stands behind it, so everywhere else there is more.
    assert!(pressure(&network, "after-pump") > cold + 20_000.0);

    for _ in 0..steps_in(HOUR) {
        step(&mut network);
    }
    let warm = pressure(&network, "return-0");
    assert_close(pressure(&network, "inside-vessel"), warm, 1e-9);
    // By hand: 55 °C makes water 1.3% larger, and the gas is squeezed as much.
    let water: f64 = 5.0 * 5.0
        + network
            .flows()
            .map(|(it, _)| match &it.part {
                Part::Pipe(pipe) => pipe.mass(),
                _ => 0.0,
            })
            .sum::<f64>();
    let gas = 50.0 * (50.0 + 101.325) / (100.0 + 101.325);
    let expected = 201_325.0 * gas / (gas - 0.0126 * water / 0.9956) - 101_325.0;
    assert_close(warm, expected, 0.05 * (expected - 100_000.0));
    assert!(warm > cold + 1000.0, "{warm} after {cold}");
}

// Changes while the building runs.

#[test]
fn it_continues_from_the_network_before_a_change() {
    let mut old = heating_network(4);
    for _ in 0..500 {
        step(&mut old);
    }
    // The same again, and a little of everything that a change can do.
    let mut same = heating_network(4);
    same.continue_from(&old);
    let mut expected = old.clone();
    for _ in 0..500 {
        step(&mut same);
        step(&mut expected);
        for ((branch, now), (_, before)) in same.flows().zip(expected.flows()) {
            assert_eq!(now, before, "{:?}", branch.id);
        }
        for name in ["supply-4", "return-2", "after-load-1"] {
            assert_eq!(temperature(&same, name), temperature(&expected, name));
        }
    }

    let mut larger = heating_network(5);
    larger.continue_from(&old);
    let (before, after) = (
        temperature(&old, "supply-1"),
        temperature(&larger, "supply-1"),
    );
    assert_eq!(before, after);
    step(&mut larger);
    assert_close(temperature(&larger, "supply-1"), before, 0.1);
}

/// The new water is counted as heat from outside. The rest must add up.
#[test]
fn a_wider_pipe_in_place_of_another_brings_its_heat() {
    let mut network = long_pipe(12.0, 25.0, 2000.0);
    set_source(&mut network, 60.0);
    let mut clock = Circuit::start(network, &[], |network, number| {
        if number == 1000 {
            let of = |network: &WaterNetwork| match network.part(&part_id("pipe")) {
                Some(Part::Pipe(pipe)) => (pipe.temperature(), pipe.mass()),
                other => panic!("the pipe is {other:?}"),
            };
            let mut wider = long_pipe(12.0, 40.0, 2000.0);
            set_source(&mut wider, 60.0);
            wider.continue_from(network);
            let ((before, narrow), (after, wide)) = (of(network), of(&wider));
            assert_close(after, before, 1e-9);
            assert_close(wide / narrow, 1.6 * 1.6, 1e-9);
            *network = wider;
        }
    });
    assert_balance(&mut clock, HOUR);
}

// In a building.

fn repository() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// A type of equipment with only these parts. Its water connections are `ports`,
/// with their direction.
fn equipment_type(name: &str, ports: &[(&str, &str)], body: Json, moved: &[&str]) -> Json {
    let ports = ports
        .iter()
        .map(|(id, direction)| json!({ "id": id, "medium": "water", "direction": direction }));
    let actuators = moved.iter().map(|part| {
        json!({
            "id": part,
            "moves": [part],
            "by": { "hand": { "setting": part } },
        })
    });
    let settings = moved.iter().map(
        |part| json!({ "id": part, "kind": { "number": { "unit": "%", "min": 0, "max": 100 } } }),
    );
    json!({
        "format_version": 1,
        "name": name,
        "sizes": [],
        "settings": settings.collect::<Vec<_>>(),
        "connections": ports.collect::<Vec<_>>(),
        "body": body,
        "sensors": [],
        "actuators": actuators.collect::<Vec<_>>(),
        "points": [],
        "look": { "size": { "width_m": 1, "depth_m": 1, "height_m": 1 }, "shapes": [] },
    })
}

fn read_type(id: &str, json: &Json) -> Result<Library, Vec<Problem>> {
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path().join(id);
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("equipment.json"), json.to_string()).expect("a file");
    let (id, equipment) = load(&folder)?;
    let mut library = library();
    library.insert(id, equipment);
    Ok(library)
}

fn quantity(value: f64, unit: &str) -> Json {
    json!({ "value": value, "unit": unit })
}

/// A whole circuit in one box: heat, a pump, a vessel, a balancing valve.
fn circuit_type(pressure: f64) -> Json {
    let water = |from: &str, to: &str| json!({ "water": { "from": from, "to": to } });
    let body = json!([
        {
            "id": "heat",
            "type": "heat-source",
            "paths": water("return", "warm"),
            "sizes": { "temperature": quantity(55.0, "°C"), "pressure": quantity(1.0, "kPa") },
        },
        {
            "id": "pump",
            "type": "pump",
            "paths": water("warm", "after-pump"),
            "sizes": {
                "water-flow": quantity(0.1, "l/s"),
                "pressure": quantity(20.0, "kPa"),
                "efficiency": quantity(30.0, "%"),
            },
        },
        {
            "id": "balancing",
            "type": "balancing-valve",
            "paths": water("after-pump", "supply"),
            "sizes": { "kvs": quantity(1.6, "m³/h") },
        },
        {
            "id": "vessel",
            "type": "expansion-vessel",
            "paths": water("return", "inside-vessel"),
            "sizes": {
                "volume": quantity(8.0, "l"),
                "pre-charge": quantity(50.0, "kPa"),
                "pressure": quantity(pressure, "kPa"),
            },
        },
    ]);
    let ports = [("supply", "out"), ("return", "in")];
    equipment_type("Circuit", &ports, body, &["pump", "balancing"])
}

fn try_one_room_with(
    library: &Library,
    change: impl FnOnce(&mut Vec<Json>, &mut Vec<Json>),
) -> Result<Building, Vec<Problem>> {
    let from = repository().join("buildings/one-room");
    let read = |name: &str| -> Json {
        let text = fs::read_to_string(from.join(name)).expect("a file");
        serde_json::from_str(&text).expect("JSON")
    };
    let mut equipment = read("equipment.json");
    let mut connections = read("connections.json");
    change(
        equipment["equipment"].as_array_mut().expect("a list"),
        connections["connections"].as_array_mut().expect("a list"),
    );
    let folder = TempDir::new().expect("a temporary folder");
    let write = |name: &str, json: &Json| {
        fs::write(folder.path().join(name), json.to_string()).expect("a file");
    };
    for name in ["building.json", "constructions.json", "rooms.json"] {
        write(name, &read(name));
    }
    write("equipment.json", &equipment);
    write("connections.json", &connections);
    file::load(folder.path(), library)
}

fn water_pipe(name: &str, from: [&str; 2], to: [&str; 2], length: f64, diameter: f64) -> Json {
    let end = |[id, port]: [&str; 2]| json!({ "id": id, "port": port });
    json!({
        "id": name,
        "medium": "water",
        "from": end(from),
        "to": end(to),
        "sizes": {
            "length": quantity(length, "m"),
            "diameter": quantity(diameter, "mm"),
        },
    })
}

fn start(building: Building) -> Clock<Simulation> {
    let clock = Simulation::start(building);
    clock.control().set_mode(Mode::Batch);
    clock
}

fn run(clock: &mut Clock<Simulation>, time: Duration) {
    let step = clock.control().status().now.step();
    clock.run_until(step + steps_in(time));
}

fn true_value(clock: &Clock<Simulation>, id: &str) -> f64 {
    let point: PointId = id.parse().expect("a point");
    let values = clock.simulated().points().values(&point);
    match values.and_then(|it| it.true_value) {
        Some(Value::Number(number)) => number,
        other => panic!("{id} is {other:?}"),
    }
}

fn send(clock: &Clock<Simulation>, command: Command) {
    let answer = Box::new(|outcome: Result<(), _>| assert_eq!(outcome, Ok(())));
    clock.control().send(Request::Change(command, answer));
}

fn hand(id: &str, percent: f64) -> Command {
    Command::SetHand {
        point: id.parse().expect("a point"),
        value: Value::Number(percent),
    }
}

/// The heat that a part got from outside the building in the last step, in W.
fn power(clock: &Clock<Simulation>, part: &str) -> f64 {
    let reports = clock.simulated().heat_reports();
    let report = reports.iter().find(|it| it.part() == part);
    report.expect("the part").from_outside()
}

/// The heating of the unit, and beside it a circuit of its own, whose pipe goes
/// through the room and is all that takes its heat.
fn two_circuits() -> Building {
    let library = read_type("circuit", &circuit_type(100.0)).expect("a valid type");
    let building = try_one_room_with(&library, |equipment, connections| {
        equipment.push(json!({
            "id": "circuit-1",
            "name": "Circuit",
            "type": "circuit",
            "room": "room-1",
            "position": { "x_m": 1, "y_m": 1, "z_m": 0 },
            "settings": {
                "pump": quantity(100.0, "%"),
                "balancing": quantity(70.0, "%"),
            },
        }));
        let (from, to) = (["circuit-1", "supply"], ["circuit-1", "return"]);
        connections.push(water_pipe("round-the-room", from, to, 60.0, 20.0));
    });
    building.unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

#[test]
fn a_building_can_have_several_circuits_and_a_pipe_warms_its_room() {
    let mut clock = start(two_circuits());
    let mut without = start(try_one_room_with(&library(), |_, _| {}).expect("one-room"));
    for clock in [&clock, &without] {
        send(clock, hand("ahu-1/heating-valve", 0.0));
    }
    assert_balance(&mut clock, 6 * HOUR);
    run(&mut without, 6 * HOUR);
    let room = "room-unit-1/room-temperature";
    let warmer = true_value(&clock, room) - true_value(&without, room);
    assert!(warmer > 0.3, "{warmer} K");
    // 60 m of pipe lose about 0.2 W for each metre and kelvin.
    let heat = power(&clock, "circuit-1/heat") + power(&clock, "circuit-1/pump");
    assert!((200.0..600.0).contains(&heat), "{heat} W");
    assert_eq!(power(&clock, "heat-source-1/water"), 0.0);

    // When its pump stops, the source alone gives a little flow.
    send(
        &clock,
        Command::ChangePhysically {
            point: "circuit-1/pump".parse().expect("a point"),
            value: Value::Number(0.0),
        },
    );
    assert_balance(&mut clock, HOUR);
    assert_eq!(power(&clock, "circuit-1/pump"), 0.0);
}

/// Two units on one narrow pipe. Shutting one gives the other more water.
#[test]
fn water_that_splits_goes_to_both_units() {
    let building = try_one_room_with(&library(), |equipment, connections| {
        let mut second = equipment[0].clone();
        assert_eq!(second["id"], "ahu-1");
        second["id"] = json!("ahu-2");
        equipment.push(second);
        let mut copies = Vec::new();
        for connection in connections.iter_mut() {
            // Everything passes this one.
            if connection["id"] == "heating-supply-pipe-1" {
                connection["sizes"]["diameter"]["value"] = json!(8);
            }
            let mut copy = connection.clone();
            for end in ["from", "to"] {
                if copy[end]["id"] == "ahu-1" {
                    copy[end]["id"] = json!("ahu-2");
                    copy["id"] = json!(format!("second-{}", connection["id"].as_str().unwrap()));
                }
            }
            if copy["id"] != connection["id"] {
                copies.push(copy);
            }
        }
        connections.extend(copies);
    });
    let mut clock = start(building.unwrap_or_else(|wrong| panic!("{wrong:#?}")));
    for unit in ["ahu-1", "ahu-2"] {
        for part in [
            "dampers",
            "supply-fan",
            "extract-fan",
            "wheel",
            "heating-valve",
        ] {
            send(&clock, hand(&format!("{unit}/{part}"), 100.0));
        }
    }
    assert_balance(&mut clock, HOUR);
    let warmth = |clock: &Clock<Simulation>, unit: &str| {
        true_value(clock, &format!("{unit}/supply-air"))
            - true_value(clock, &format!("{unit}/after-wheel"))
    };
    let both = warmth(&clock, "ahu-1");
    assert_close(warmth(&clock, "ahu-2"), both, 0.01);
    let back = true_value(&clock, "ahu-1/coil-return-water");

    send(&clock, hand("ahu-2/heating-valve", 0.0));
    assert_balance(&mut clock, HOUR);
    let alone = warmth(&clock, "ahu-1");
    assert!(alone > both + 0.5, "{alone} K after {both} K");
    assert!(true_value(&clock, "ahu-1/coil-return-water") > back + 0.5);
    // Only the fan is left.
    assert!(warmth(&clock, "ahu-2") < 1.0);
}

/// The time that the water needs through the pipes, seen in the whole building.
#[test]
fn hot_water_takes_its_time_to_the_coil() {
    let building = |length: f64| {
        let building = try_one_room_with(&library(), |_, connections| {
            for it in connections {
                if it["id"] == "heating-supply-pipe-2" {
                    it["sizes"]["length"]["value"] = json!(length);
                }
            }
        });
        building.expect("a valid building")
    };
    let warm_after = |length: f64| {
        let mut clock = start(building(length));
        for part in [
            "dampers",
            "supply-fan",
            "extract-fan",
            "wheel",
            "heating-valve",
        ] {
            send(&clock, hand(&format!("ahu-1/{part}"), 100.0));
        }
        let mut steps = 0;
        while true_value(&clock, "ahu-1/coil-return-water") < 25.0 {
            run(&mut clock, STEP);
            steps += 1;
            assert!(steps < 10_000, "it never arrives");
        }
        STEP * steps
    };
    let (near, far) = (warm_after(3.0), warm_after(33.0));
    // 30 m more of 16 mm hold 6 l, and about 0.04 l/s pass.
    let later = far.checked_sub(near).expect("the far one is later");
    assert!(later > 2 * MINUTE && later < 5 * MINUTE, "{later:?}");
}

#[test]
fn a_vessel_that_cannot_exist_is_refused() {
    let library = read_type("circuit", &circuit_type(40.0)).expect("a valid type");
    let problems = try_one_room_with(&library, |equipment, connections| {
        equipment.push(json!({
            "id": "circuit-1",
            "name": "Circuit",
            "type": "circuit",
            "position": { "x_m": 1, "y_m": 1, "z_m": 0 },
            "settings": {
                "pump": quantity(100.0, "%"),
                "balancing": quantity(70.0, "%"),
            },
        }));
        let (from, to) = (["circuit-1", "supply"], ["circuit-1", "return"]);
        connections.push(water_pipe("pipe", from, to, 10.0, 20.0));
    });
    let problems = problems.expect_err("the gas has more pressure than the water");
    let text = problems[0].to_string();
    assert!(text.contains("the part \"vessel\" is impossible"), "{text}");
}

/// The place inside a vessel leads nowhere, and only that may.
#[test]
fn only_a_vessel_may_be_a_dead_end() {
    let mut json = circuit_type(100.0);
    json["body"][3]["paths"]["water"]["from"] = json!("nowhere");
    let problems = read_type("circuit", &json).expect_err("the vessel is joined with nothing");
    assert!(
        problems[0]
            .to_string()
            .contains("\"nowhere\" is not a connection"),
        "{problems:#?}"
    );
}
