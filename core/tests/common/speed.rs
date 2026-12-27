//! How fast `templates/office` runs, for `validation/deviations.md`.

use std::path::Path;
use std::time::{Duration, Instant};

use bsim_core::clock::{Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::file;
use bsim_core::simulation::Simulation;

const HEADING: &str = "\n## Speed\n";

/// Spec, section 9: 60x with a whole building.
const TARGET: f64 = 60.0;

const HOUR: Duration = Duration::from_secs(3600);
const HOURS: u32 = 24;

/// The real time that one step took on average, in ms.
pub struct Speed {
    day: f64,
    slowest_minute: f64,
}

/// Runs the first day of the office: a Monday with people, sun and real weather.
#[expect(
    clippy::disallowed_methods,
    reason = "this measures the computer, and nothing in the simulation sees it"
)]
pub fn measure() -> Speed {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    let building = file::load(&folder, &library()).expect("the office is valid");
    let mut clock = Simulation::start(building);
    clock.control().set_mode(Mode::Batch);
    let in_a_minute = steps_in(HOUR / 60);
    let minutes = (1..=u64::from(HOURS * 60)).map(|minute| {
        let start = Instant::now();
        clock.run_until(minute * in_a_minute);
        start.elapsed().as_secs_f64() * 1000.0 / in_a_minute as f64
    });
    let minutes: Vec<_> = minutes.collect();
    Speed {
        day: minutes.iter().sum::<f64>() / minutes.len() as f64,
        slowest_minute: minutes.iter().copied().fold(0.0, f64::max),
    }
}

/// The part of `validation/deviations.md` that is about speed.
pub fn text(speed: &Speed, computer: &str) -> String {
    let step = STEP.as_secs_f64() * 1000.0;
    let row = |what: &str, took: f64| format!("| {what} | {took:.3} ms | {:.0}× |\n", step / took);
    format!(
        "{HEADING}\n\
         The spec asks for {TARGET:.0}× with a whole building, which leaves {:.1} ms for each step of {step:.0} ms. \
         `templates/office` is one: three floors, a basement and a fan room on the roof.\n\n\
         | `templates/office`, a Monday in January | One step | Speed |\n\
         |---|---|---|\n\
         {}{}\n\
         - **Measured on** {computer}.\n\
         - **Only the core, as fast as it can,** in a release build. The BMS, the network protocols and the 3D view take their own time, and at each reading the clock waits for the BMS.\n\
         - **These numbers differ between computers and from run to run,** so no check compares them. Measure again with `cargo run --release -p bsim-core --example deviations -- --speed \"COMPUTER\"`.\n",
        step / TARGET,
        row("Mean of the day", speed.day),
        row("Slowest minute of the day", speed.slowest_minute),
    )
}

/// The same part of the file as it is `published`.
pub fn part_of(published: &str) -> &str {
    published.find(HEADING).map_or("", |it| &published[it..])
}
