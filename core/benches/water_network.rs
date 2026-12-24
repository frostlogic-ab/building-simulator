//! How long a water network of 200 branches takes in each step, with the heat that
//! the water carries.
//!
//! Run it with `cargo bench -p bsim-core --bench water_network`. It fails when a
//! step takes too long.

#[path = "../tests/common/heating_network.rs"]
mod heating_network;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use bsim_core::physics::water_network::WaterNetwork;
use heating_network::{heating_network, set_pump, set_valve, valve_name};

const LOADS: usize = 39;
const LIMIT: Duration = Duration::from_millis(1);
const STEPS: u32 = 10_000;

fn main() -> ExitCode {
    let mut ready = heating_network(LOADS);
    assert_eq!(ready.flows().count(), 200);
    // Until there is warm water everywhere.
    for _ in 0..7200 {
        step(&mut ready, 45.0);
    }

    // Goes from 0 to 1 and back in 240 steps, as an actuator does in two minutes.
    let position = |step: u32| (f64::from(step % 240) / 120.0 - 1.0).abs();
    let results = [
        measure("nothing changes", &ready, |_, _| {}),
        measure("the pump changes speed", &ready, |network, step| {
            set_pump(network, position(step));
        }),
        measure("every valve moves", &ready, |network, step| {
            for load in 0..LOADS {
                let position = position(step + 7 * load as u32);
                set_valve(network, &valve_name(load), position);
            }
        }),
        measure(
            "everything starts from still water",
            &ready,
            |network, _| {
                network.clone_from(&heating_network(LOADS));
            },
        ),
    ];
    if results.iter().all(|time| *time < LIMIT) {
        println!("Every case takes less than {LIMIT:?} per step.");
        ExitCode::SUCCESS
    } else {
        println!("A step must take less than {LIMIT:?}.");
        ExitCode::FAILURE
    }
}

/// One step in which every load sends its water back at `back` °C. Returns the
/// number of rounds.
fn step(network: &mut WaterNetwork, back: f64) -> usize {
    let outcome = network.begin_step();
    assert!(outcome.is_solved(), "{outcome:?}");
    for load in 0..LOADS {
        network.set_leaving(&heating_network::part_id(&format!("load-{load}")), back);
    }
    network.end_step();
    outcome.rounds
}

/// The average time of a step. What `change` does before it is not counted.
#[expect(clippy::disallowed_methods, reason = "it measures the computer")]
fn measure(
    name: &str,
    ready: &WaterNetwork,
    mut change: impl FnMut(&mut WaterNetwork, u32),
) -> Duration {
    let mut network = ready.clone();
    let mut rounds = 0;
    let mut time = Duration::ZERO;
    let mut longest = Duration::ZERO;
    for number in 0..STEPS {
        change(&mut network, number);
        // So that no temperature is steady either.
        let back = 40.0 + f64::from(number % 100) / 10.0;
        let start = Instant::now();
        rounds += step(&mut network, back);
        let passed = start.elapsed();
        time += passed;
        longest = longest.max(passed);
    }
    let time = time / STEPS;
    let rounds = rounds as f64 / f64::from(STEPS);
    println!("{name:<36} {time:>10.2?} per step, {rounds:.1} rounds, longest {longest:.2?}");
    time
}
