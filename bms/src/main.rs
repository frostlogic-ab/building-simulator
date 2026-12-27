use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

use bsim_bms::api::protocol::TimeZone;
use bsim_bms::api::{self, Key};
use bsim_bms::config::{Project, Protocol};
use bsim_bms::opcua_client::Security;
use bsim_bms::points::{Points, Quality};
use bsim_bms::poller::Poller;
use bsim_bms::run::Bms;
use bsim_bms::time::Clock;
use clap::{Args, Parser, Subcommand, value_parser};
use tokio::sync::oneshot;
use tokio::{runtime, select};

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
    /// air to hold the room at its setpoint. If the file has a heating curve and
    /// rooms, it also sets the heating water by the outdoor temperature, and lowers
    /// the rooms at night. A change of that file counts from the next reading.
    /// Without the file, it only reads.
    ///
    /// It prints a line when the building opens or closes, when a device goes silent
    /// or comes back, when an alarm changes, and when a value is no longer what the
    /// BMS asked for, or is so again. The time comes from the clock of the computer, unless it follows a
    /// simulated building.
    Run {
        project: PathBuf,
        /// Follow the time of a simulated building, which then waits for the BMS.
        /// The port is the second line that `bsim-core serve --followers` prints.
        /// The first line on standard input is the key for it
        #[arg(long, value_name = "PORT", value_parser = value_parser!(u16).range(1..))]
        follow: Option<u16>,
        /// Let an app connect. The next line on standard input is the key for that:
        /// at least 32 letters, digits, "-" and "_", made anew for each start. The
        /// first line on standard output is the port to connect to on 127.0.0.1.
        /// The BMS then ends when standard input is closed, which also happens when
        /// the app is gone
        #[arg(long)]
        api: bool,
        #[command(flatten)]
        trust: Trust,
    },
    /// Read every device once, and print the values
    ///
    /// It fails when a value cannot be read.
    List {
        project: PathBuf,
        #[command(flatten)]
        trust: Trust,
    },
}

#[derive(Args)]
struct Trust {
    /// Trust the OPC UA devices with the certificate in this file, besides those that you have
    /// said yes to in the BMS. The simulator has the one of its devices in opcua/server in your
    /// own folder
    #[arg(long = "trust", value_name = "FILE")]
    files: Vec<PathBuf>,
}

impl Trust {
    /// Whom the BMS trusts. It is ready for the devices of `project`.
    async fn security(self, project: &Project) -> Arc<Security> {
        let security = Security::of_user(self.files);
        let mut devices = project.devices.iter();
        if devices.any(|it| it.protocol == Protocol::OpcUa) {
            security.prepare().await;
        }
        Arc::new(security)
    }
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let (Command::Run {
        project: folder, ..
    }
    | Command::List {
        project: folder, ..
    }) = &command;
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
            api,
            trust,
        } => runtime.block_on(run(&folder, project, follow, api, trust)),
        Command::List { trust, .. } => runtime.block_on(list(&project, trust)),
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

async fn run(
    folder: &Path,
    project: Project,
    follow: Option<u16>,
    api: bool,
    trust: Trust,
) -> ExitCode {
    let keys = match read_keys(follow.is_some(), api) {
        Ok(keys) => keys,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    let time_zone = match follow {
        Some(_) => TimeZone::Utc,
        None => TimeZone::Computer,
    };
    let (handle, mut requests) = api::channel();
    let told = api::protocol::Project::new(&project, time_zone);
    if let Some(key) = keys.app {
        match api::listen(told, handle, key).await {
            Ok(port) => println!("{port}"),
            Err(error) => {
                eprintln!("cannot start the local API: {error}");
                return ExitCode::FAILURE;
            }
        }
    }

    // Before the building waits for the BMS.
    let security = trust.security(&project).await;
    let mut clock = match follow {
        None => Clock::of_computer(),
        Some(port) => match Clock::of_building(port, keys.building).await {
            Ok(clock) => clock,
            Err(error) => {
                eprintln!("cannot follow the time of the building: {error}");
                return ExitCode::FAILURE;
            }
        },
    };
    let mut bms = match Bms::with_security(folder, project, security, clock.now()) {
        Ok(bms) => bms,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    let Project { name, devices, .. } = bms.project();
    println!("{name}: {} devices", devices.len());
    if !bms.is_in_control() {
        println!("there is no control.json, so it only reads");
    }
    select! {
        () = bsim_bms::run::run(&mut bms, &mut clock, &mut requests) => {}
        () = app_is_gone(), if api => {}
    }
    ExitCode::SUCCESS
}

/// Waits until standard input is closed.
async fn app_is_gone() {
    let (left, has_left) = oneshot::channel();
    thread::spawn(move || {
        // It ends when the app closes its side, on purpose or because it is gone. An
        // error means the same.
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        left.send(())
    });
    // An error cannot come, and would mean the same.
    let _ = has_left.await;
}

struct Keys {
    /// Empty when no building is followed.
    building: String,
    app: Option<Key>,
}

/// The keys are on standard input, where no other program can see them.
fn read_keys(follow: bool, api: bool) -> Result<Keys, String> {
    let read_line = || {
        let mut line = String::new();
        let read = io::stdin().read_line(&mut line);
        read.map_err(|error| format!("cannot read the key: {error}"))?;
        Ok::<_, String>(line.trim_end().to_owned())
    };
    let building = if follow { read_line()? } else { String::new() };
    let app = if api {
        let key = read_line()?;
        Some(Key::new(&key).map_err(|problem| format!("for the app: {problem}"))?)
    } else {
        None
    };
    Ok(Keys { building, app })
}

async fn list(project: &Project, trust: Trust) -> ExitCode {
    let clock = Clock::of_computer();
    let security = trust.security(project).await;
    let mut poller = Poller::with_security(project, security, clock.now());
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
        println!("{} ({}, {config}): {device}", config.id, config.name);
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
