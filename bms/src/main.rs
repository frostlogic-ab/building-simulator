use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bsim_bms::config::Project;
use bsim_bms::modbus_client::Poller;
use bsim_bms::points::{Points, Quality};
use bsim_bms::time::Clock;
use clap::{Parser, Subcommand, value_parser};
use tokio::runtime;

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
    /// is no longer what the BMS asked for, or is so again. The time comes from the
    /// clock of the computer, unless it follows a simulated building.
    Run {
        project: PathBuf,
        /// Follow the time of a simulated building, which then waits for the BMS.
        /// The port is the second line that `bsim-core serve --followers` prints.
        /// The first line on standard input is the key for it
        #[arg(long, value_name = "PORT", value_parser = value_parser!(u16).range(1..))]
        follow: Option<u16>,
    },
    /// Read every device once, and print the values
    ///
    /// It fails when a value cannot be read.
    List { project: PathBuf },
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let (Command::Run {
        project: folder, ..
    }
    | Command::List { project: folder }) = &command;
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
        Command::Run { follow, .. } => runtime.block_on(run(&project, follow)),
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

async fn run(project: &Project, follow: Option<u16>) -> ExitCode {
    let mut clock = match follow {
        None => Clock::of_computer(),
        Some(port) => match follow_building(port).await {
            Ok(clock) => clock,
            Err(error) => {
                eprintln!("cannot follow the time of the building: {error}");
                return ExitCode::FAILURE;
            }
        },
    };
    let mut poller = Poller::new(project, clock.now());
    let mut known = BTreeMap::new();
    println!("{}: {} devices", project.name, project.devices.len());
    let mut time_from = String::new();
    loop {
        let now = clock.wait_until(poller.next()).await;
        let from = clock.to_string();
        if from != time_from {
            println!("time: {from}");
            time_from = from;
        }
        poller.poll(now).await;
        for line in news(poller.points(), &mut known) {
            println!("{line}");
        }
    }
}

/// The key is on standard input, where no other program can see it.
async fn follow_building(port: u16) -> io::Result<Clock> {
    let mut key = String::new();
    io::stdin().read_line(&mut key)?;
    Clock::of_building(port, key.trim_end().to_owned()).await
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
    let clock = Clock::of_computer();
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
