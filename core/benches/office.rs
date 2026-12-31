//! How long a step of the complete office takes, and which domain takes that time.
//!
//! Run it with `cargo bench -p bsim-core --bench office`. It takes about 40 seconds on a
//! fast computer, and fails when a step takes too long for 60x. Close other programs first.
//!
//! - `-- --json FILE` also writes the numbers, for `scripts/speed.mjs`.
//! - `-- --hours 24` measures that many simulated hours from each saved moment.
//!
//! Only the core runs, without its BMS, the protocols and the app.

use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bsim_core::clock::{Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::file::load;
use bsim_core::model::moment::SavedMoment;
use bsim_core::physics::domain::Domain;
use bsim_core::simulation::{Request, Simulation};
use serde_json::{Value as Json, json};

/// Spec, section 9: 60x with a whole building.
const TARGET: f64 = 60.0;
/// Both start at midnight on a workday.
const MOMENTS: [&str; 2] = ["winter", "summer"];
/// Enough for numbers that repeat within a few percent.
const HOURS: u32 = 3;
const HOUR: Duration = Duration::from_secs(3600);

/// Real time, in ms for each step.
struct Measured {
    mean: f64,
    slowest_minute: f64,
    /// One for each of [`Domain::ALL`].
    domains: Vec<f64>,
}

fn main() -> ExitCode {
    // Cargo adds `--bench`.
    let arguments: Vec<_> = std::env::args().collect();
    let after = |name: &str| {
        let at = arguments.iter().position(|it| it == name)?;
        arguments.get(at + 1)
    };
    let hours = after("--hours").map_or(HOURS, |it| it.parse().expect("a number of hours"));

    let measured = MOMENTS.map(|it| measure(it, hours));
    print(&measured, hours);
    if let Some(file) = after("--json") {
        let text = as_json(&measured).to_string();
        std::fs::write(file, text).expect("the file can be written");
    }

    let limit = STEP.as_secs_f64() * 1000.0 / TARGET;
    if measured.iter().all(|it| it.slowest_minute < limit) {
        println!("Every minute takes less than {limit:.1} ms per step.");
        ExitCode::SUCCESS
    } else {
        println!("A step must take less than {limit:.1} ms.");
        ExitCode::FAILURE
    }
}

#[expect(clippy::disallowed_methods, reason = "it measures the computer")]
fn measure(moment: &str, hours: u32) -> Measured {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    let building = load(&folder, &library()).expect("the office is valid");
    let file = folder.join(format!("moments/{moment}.json"));
    let moment = SavedMoment::load(&file).expect("the moment can be read");
    let mut clock = Simulation::start_from(building, &moment).expect("it is of the office");
    let control = clock.control();
    control.set_mode(Mode::Batch);
    let first = control.status().now.step();

    let in_a_minute = steps_in(HOUR / 60);
    let minutes: Vec<_> = (1..=u64::from(hours * 60))
        .map(|minute| {
            let start = Instant::now();
            clock.run_until(first + minute * in_a_minute);
            start.elapsed().as_secs_f64() * 1000.0 / in_a_minute as f64
        })
        .collect();

    // Once more for the domains, so that looking at the time does not count above. The hour
    // that comes next is much like the last one.
    let (tell, told) = mpsc::channel();
    let mut times = vec![Duration::ZERO; Domain::ALL.len()];
    let mut before = Instant::now();
    let steps = steps_in(HOUR);
    let mut left = steps;
    control.send(Request::Listen(Box::new(move |domain| {
        let now = Instant::now();
        times[domain as usize] += now - before;
        before = now;
        if domain == Domain::Sensors {
            left = left.saturating_sub(1);
            if left == 0 {
                // Nobody listens any more after the first time.
                let _ = tell.send(times.clone());
            }
        }
    })));
    clock.run_until(first + u64::from(hours * 60) * in_a_minute + steps);
    let times = told.recv().expect("an hour has passed");
    let domains = times.into_iter();
    let domains = domains.map(|it| it.as_secs_f64() * 1000.0 / steps as f64);

    Measured {
        mean: minutes.iter().sum::<f64>() / minutes.len() as f64,
        slowest_minute: minutes.iter().copied().fold(0.0, f64::max),
        domains: domains.collect(),
    }
}

fn print(measured: &[Measured], hours: u32) {
    let row = |name: &str, value: &dyn Fn(&Measured) -> String| {
        let values: Vec<_> = measured.iter().map(value).collect();
        println!("{name:<22} {}", values.join(" "));
    };
    let ms = |it: f64| format!("{it:>9.4} ms");
    let speed = |it: f64| format!("{:>11.0}x", STEP.as_secs_f64() * 1000.0 / it);
    println!("templates/office, one step in the first {hours} hours");
    println!("{:<22} {:>12} {:>12}", "", MOMENTS[0], MOMENTS[1]);
    row("mean", &|it| ms(it.mean));
    row("slowest minute", &|it| ms(it.slowest_minute));
    row("speed", &|it| speed(it.mean));
    row("speed, slowest minute", &|it| speed(it.slowest_minute));
    println!("\nBy domain, in the hour after that");
    for (index, domain) in Domain::ALL.into_iter().enumerate() {
        row(&domain.to_string(), &|it| ms(it.domains[index]));
    }
}

fn as_json(measured: &[Measured]) -> Json {
    let all = MOMENTS.into_iter().zip(measured).map(|(name, it)| {
        let domains = Domain::ALL.into_iter().zip(&it.domains);
        let domains = domains.map(|(domain, time)| (domain.to_string(), json!(time)));
        let numbers = json!({
            "mean_ms": it.mean,
            "slowest_minute_ms": it.slowest_minute,
            "domains_ms": domains.collect::<serde_json::Map<_, _>>(),
        });
        (name.to_owned(), numbers)
    });
    Json::Object(all.collect())
}
