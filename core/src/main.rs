use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use bsim_core::clock::{Mode, steps_in};
use bsim_core::model::Building;
use bsim_core::simulation::Simulation;
use bsim_core::{equipment, model};
use clap::{Parser, Subcommand, value_parser};

#[derive(Parser)]
#[command(version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check a building folder and print its problems, or "ok"
    Check { folder: PathBuf },
    /// Run a building without a window, and write what happened to a file
    Run {
        folder: PathBuf,
        /// As fast as the computer can. The only way to run so far
        #[arg(long, required = true)]
        batch: bool,
        /// How many simulated days to run
        #[arg(long, value_name = "N", value_parser = value_parser!(u32).range(1..=36_500))]
        days: u32,
        /// The CSV file to write, with one row for each simulated hour
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Check { folder } => check(&folder),
        Command::Run {
            folder, days, out, ..
        } => run(&folder, days, &out),
    }
}

fn check(folder: &Path) -> ExitCode {
    match model::file::load(folder, &equipment::library()) {
        Ok(_) => {
            println!("ok");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            for problem in problems {
                println!("{problem}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(folder: &Path, days: u32, out: &Path) -> ExitCode {
    let building = match model::file::load(folder, &equipment::library()) {
        Ok(building) => building,
        Err(problems) => {
            for problem in problems {
                eprintln!("{problem}");
            }
            return ExitCode::FAILURE;
        }
    };
    #[expect(clippy::disallowed_methods, reason = "it only measures the run")]
    let begun = Instant::now();
    if let Err(error) = write_run(building, days, out) {
        eprintln!("cannot write {}: {error}", out.display());
        return ExitCode::FAILURE;
    }
    let real = begun.elapsed().as_secs_f64();
    let speed = f64::from(days) * 24.0 * 3600.0 / real;
    println!("{days} simulated days in {real:.1} s ({speed:.0}x)");
    ExitCode::SUCCESS
}

/// The file depends only on the building and the number of days, so that two
/// runs can be compared.
fn write_run(building: Building, days: u32, out: &Path) -> io::Result<()> {
    const HOUR: Duration = Duration::from_secs(3600);

    let mut file = BufWriter::new(File::create(out)?);
    writeln!(file, "time,weekday,step,outdoor-temperature [°C]")?;

    let mut clock = Simulation::start(building);
    let control = clock.control();
    control.set_mode(Mode::Batch);
    for hour in 0..=u64::from(days) * 24 {
        clock.run_until(hour * steps_in(HOUR));
        let now = control.status().now;
        let settings = clock.simulated().building().settings();
        writeln!(
            file,
            "{},{},{},{}",
            now.date_time().format("%Y-%m-%dT%H:%M:%S"),
            now.weekday(),
            now.step(),
            settings["outdoor-temperature"].value,
        )?;
    }
    file.flush()
}
