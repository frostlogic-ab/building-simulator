use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime};

use bsim_bms::config::Project;
use bsim_bms::modbus_client::Poller;
use bsim_bms::points::{Points, Quality};
use clap::{Parser, Subcommand};
use tokio::runtime;
use tokio::time;

#[derive(Parser)]
#[command(version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the building until the program is stopped
    ///
    /// It prints a line when a device goes silent or comes back, and when a value
    /// is no longer what the BMS asked for, or is so again.
    Run { project: PathBuf },
    /// Read every device once, and print the values
    ///
    /// It fails when a value cannot be read.
    List { project: PathBuf },
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let (Command::Run { project: folder } | Command::List { project: folder }) = &command;
    let Some(project) = load(folder) else {
        return ExitCode::FAILURE;
    };
    let runtime = runtime::Builder::new_current_thread().enable_all().build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("cannot use the network: {error}");
            return ExitCode::FAILURE;
        }
    };
    match command {
        Command::Run { .. } => runtime.block_on(run(&project)),
        Command::List { .. } => runtime.block_on(list(&project)),
    }
}

/// Reads a project, or prints its problem.
fn load(folder: &Path) -> Option<Project> {
    match Project::load(folder) {
        Ok(project) => Some(project),
        Err(problem) => {
            eprintln!("{problem}");
            None
        }
    }
}

/// The time of the BMS, from the clock of the computer. It never goes back, also
/// when someone sets that clock.
struct Clock {
    start: SystemTime,
    begun: Instant,
}

impl Clock {
    fn start() -> Self {
        Self {
            start: SystemTime::now(),
            begun: Instant::now(),
        }
    }

    fn now(&self) -> SystemTime {
        self.start + self.begun.elapsed()
    }
}

async fn run(project: &Project) -> ExitCode {
    let clock = Clock::start();
    let mut poller = Poller::new(project, clock.now());
    let mut known = BTreeMap::new();
    println!("{}: {} devices", project.name, project.devices.len());
    loop {
        // An error means that it is due.
        if let Ok(wait) = poller.next().duration_since(clock.now()) {
            time::sleep(wait).await;
        }
        poller.poll(clock.now()).await;
        for line in news(poller.points(), &mut known) {
            println!("{line}");
        }
    }
}

/// What has changed since the last time, one line for each device or point.
/// `known` is what was told about each.
fn news(points: &Points, known: &mut BTreeMap<String, String>) -> Vec<String> {
    let mut news = Vec::new();
    let mut tell = |what: String, state: String| {
        if known.get(&what) != Some(&state) {
            news.push(format!("{what}: {state}"));
            known.insert(what, state);
        }
    };
    for device in points.devices() {
        let id = &device.config().id;
        tell(id.clone(), device.to_string());
        for point in device.points().iter().filter(|it| it.asked_for().is_some()) {
            let state = match point.difference() {
                Some(_) => point.to_string(),
                None => "as asked for".to_owned(),
            };
            tell(format!("{id}/{}", point.config().id), state);
        }
    }
    news
}

async fn list(project: &Project) -> ExitCode {
    let clock = Clock::start();
    let mut poller = Poller::new(project, clock.now());
    for _ in 0..project.poll.tries {
        poller.poll(clock.now()).await;
        if is_complete(poller.points()) {
            break;
        }
    }

    let points = poller.points();
    let names = points.devices().iter().flat_map(|it| it.points());
    let width = names.map(|it| it.config().id.len()).max().unwrap_or(0);
    for device in points.devices() {
        let config = device.config();
        let address = config.address();
        println!("{} ({}, {address}): {device}", config.id, config.name);
        for point in device.points() {
            println!("  {:width$}  {point}", point.config().id);
        }
    }
    if is_complete(points) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn is_complete(points: &Points) -> bool {
    let mut points = points.devices().iter().flat_map(|it| it.points());
    points.all(|it| it.last().is_some() && it.quality() == Quality::Online)
}
