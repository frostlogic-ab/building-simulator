use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use bsim_core::api::{Key, Server};
use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::model::Building;
use bsim_core::points::{PointId, Points};
use bsim_core::recorder::{Channel, Interval, Recorder};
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
        /// What to record, separated by commas, for example
        /// "ahu-1/supply-air,ahu-1/heating-valve:commanded". After the colon:
        /// commanded, true or measured. Without it, the true value if there is
        /// one. Every point when this option is left out
        #[arg(long, value_name = "POINTS", value_delimiter = ',')]
        record: Vec<Channel>,
        /// Simulated seconds from one row to the next, in steps of 0.5
        #[arg(long, value_name = "SECONDS", default_value = "3600", value_parser = interval)]
        interval: Interval,
        /// The CSV file to write
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
    },
    /// Run a building in real time for an app that connects to it
    ///
    /// The first line on standard input is the key that the app connects with: at
    /// least 32 letters, digits, "-" and "_", made anew for each start. The first
    /// line on standard output is the port to connect to on 127.0.0.1. The run
    /// ends when standard input is closed, which also happens when the app is gone.
    Serve { folder: PathBuf },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Check { folder } => check(&folder),
        Command::Run {
            folder,
            days,
            record,
            interval,
            out,
            ..
        } => run(&folder, days, record, interval, &out),
        Command::Serve { folder } => serve(&folder),
    }
}

fn interval(seconds: &str) -> Result<Interval, String> {
    let seconds = seconds.parse().ok();
    let interval = seconds.and_then(Interval::from_seconds);
    interval.ok_or_else(|| "must be a multiple of 0.5 seconds, and more than 0".to_owned())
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

fn run(folder: &Path, days: u32, chosen: Vec<Channel>, interval: Interval, out: &Path) -> ExitCode {
    let Some(building) = load(folder) else {
        return ExitCode::FAILURE;
    };
    let mut clock = Simulation::start(building);
    let points = clock.simulated().points();
    let channels = if chosen.is_empty() {
        every_point(points).map(Channel::from).collect()
    } else {
        chosen
    };
    let mut recorder = match Recorder::new(points, channels, interval) {
        Ok(recorder) => recorder,
        Err(problem) => {
            eprintln!("cannot record: {problem}. The building has these points:");
            for point in every_point(points) {
                eprintln!("  {point}");
            }
            return ExitCode::FAILURE;
        }
    };

    #[expect(clippy::disallowed_methods, reason = "it only measures the run")]
    let begun = Instant::now();
    if let Err(error) = write_run(&mut clock, &mut recorder, days, out) {
        eprintln!("cannot write {}: {error}", out.display());
        return ExitCode::FAILURE;
    }
    let real = begun.elapsed().as_secs_f64();
    let speed = f64::from(days) * 24.0 * 3600.0 / real;
    println!("{days} simulated days in {real:.1} s ({speed:.0}x)");
    ExitCode::SUCCESS
}

fn every_point(points: &Points) -> impl Iterator<Item = PointId> {
    let points = points.iter();
    points.map(|(device, spec, _)| PointId::new(device.clone(), spec.value.id.clone()))
}

/// The file depends only on the building and the options, so that two runs can be
/// compared.
fn write_run(
    clock: &mut Clock<Simulation>,
    recorder: &mut Recorder,
    days: u32,
    out: &Path,
) -> io::Result<()> {
    const DAY: Duration = Duration::from_secs(24 * 3600);

    // Before the run, so that a wrong path does not cost a long wait.
    let mut file = BufWriter::new(File::create(out)?);

    let control = clock.control();
    control.set_mode(Mode::Batch);
    let end = u64::from(days) * steps_in(DAY);
    let mut next = 0;
    while next <= end {
        clock.run_until(next);
        recorder.record(control.status().now, clock.simulated().points());
        next += recorder.interval().steps();
    }
    clock.run_until(end);

    recorder.write_csv(&mut file)?;
    file.flush()
}

fn serve(folder: &Path) -> ExitCode {
    let Some(building) = load(folder) else {
        return ExitCode::FAILURE;
    };
    let key = match read_key() {
        Ok(key) => key,
        Err(error) => {
            eprintln!("no key on standard input: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut clock = Simulation::start(building);
    let control = clock.control();
    let server = match Server::start(control.clone(), key) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("cannot start the local API: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("{}", server.port());

    control.set_mode(Mode::Live);
    thread::spawn(move || {
        // It ends when the app closes its side, on purpose or because it is gone.
        // An error means the same.
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        control.stop();
    });
    clock.run();
    ExitCode::SUCCESS
}

fn read_key() -> Result<Key, String> {
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line);
    read.map_err(|error| error.to_string())?;
    Key::new(line.trim_end())
}

/// Reads a building, or prints its problems.
fn load(folder: &Path) -> Option<Building> {
    match model::file::load(folder, &equipment::library()) {
        Ok(building) => Some(building),
        Err(problems) => {
            for problem in problems {
                eprintln!("{problem}");
            }
            None
        }
    }
}
