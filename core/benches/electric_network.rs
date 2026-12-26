//! How long an electrical network with 200 loads takes in each step.
//!
//! Run it with `cargo bench -p bsim-core --bench electric_network`. It fails when a
//! step takes too long.

#[path = "../tests/common/switchboards.rs"]
mod switchboards;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use bsim_core::physics::electric_network::{ElectricNetwork, Load, NOMINAL_VOLTAGE};
use switchboards::{BOARDS, CIRCUITS, load_id, switchboards};

const LIMIT: Duration = Duration::from_micros(500);
const STEPS: u32 = 5_000;

fn main() -> ExitCode {
    let ready = switchboards();
    println!("{} loads", BOARDS * CIRCUITS);

    // Goes from 0 to 1 and back in 240 steps.
    let level = |step: u32| (f64::from(step % 240) / 120.0 - 1.0).abs();
    let results = [
        measure("nothing changes", &ready, |_, _| {}),
        measure("every load changes", &ready, |network, step| {
            for board in 0..BOARDS {
                for circuit in 0..CIRCUITS {
                    let load = network.load_mut(&load_id(board, circuit));
                    match load.expect("the load exists") {
                        Load::Motor(it) => it.set_load(level(step)),
                        Load::Machine(it) => it.set_power(1200.0 * level(step)),
                        Load::Lighting(it) => it.set_level(level(step)),
                        Load::Sockets(it) => it.set_power(1200.0 * level(step)),
                    }
                }
            }
        }),
        measure("the power goes and comes back", &ready, |network, step| {
            let is_there = step % 2 == 0;
            network.set_supply_voltage(if is_there { NOMINAL_VOLTAGE } else { 0.0 });
        }),
        measure("everything starts from no voltage", &ready, |network, _| {
            network.clone_from(&ready);
        }),
    ];
    if results.iter().all(|time| *time < LIMIT) {
        println!("Every case takes less than {LIMIT:?} per step.");
        ExitCode::SUCCESS
    } else {
        println!("A step must take less than {LIMIT:?}.");
        ExitCode::FAILURE
    }
}

/// The average time of a step, with what `change` does before it.
#[expect(clippy::disallowed_methods, reason = "it measures the computer")]
fn measure(
    name: &str,
    ready: &ElectricNetwork,
    mut change: impl FnMut(&mut ElectricNetwork, u32),
) -> Duration {
    let mut network = ready.clone();
    assert!(network.step().is_solved());
    let mut rounds = 0;
    let start = Instant::now();
    for step in 0..STEPS {
        change(&mut network, step);
        let outcome = network.step();
        assert!(outcome.is_solved(), "{name}: {outcome:?} in step {step}");
        rounds += outcome.rounds;
    }
    let time = start.elapsed() / STEPS;
    let rounds = rounds as f64 / f64::from(STEPS);
    println!("{name:<34} {time:>10.2?} per step, {rounds:.1} rounds");
    time
}
