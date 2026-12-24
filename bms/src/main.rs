use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bsim_bms::config::{ControlFile, ControlSettings, Project};
use bsim_bms::control::Control;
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
    /// It runs the unit after the schedule in control.json, and adjusts its supply
    /// air to hold the room at its setpoint. A change of that file counts from the
    /// next reading. Without the file, it only reads.
    ///
    /// It prints a line when the building opens or closes, when a device goes silent
    /// or comes back, and when a value is no longer what the BMS asked for, or is so
    /// again. The time comes from the clock of the computer, unless it follows a
    /// simulated building.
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
        Command::Run {
            project: folder,
            follow,
        } => runtime.block_on(run(&folder, &project, follow)),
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

async fn run(folder: &Path, project: &Project, follow: Option<u16>) -> ExitCode {
    let mut file = ControlFile::new(folder);
    let mut settings = None;
    if file.exists() {
        settings = read_again(&mut file, project, None);
        if settings.is_none() {
            return ExitCode::FAILURE;
        }
    }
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
    let mut control = Control::default();
    let mut known = BTreeMap::new();
    println!("{}: {} devices", project.name, project.devices.len());
    if settings.is_none() {
        println!("there is no control.json, so it only reads");
    }
    let mut time_from = String::new();
    loop {
        let now = clock.wait_until(poller.next()).await;
        let from = clock.to_string();
        if from != time_from {
            println!("time: {from}");
            time_from = from;
        }
        poller.poll(now).await;
        // Before new decisions, because those are not written until the next poll.
        for line in news(poller.points(), &mut known) {
            println!("{line}");
        }

        if settings.is_some() || file.exists() {
            settings = read_again(&mut file, project, settings);
        }
        if let Some(settings) = &settings {
            let period = settings.schedule.at(clock.on_the_wall(now));
            if let Some(line) = tell("schedule".to_owned(), period.to_string(), &mut known) {
                println!("{line}");
            }
            control.run(settings, now, period, poller.points_mut());
        }
    }
}

/// The settings in `file`, or `old` when they have not changed or have a problem,
/// which is printed.
fn read_again(
    file: &mut ControlFile,
    project: &Project,
    old: Option<ControlSettings>,
) -> Option<ControlSettings> {
    match file.changed(project) {
        None => old,
        Some(Ok(new)) => {
            if old.is_some() {
                println!("control.json has changed, and counts from now on");
            }
            Some(new)
        }
        Some(Err(problem)) => {
            eprintln!("{problem}");
            if old.is_some() {
                eprintln!("the last settings still count");
            }
            old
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
    for device in points.devices() {
        let id = &device.config().id;
        news.extend(tell(id.clone(), device.to_string(), known));
        for point in device.points().iter().filter(|it| it.asked_for().is_some()) {
            let state = match point.difference() {
                Some(_) => point.to_string(),
                None => "as asked for".to_owned(),
            };
            let what = format!("{id}/{}", point.config().id);
            news.extend(tell(what, state, known));
        }
    }
    news
}

/// A line about `what`, if it is not what was told the last time.
fn tell(what: String, state: String, known: &mut BTreeMap<String, String>) -> Option<String> {
    if known.get(&what) == Some(&state) {
        return None;
    }
    let line = format!("{what}: {state}");
    known.insert(what, state);
    Some(line)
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
