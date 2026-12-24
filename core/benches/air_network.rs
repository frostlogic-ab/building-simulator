//! How long the air network of `buildings/one-room` takes in each step.
//!
//! Run it with `cargo bench -p bsim-core --bench air_network`. It fails when a step
//! takes too long.

#[path = "../tests/common/air_handling_unit.rs"]
mod air_handling_unit;

use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use air_handling_unit::{air_handling_unit, set_dampers, set_fans};
use bsim_core::equipment::library;
use bsim_core::model::file::load;
use bsim_core::physics::air_network::AirNetwork;

const LIMIT: Duration = Duration::from_micros(100);
const STEPS: u32 = 100_000;

fn main() -> ExitCode {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    let building = load(&folder, &library()).expect("one-room should be valid");
    let mut network = air_handling_unit();
    network.connect(&building);
    set_fans(&mut network, 1.0);
    let ready = network;

    // Goes from 0 to 1 and back in 240 steps, as an actuator does in two minutes.
    let position = |step: u32| (f64::from(step % 240) / 120.0 - 1.0).abs();
    let results = [
        measure("nothing changes", &ready, |_, _| {}),
        measure("the fans change speed", &ready, |network, step| {
            set_fans(network, position(step));
        }),
        measure("the dampers move", &ready, |network, step| {
            set_dampers(network, position(step));
        }),
        measure("everything starts from still air", &ready, |network, _| {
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
    ready: &AirNetwork,
    mut change: impl FnMut(&mut AirNetwork, u32),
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
