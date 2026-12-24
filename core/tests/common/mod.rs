//! What several tests need.

use std::time::Duration;

use bsim_core::clock::{Clock, Mode, Simulated, steps_in};
use bsim_core::physics::balance::{Balance, Balanced, Imbalance, TOLERANCE};

/// Runs a building for `time`, as fast as possible, and checks that heat in, heat
/// out and heat stored add up over that time.
///
/// # Panics
/// If they do not, with the name of each part that is wrong.
#[track_caller]
pub fn assert_balance<S: Simulated + Balanced>(clock: &mut Clock<S>, time: Duration) {
    assert_balance_within(clock, time, TOLERANCE);
}

/// The same with a tolerance of its own, as a share of the heat that passed.
#[track_caller]
pub fn assert_balance_within<S: Simulated + Balanced>(
    clock: &mut Clock<S>,
    time: Duration,
    tolerance: f64,
) {
    let control = clock.control();
    control.set_mode(Mode::Batch);

    let mut balance = Balance::default();
    balance.record(clock.simulated());
    let first = control.status().now.step();
    let end = first + steps_in(time);
    for step in first..end {
        clock.run_until(step + 1);
        balance.record(clock.simulated());
    }
    assert_eq!(control.status().now.step(), end, "the clock was stopped");

    if let Err(wrong) = balance.check(tolerance) {
        let lines: Vec<_> = wrong.iter().map(|it| format!("\n  {it}")).collect();
        panic!("the heat does not add up:{}", lines.concat());
    }
    // tests/slice-1/ shows this.
    let missing = balance.check(0.0).err().unwrap_or_default();
    let largest = |of_building: bool| {
        let these = missing.iter().filter(|it| it.part.is_none() == of_building);
        let percent = these.map(Imbalance::share).fold(0.0, f64::max) * 100.0;
        if percent < 0.0001 {
            "less than 0.0001%".to_owned()
        } else {
            format!("{percent:.4}%")
        }
    };
    println!(
        "measured: {} missing in the whole building over {} h, and {} in each part",
        largest(true),
        time.as_secs_f64() / 3600.0,
        largest(false)
    );
}
