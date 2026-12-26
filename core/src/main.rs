use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use bsim_core::api::{Folders, Key, Server, Templates};
use bsim_core::clock::followers::Followers;
use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::description::ProtocolName;
use bsim_core::equipment::{Library, OwnEquipment};
use bsim_core::link::{self, Allower, Found, Links, Permissions};
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::template::{self, Chosen, Template};
use bsim_core::model::weather::RealWeather;
use bsim_core::model::{Building, Id, Problem};
use bsim_core::physics::weather;
use bsim_core::points::{PointId, Points};
use bsim_core::protocols::bacnet::{self, Bacnet};
use bsim_core::protocols::modbus::{self, Modbus};
use bsim_core::protocols::opcua::{self, Opcua};
use bsim_core::protocols::{
    AddressBook, AddressList, CannotServe, Device, Protocol, Servers, write_csv, write_json,
};
use bsim_core::recorder::{Channel, Interval, Recorder};
use bsim_core::report::{Report, Reporter};
use bsim_core::simulation::Simulation;
use bsim_core::{equipment, model, recorder};
use chrono::NaiveDate;
use clap::{Parser, Subcommand, ValueEnum, value_parser};
use serde::Deserialize;
use serde_json::json;
use tokio::runtime;

const DAY: Duration = Duration::from_secs(24 * 3600);

/// How long "run" waits for the BMS, in real time.
const TIME_FOR_BMS_TO_COME: Duration = Duration::from_secs(60);

#[derive(Parser)]
#[command(version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// A folder with a type of equipment of your own, which the building can then
    /// use. It can be given more than once. Every type in the folder "equipment" of your
    /// own folder is there without this: "new-equipment" says where that is. If the type has a program, "run" and
    /// "serve" start it when you have allowed that, or wait until you have started it
    #[arg(long, global = true, value_name = "FOLDER")]
    equipment: Vec<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Check a building folder and print its problems, or "ok" with a warning for everything
    /// that is not connected
    Check {
        folder: PathBuf,
        /// Also check that the building can go on from this saved moment. After "ok" comes
        /// a line for each thing that does not match
        #[arg(long, value_name = "FILE")]
        moment: Option<PathBuf>,
    },
    /// Run a building without a window, and write what happened to a file
    ///
    /// With --followers, its BMS runs along. The first line on standard input is then the
    /// key that `bsim-bms run --follow` connects with, at least 32 letters, digits, "-" and
    /// "_". The first line on standard output is the port to follow, and the next ones say
    /// where each device is, as "serve" does. The run begins when the BMS has come, and
    /// fails when the BMS leaves.
    Run {
        folder: PathBuf,
        /// Go on from this saved moment, and not from the start of the building
        #[arg(long, value_name = "FILE", conflicts_with = "weather")]
        moment: Option<PathBuf>,
        /// Serve the devices on the network, and wait for a BMS in each step that it asks for
        #[arg(long)]
        followers: bool,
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
        /// The port for the first program that you start yourself. The others
        /// follow. With 0, each gets any port that is free
        #[arg(long, value_name = "PORT", default_value_t = link::FIRST_PORT)]
        link_port: u16,
        /// Run with real weather, in place of what the building says, for example
        /// "stockholm-2019"
        #[arg(long, value_name = "YEAR", value_parser = id)]
        weather: Option<Id>,
        /// The day of that year that the weather begins with, for example "2019-07-22".
        /// Without it, the day with the same date as the start of the run
        #[arg(long, value_name = "DATE", requires = "weather")]
        weather_from: Option<NaiveDate>,
        /// The CSV file to write
        #[arg(long, value_name = "FILE", required_unless_present = "report")]
        out: Option<PathBuf>,
        /// Write a JSON file that says whether the heat adds up, and how warm each room was in
        /// each hour
        #[arg(long, value_name = "FILE")]
        report: Option<PathBuf>,
        /// With --followers, the Modbus TCP port of the first device. With 0, each gets any
        /// port that is free
        #[arg(long, value_name = "PORT", default_value_t = modbus::FIRST_PORT)]
        modbus_port: u16,
        /// With --followers, the port of the router that all BACnet devices are behind. With
        /// 0, it gets any port that is free
        #[arg(long, value_name = "PORT", default_value_t = bacnet::PORT)]
        bacnet_port: u16,
        /// With --followers, the OPC UA port of the first device. With 0, each gets any port
        /// that is free
        #[arg(long, value_name = "PORT", default_value_t = opcua::FIRST_PORT)]
        opcua_port: u16,
    },
    /// Print how to reach each device and its points over the network
    Addresses {
        folder: PathBuf,
        #[arg(long, value_enum, default_value_t = Format::Csv)]
        format: Format,
        /// Only those of this protocol
        #[arg(long, value_enum, value_name = "PROTOCOL")]
        protocol: Option<ProtocolName>,
        /// Write a CSV and a JSON file for each device to this folder instead. Those for
        /// BACnet/IP and OPC UA go in the folders "bacnet-ip" and "opc-ua" in it
        #[arg(long, value_name = "FOLDER", conflicts_with = "format")]
        out: Option<PathBuf>,
        /// Write the device list of a BMS project to this folder instead: a JSON file for each
        /// device, over the protocol that is usual for its type
        #[arg(long, value_name = "FOLDER", conflicts_with_all = ["format", "out", "protocol"])]
        for_bms: Option<PathBuf>,
        /// The Modbus TCP port of the first device. The others follow
        #[arg(long, value_name = "PORT", default_value_t = modbus::FIRST_PORT, value_parser = value_parser!(u16).range(1..))]
        modbus_port: u16,
        /// The BACnet/IP port of the router that all BACnet devices are behind
        #[arg(long, value_name = "PORT", default_value_t = bacnet::PORT, value_parser = value_parser!(u16).range(1..))]
        bacnet_port: u16,
        /// The OPC UA port of the first device. The others follow
        #[arg(long, value_name = "PORT", default_value_t = opcua::FIRST_PORT, value_parser = value_parser!(u16).range(1..))]
        opcua_port: u16,
    },
    /// Run a building in real time for an app that connects to it
    ///
    /// The first line on standard input is the key that the app connects with: at
    /// least 32 letters, digits, "-" and "_", made anew for each start. The first
    /// line on standard output is the port to connect to on 127.0.0.1. The run
    /// ends when standard input is closed, which also happens when the app is gone.
    ///
    /// Each device also has an address of its own on the network, for any program.
    /// The next lines on standard output say where, one for each device and protocol. After them
    /// comes one for each piece of equipment that waits for a program that you start
    /// yourself, for example from a debugger. When a device is added to the building
    /// while it runs, a line for it follows later.
    ///
    /// The simulator starts no program that nobody has allowed. The local API says
    /// which program is asked about, but it cannot allow one. For that, write a line
    /// like this to standard input, with the "fingerprint" of the program:
    /// {"type":"allow-program","equipment":"heater-1","fingerprint":"…"}
    Serve {
        folder: PathBuf,
        /// Go on from this saved moment, and not from the start of the building
        #[arg(long, value_name = "FILE")]
        moment: Option<PathBuf>,
        /// Let a BMS follow the simulated time, and wait for it at every speed. The
        /// second line on standard input is then the key that `bsim-bms run
        /// --follow` connects with, which must differ from the first. The second
        /// line on standard output is the port to follow
        #[arg(long)]
        followers: bool,
        /// The Modbus TCP port of the first device. The others follow. With 0,
        /// each gets any port that is free
        #[arg(long, value_name = "PORT", default_value_t = modbus::FIRST_PORT)]
        modbus_port: u16,
        /// The BACnet/IP port of the router that all BACnet devices are behind. With 0,
        /// it gets any port that is free
        #[arg(long, value_name = "PORT", default_value_t = bacnet::PORT)]
        bacnet_port: u16,
        /// The OPC UA port of the first device. The others follow. With 0, each gets any
        /// port that is free
        #[arg(long, value_name = "PORT", default_value_t = opcua::FIRST_PORT)]
        opcua_port: u16,
        /// The port for the first program that you start yourself. The others
        /// follow. With 0, each gets any port that is free
        #[arg(long, value_name = "PORT", default_value_t = link::FIRST_PORT)]
        link_port: u16,
        /// A folder with templates that the app can copy, besides those in the folder
        /// "templates" of your own folder
        #[arg(long, value_name = "FOLDER")]
        templates: Option<PathBuf>,
    },
    /// Print the templates that there are, and what can be chosen for a copy, as JSON
    ///
    /// It is what the local API answers to "list-templates", for when no building runs.
    Templates {
        /// A folder with templates, besides those in the folder "templates" of your own
        /// folder
        #[arg(long, value_name = "FOLDER")]
        templates: Option<PathBuf>,
    },
    /// Make a building of your own from a template
    ///
    /// Prints its folder and the saved moment to open it from, as JSON.
    CopyTemplate {
        /// The "id" that "templates" prints
        #[arg(value_parser = id)]
        template: Id,
        /// The folder for the building, which must be new or empty
        folder: PathBuf,
        /// What to choose, as JSON by the ids of the options, for example
        /// '{"name":"My office","people":25}'. The others keep their default
        #[arg(long, value_name = "JSON", value_parser = options, default_value = "{}")]
        options: Options,
        /// As for "templates"
        #[arg(long, value_name = "FOLDER")]
        templates: Option<PathBuf>,
    },
    /// Make the saved moments of a template again, after a change to it
    ///
    /// Each is the building after some days, so that a copy is at normal temperatures from
    /// the start. templates/README.md says more.
    MakeMoments {
        /// The folder of the template
        folder: PathBuf,
        /// How many simulated days the building runs before each moment
        #[arg(long, value_name = "N", default_value_t = 7, value_parser = value_parser!(u32).range(1..=365))]
        days: u32,
    },
    /// Allow the programs of the equipment in a building to start on this computer
    ///
    /// Equipment from someone else can come with a program. The simulator starts it only
    /// when you have allowed that, and asks again when the command or a file of the
    /// program has changed. "serve" lets the app ask you. "run" cannot ask.
    Allow {
        folder: PathBuf,
        /// Allow all of them without a question
        #[arg(long)]
        yes: bool,
    },
    /// Make a folder for a new type of equipment of your own
    ///
    /// It has a small heater that works as it is. Change it into what you want. A
    /// building that runs reads it again each time that you save it, and the app says what
    /// is wrong with it. docs/new-equipment.md says more.
    NewEquipment {
        /// What it is called, for example "Smart heater"
        name: String,
        /// Where to make the folder. Without this, it is in your own folder, where every
        /// building and the app find it
        #[arg(long = "in", value_name = "FOLDER")]
        parent: Option<PathBuf>,
    },
    /// Copy a type of equipment, such as an example, into your own folder
    ///
    /// Every building and the app then find it, and you can change it there. The app does
    /// the same when you choose an example.
    CopyEquipment {
        /// The folder with its equipment.json
        folder: PathBuf,
        /// Where to copy the folder to. Without this, it is your own folder
        #[arg(long = "in", value_name = "FOLDER")]
        parent: Option<PathBuf>,
    },
}

/// What the app writes to the standard input of "serve" while the building runs.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum FromApp {
    /// A person allows the program with this fingerprint.
    AllowProgram { equipment: Id, fingerprint: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Csv,
    Json,
}

fn main() -> ExitCode {
    let Cli { command, equipment } = Cli::parse();
    match &command {
        Command::NewEquipment { name, parent } => {
            return new_equipment(parent.clone(), |parent| equipment::create(parent, name));
        }
        Command::CopyEquipment { folder, parent } => {
            return new_equipment(parent.clone(), |parent| equipment::copy(parent, folder));
        }
        _ => {}
    }
    let own = OwnEquipment {
        types: equipment,
        all: equipment::folder_of_user(),
    };
    let library = match library_with(&own) {
        Ok(library) => library,
        Err(problems) => {
            for problem in problems {
                eprintln!("{problem}");
            }
            return ExitCode::FAILURE;
        }
    };
    match command {
        Command::Check { folder, moment } => check(&folder, moment.as_deref(), &library),
        Command::Run {
            folder,
            moment,
            followers,
            batch: _,
            days,
            record,
            interval,
            link_port,
            weather,
            weather_from,
            out,
            report,
            modbus_port,
            bacnet_port,
            opcua_port,
        } => match load(&folder, &library)
            .and_then(|it| with_weather(it, weather, weather_from))
            .map(|it| start(it, moment.as_deref()))
        {
            Some(Ok(clock)) => {
                let network = Protocols::at(modbus_port, bacnet_port, opcua_port);
                let options = RunOptions {
                    days,
                    record,
                    interval,
                    link_port,
                    out,
                    report,
                    network: followers.then_some(network),
                };
                run(clock, options)
            }
            Some(Err(problem)) => {
                eprintln!("{problem}");
                ExitCode::FAILURE
            }
            None => ExitCode::FAILURE,
        },
        Command::Addresses {
            folder,
            format,
            protocol,
            out,
            for_bms,
            modbus_port,
            bacnet_port,
            opcua_port,
        } => match load(&folder, &library) {
            Some(building) => {
                let all = Protocols::at(modbus_port, bacnet_port, opcua_port);
                let mut protocols = all.all().to_vec();
                protocols.retain(|it| protocol.is_none_or(|chosen| chosen == it.name()));
                match for_bms {
                    Some(folder) => addresses_for_bms(building, &folder, &protocols),
                    None => addresses(building, format, out.as_deref(), &protocols),
                }
            }
            None => ExitCode::FAILURE,
        },
        Command::Serve {
            folder,
            moment,
            followers,
            modbus_port,
            bacnet_port,
            opcua_port,
            link_port,
            templates,
        } => match load(&folder, &library).map(|it| start(it, moment.as_deref())) {
            Some(Ok(clock)) => {
                let protocols = Protocols::at(modbus_port, bacnet_port, opcua_port);
                let folders = Folders {
                    building: std::path::absolute(folder).ok(),
                    recordings: recorder::folder_of_user(),
                    templates: templates.and_then(|it| std::path::absolute(it).ok()),
                    own_templates: template::folder_of_user(),
                };
                serve(clock, folders, own, followers, protocols, link_port)
            }
            Some(Err(problem)) => {
                eprintln!("{problem}");
                ExitCode::FAILURE
            }
            None => ExitCode::FAILURE,
        },
        Command::Templates { templates } => {
            let (templates, problems) = all_templates(templates).list_now();
            println!(
                "{}",
                json!({ "templates": templates, "problems": problems })
            );
            ExitCode::SUCCESS
        }
        Command::CopyTemplate {
            template,
            folder,
            options,
            templates,
        } => copy_template(
            &all_templates(templates),
            &template,
            &folder,
            &options,
            &library,
        ),
        Command::MakeMoments { folder, days } => make_moments(&folder, days, &library),
        Command::Allow { folder, yes } => match load(&folder, &library) {
            Some(building) => allow(&building, yes),
            None => ExitCode::FAILURE,
        },
        Command::NewEquipment { .. } | Command::CopyEquipment { .. } => {
            unreachable!("it needs no equipment, and is done")
        }
    }
}

/// The built-in equipment types, and your own. A mistake in a type that was named with
/// `--equipment` is an error. One in your own folder is only told, because the building may
/// not need that type.
fn library_with(own: &OwnEquipment) -> Result<Library, Vec<Problem>> {
    let named = OwnEquipment {
        all: None,
        ..own.clone()
    };
    let named = named.read();
    if !named.problems.is_empty() {
        return Err(named.problems);
    }
    let found = own.read();
    for problem in &found.problems {
        eprintln!("your own equipment has a mistake: {problem}");
    }
    Ok(found.with_built_in())
}

/// Makes a folder for a new type of equipment, and says how to go on.
fn new_equipment(
    parent: Option<PathBuf>,
    make: impl FnOnce(&Path) -> Result<PathBuf, String>,
) -> ExitCode {
    let is_found = parent.is_none();
    let Some(parent) = parent.or_else(equipment::folder_of_user) else {
        eprintln!("you have no folder of your own. Use --in to say where to make it");
        return ExitCode::FAILURE;
    };
    let folder = match make(&parent) {
        Ok(folder) => folder,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    println!("{}", folder.display());
    println!("Change equipment.json there. docs/new-equipment.md says how.");
    if is_found {
        println!("It is in the app now, under \"Add equipment\".");
    } else {
        println!("Use --equipment with this folder to give it to a building.");
    }
    ExitCode::SUCCESS
}

type Options = BTreeMap<Id, Chosen>;

fn options(json: &str) -> Result<Options, String> {
    serde_json::from_str(json).map_err(|error| error.to_string())
}

/// Those in this folder, and those of the user.
fn all_templates(folder: Option<PathBuf>) -> Templates {
    let folder = folder.and_then(|it| std::path::absolute(it).ok());
    Templates::new(folder, template::folder_of_user())
}

/// Makes a building from a template, and prints where it is.
fn copy_template(
    templates: &Templates,
    id: &Id,
    folder: &Path,
    options: &Options,
    library: &Library,
) -> ExitCode {
    match templates.copy_now(id, folder, options, library) {
        Ok(copied) => {
            println!(
                "{}",
                json!({ "folder": copied.folder, "moment": copied.moment })
            );
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

fn id(text: &str) -> Result<Id, String> {
    Id::try_from(text.to_owned())
}

fn interval(seconds: &str) -> Result<Interval, String> {
    let seconds = seconds.parse().ok();
    let interval = seconds.and_then(Interval::from_seconds);
    interval.ok_or_else(|| "must be a multiple of 0.5 seconds, and more than 0".to_owned())
}

fn check(folder: &Path, moment: Option<&Path>, library: &Library) -> ExitCode {
    let building = match model::file::load(folder, library) {
        Ok(building) => building,
        Err(problems) => {
            for problem in problems {
                println!("{problem}");
            }
            return ExitCode::FAILURE;
        }
    };
    let open = building.unconnected();
    match start(building, moment) {
        Ok(clock) => {
            println!("ok");
            for problem in open {
                println!("warning: {problem}. The equipment does nothing until it is connected");
            }
            for difference in clock
                .simulated()
                .differences()
                .into_iter()
                .flat_map(|it| &**it)
            {
                println!("{difference}");
            }
            ExitCode::SUCCESS
        }
        Err(problem) => {
            println!("{problem}");
            ExitCode::FAILURE
        }
    }
}

/// Puts the building on a clock, at its start or at a saved moment. The error says why it
/// cannot go on from that.
fn start(building: Building, moment: Option<&Path>) -> Result<Clock<Simulation>, String> {
    let Some(file) = moment else {
        return Ok(Simulation::start(building));
    };
    let moment = SavedMoment::load(file).map_err(|problem| problem.to_string())?;
    let clock = Simulation::start_from(building, &moment);
    clock.map_err(|reason| format!("{}: {reason}", file.display()))
}

/// The options of "run" that are not about where it starts.
struct RunOptions {
    days: u32,
    record: Vec<Channel>,
    interval: Interval,
    link_port: u16,
    out: Option<PathBuf>,
    report: Option<PathBuf>,
    /// `None` when no BMS runs along.
    network: Option<Protocols>,
}

/// Every protocol that devices can speak.
struct Protocols {
    modbus: Modbus,
    bacnet: Bacnet,
    opcua: Opcua,
}

impl Protocols {
    /// At these ports.
    fn at(modbus: u16, bacnet: u16, opcua: u16) -> Self {
        Self {
            modbus: Modbus::new(modbus),
            bacnet: Bacnet::new(bacnet),
            opcua: Opcua::new(opcua, opcua::folder_of_user()),
        }
    }

    fn all(&self) -> [&dyn Protocol; 3] {
        [&self.modbus, &self.bacnet, &self.opcua]
    }
}

fn run(mut clock: Clock<Simulation>, options: RunOptions) -> ExitCode {
    let permissions = Permissions::of_user();
    match link::not_allowed(clock.simulated().building(), &permissions) {
        Ok(programs) if programs.is_empty() => {}
        Ok(programs) => {
            for (equipment, program) in programs {
                eprintln!("nobody has allowed the program of {equipment} to start:");
                eprintln!("{}", describe(&program));
            }
            eprintln!("Look at it, and use \"bsim-core allow\" with this building to allow it");
            return ExitCode::FAILURE;
        }
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    }
    let points = clock.simulated().points();
    let channels = if options.record.is_empty() {
        every_point(points).map(Channel::from).collect()
    } else {
        options.record
    };
    let recorder = match Recorder::new(points, channels, options.interval) {
        Ok(recorder) => recorder,
        Err(problem) => {
            eprintln!("cannot record: {problem}. The building has these points:");
            for point in every_point(points) {
                eprintln!("  {point}");
            }
            return ExitCode::FAILURE;
        }
    };

    // After everything that can be wrong with the options. It ends the programs
    // when it is dropped.
    let control = clock.control();
    let links = match Links::start(clock.simulated(), control, options.link_port, &permissions) {
        Ok(links) => links,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    for (equipment, port) in links.awaited() {
        println!("waiting for the program of {equipment} on 127.0.0.1:{port}");
    }

    let along = match options.network.map(|it| Along::start(&clock, it)) {
        None => None,
        Some(Ok(along)) => Some(along),
        Some(Err(problem)) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    let writes = Writes {
        csv: options.out.as_deref().map(|it| (it, recorder)),
        report: options.report.as_deref(),
    };
    let days = options.days;
    let real = match write_run(&mut clock, writes, days, along.as_ref()) {
        Ok(real) => real,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    let speed = f64::from(days) * 24.0 * 3600.0 / real;
    println!("{days} simulated days in {real:.1} s ({speed:.0}x)");
    ExitCode::SUCCESS
}

/// The network and the BMS of a building in "run".
struct Along {
    followers: Followers,
    _devices: Servers,
}

impl Along {
    /// Serves the devices, says where they are, and waits until the BMS has come.
    fn start(clock: &Clock<Simulation>, protocols: Protocols) -> Result<Self, String> {
        let key = read_line().and_then(|it| Key::new(&it));
        let key = key.map_err(|error| format!("no key on standard input: {error}"))?;
        let control = clock.control();
        let devices = Servers::start(&protocols.all(), clock.simulated(), control.clone());
        let devices = devices.map_err(|problem| problem.to_string())?;
        let followers = Followers::start(control, key)
            .map_err(|error| format!("cannot let a BMS follow the time: {error}"))?;
        println!("{}", followers.port());
        say_where(devices.address_lists(), &mut BTreeSet::new());
        #[expect(clippy::disallowed_methods, reason = "it only waits for a program")]
        let begun = Instant::now();
        while !followers.has_come() {
            if begun.elapsed() > TIME_FOR_BMS_TO_COME {
                return Err("no BMS has come to follow the time".to_owned());
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(Self {
            followers,
            _devices: devices,
        })
    }
}

/// Makes the saved moments of a template, and prints their files.
fn make_moments(folder: &Path, days: u32, library: &Library) -> ExitCode {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    let template = match Template::load(&folder) {
        Ok(template) => template,
        Err(problems) => {
            for problem in problems {
                eprintln!("{problem}");
            }
            return ExitCode::FAILURE;
        }
    };
    match template.make_moments(days * DAY, library) {
        Ok(files) => {
            for file in files {
                println!("{}", file.display());
            }
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

/// Asks about each program that nobody has allowed yet.
fn allow(building: &Building, yes: bool) -> ExitCode {
    let permissions = Permissions::of_user();
    let programs = match link::not_allowed(building, &permissions) {
        Ok(programs) => programs,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    let mut are_all_allowed = true;
    for (equipment, program) in programs {
        // Two pieces of equipment of one type have the same program.
        if permissions.is_allowed(&program) {
            continue;
        }
        println!("the program of {equipment}:\n{}", describe(&program));
        if !yes {
            print!("Allow it to start on this computer? [y/N] ");
            let _ = io::stdout().flush();
            let answer = read_line().unwrap_or_default();
            if !matches!(answer.trim(), "y" | "Y" | "yes") {
                are_all_allowed = false;
                continue;
            }
        }
        if let Err(error) = permissions.allow(&program) {
            eprintln!("cannot store your permission: {error}");
            return ExitCode::FAILURE;
        }
        println!("allowed");
    }
    if are_all_allowed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// What a person must know to decide about a program.
fn describe(program: &Found) -> String {
    let mut text = format!("  {}", program.path.display());
    for argument in &program.arguments {
        text.push_str(&format!(" {argument:?}"));
    }
    if let Some(folder) = &program.folder {
        text.push_str(&format!("\n  in {}", folder.display()));
    }
    text
}

fn every_point(points: &Points) -> impl Iterator<Item = PointId> {
    let points = points.iter();
    points.map(|(device, spec, _)| PointId::new(device.clone(), spec.value.id.clone()))
}

/// What "run" writes.
struct Writes<'a> {
    csv: Option<(&'a Path, Recorder)>,
    report: Option<&'a Path>,
}

/// Runs the building and writes the files. The CSV file depends only on the building and the
/// options, so that two runs can be compared. Returns the real seconds that the steps took.
fn write_run(
    clock: &mut Clock<Simulation>,
    Writes { csv, report }: Writes,
    days: u32,
    along: Option<&Along>,
) -> Result<f64, String> {
    // Before the run, so that a wrong path does not cost a long wait.
    let create = |path: &Path| {
        let file = File::create(path).map_err(|error| cannot_write(path, &error))?;
        Ok::<_, String>(BufWriter::new(file))
    };
    let mut csv = match csv {
        Some((path, recorder)) => Some((path, recorder, create(path)?)),
        None => None,
    };
    let report = match report {
        Some(path) => Some((path, create(path)?)),
        None => None,
    };

    let control = clock.control();
    let first = control.status().now;
    let end = first.step() + u64::from(days) * steps_in(DAY);
    let mut reporter = report
        .is_some()
        .then(|| Reporter::new(first, clock.simulated()));
    #[expect(clippy::disallowed_methods, reason = "it only measures the run")]
    let begun = Instant::now();
    control.set_mode(Mode::Batch);
    loop {
        let now = control.status().now;
        if let Some((_, recorder, _)) = &mut csv {
            recorder.record(now, clock.simulated().points());
        }
        if now.step() >= end {
            break;
        }
        if along.is_some_and(|it| it.followers.has_lost_one()) {
            return Err(format!(
                "the BMS has left the run at {}, or did not answer in time",
                now.date_time()
            ));
        }
        let interval = csv
            .as_ref()
            .map(|(_, recorder, _)| recorder.interval().steps());
        // The report needs every step. Others only stop where a sample is due.
        let next = match (&reporter, interval) {
            (None, Some(interval)) if along.is_none() => (now.step() / interval + 1)
                .saturating_mul(interval)
                .min(end),
            _ => now.step() + 1,
        };
        clock.run_until(next);
        if let Some(reporter) = &mut reporter {
            reporter.record(control.status().now, clock.simulated());
        }
    }
    let real = begun.elapsed().as_secs_f64();

    if let Some((path, recorder, mut file)) = csv {
        let written = recorder.write_csv(&mut file).and_then(|()| file.flush());
        written.map_err(|error| cannot_write(path, &error))?;
    }
    if let Some((reporter, (path, file))) = reporter.zip(report) {
        let written = write_report(&reporter.finish(real), file);
        written.map_err(|error| cannot_write(path, &error))?;
    }
    Ok(real)
}

fn write_report(report: &Report, mut file: impl Write) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut file, report)?;
    writeln!(file)?;
    file.flush()
}

fn cannot_write(path: &Path, error: &io::Error) -> String {
    format!("cannot write {}: {error}", path.display())
}

fn addresses(
    building: Building,
    format: Format,
    out: Option<&Path>,
    protocols: &[&dyn Protocol],
) -> ExitCode {
    let devices = Device::all(Simulation::start(building).simulated());
    let lists = protocols.iter().flat_map(|it| it.address_lists(&devices));
    let lists: Vec<_> = lists.collect();
    let written = match (out, format) {
        (Some(out), _) => write_address_files(&lists, out),
        (None, Format::Csv) => write_csv(&lists, io::stdout().lock()),
        (None, Format::Json) => write_json(&lists, io::stdout().lock()),
    };
    if let Err(error) = written {
        eprintln!("cannot write the addresses: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Each device once, over its usual protocol. One that does not speak that has the first of its
/// others.
fn addresses_for_bms(building: Building, folder: &Path, protocols: &[&dyn Protocol]) -> ExitCode {
    let equipment = building.equipment().iter();
    let usual = equipment.map(|it| (it.id.clone(), building.type_of(it).protocol));
    let usual: BTreeMap<_, _> = usual.collect();
    let devices = Device::all(Simulation::start(building).simulated());
    let mut lists: BTreeMap<Id, AddressList> = BTreeMap::new();
    for list in protocols.iter().flat_map(|it| it.address_lists(&devices)) {
        let is_usual = usual.get(&list.device) == Some(&list.protocol);
        if is_usual || !lists.contains_key(&list.device) {
            lists.insert(list.device.clone(), list);
        }
    }
    let written = fs::create_dir_all(folder).and_then(|()| {
        lists.values().try_for_each(|list| {
            write_json(
                list,
                File::create(folder.join(format!("{}.json", list.device)))?,
            )
        })
    });
    if let Err(error) = written {
        eprintln!("cannot write the addresses: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Those for Modbus TCP lie in the folder itself, because that is where a BMS project has them.
fn write_address_files(lists: &[AddressList], folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    for list in lists {
        let folder = match list.protocol {
            ProtocolName::ModbusTcp => folder.to_owned(),
            protocol => folder.join(protocol.to_string()),
        };
        fs::create_dir_all(&folder)?;
        let file = |ending| File::create(folder.join(format!("{}.{ending}", list.device)));
        write_csv([list], file("csv")?)?;
        write_json(list, file("json")?)?;
    }
    Ok(())
}

fn serve(
    mut clock: Clock<Simulation>,
    folders: Folders,
    own: OwnEquipment,
    followers: bool,
    protocols: Protocols,
    link_port: u16,
) -> ExitCode {
    let (key, followers_key) = match read_keys(followers) {
        Ok(keys) => keys,
        Err(error) => {
            eprintln!("no key on standard input: {error}");
            return ExitCode::FAILURE;
        }
    };
    let control = clock.control();
    let devices = match Servers::start(&protocols.all(), clock.simulated(), control.clone()) {
        Ok(devices) => devices,
        Err(problem) => {
            let option = match problem {
                CannotServe::NoRouter { .. } => "--bacnet-port to choose another port",
                CannotServe::CannotListen {
                    protocol: ProtocolName::OpcUa,
                    ..
                } => "--opcua-port to choose other ports",
                _ => "--modbus-port to choose other ports",
            };
            eprintln!("{problem}. Use {option}");
            return ExitCode::FAILURE;
        }
    };
    let server = match Server::start_in(folders, control.clone(), key, devices.address_book()) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("cannot start the local API: {error}");
            return ExitCode::FAILURE;
        }
    };
    let followers = followers_key.map(|key| Followers::start(control.clone(), key));
    let followers = match followers.transpose() {
        Ok(followers) => followers,
        Err(error) => {
            eprintln!("cannot let a BMS follow the time: {error}");
            return ExitCode::FAILURE;
        }
    };
    let permissions = Permissions::of_user();
    let links = Links::start(clock.simulated(), control.clone(), link_port, &permissions);
    let links = match links {
        Ok(links) => links,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = own.follow(control.clone()) {
        eprintln!("cannot follow your own equipment: {error}");
        return ExitCode::FAILURE;
    }
    println!("{}", server.port());
    if let Some(followers) = &followers {
        println!("{}", followers.port());
    }
    let mut said = BTreeSet::new();
    say_where(devices.address_lists(), &mut said);
    for (equipment, port) in links.awaited() {
        let _ = writeln!(io::stdout(), "{equipment} equipment-link 127.0.0.1:{port}");
    }

    let book = devices.address_book();
    thread::spawn(move || say_where_new_ones_are(book, said));
    control.set_mode(Mode::Live);
    let allower = links.allower();
    thread::spawn(move || {
        listen_to_app(&allower);
        control.stop();
    });
    clock.run();
    ExitCode::SUCCESS
}

/// Prints a line for each device that is not in `said` yet, or has another address.
fn say_where(lists: &[AddressList], said: &mut BTreeSet<String>) {
    for list in lists {
        let AddressList {
            device,
            protocol,
            host,
            port,
            device_number,
            unit_number,
            ..
        } = list;
        let mut line = format!("{device} {protocol} {host}:{port}");
        if let Some(number) = device_number {
            line.push_str(&format!(" device {number}"));
        }
        if let Some(number) = unit_number {
            line.push_str(&format!(" unit {number}"));
        }
        if !said.contains(&line) {
            // An app that only wanted the first line may not listen any more.
            let _ = writeln!(io::stdout(), "{line}");
            said.insert(line);
        }
    }
}

/// Does that for each device that is added, until the devices are not served any more.
fn say_where_new_ones_are(mut book: AddressBook, mut said: BTreeSet<String>) {
    let Ok(runtime) = runtime::Builder::new_current_thread().build() else {
        return;
    };
    while let Some(lists) = runtime.block_on(book.changed()) {
        say_where(&lists, &mut said);
    }
}

/// Returns when the app closes its side, on purpose or because it is gone. An error
/// means the same.
fn listen_to_app(allower: &Allower) {
    for line in io::stdin().lines() {
        let Ok(line) = line else { return };
        match serde_json::from_str(&line) {
            Ok(FromApp::AllowProgram {
                equipment,
                fingerprint,
            }) => allower.allow(&equipment, &fingerprint),
            Err(error) => {
                let _ = writeln!(io::stderr(), "cannot understand the app: {error}");
            }
        }
    }
}

/// The key of the app, and that of the BMS if it is to follow the time.
fn read_keys(followers: bool) -> Result<(Key, Option<Key>), String> {
    let app = read_line()?;
    let key = Key::new(&app)?;
    if !followers {
        return Ok((key, None));
    }
    let bms = read_line()?;
    if bms == app {
        // With it, the BMS could see and change everything over the local API.
        return Err("the BMS must have a key of its own".to_owned());
    }
    let bms = Key::new(&bms).map_err(|error| format!("for the BMS: {error}"))?;
    Ok((key, Some(bms)))
}

fn read_line() -> Result<String, String> {
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line);
    read.map_err(|error| error.to_string())?;
    Ok(line.trim_end().to_owned())
}

/// Gives the building the real weather that was asked for, or prints why there is none.
fn with_weather(building: Building, year: Option<Id>, from: Option<NaiveDate>) -> Option<Building> {
    let Some(year) = year else {
        return Some(building);
    };
    let start = building.start().date();
    let known = weather::years().get(&year);
    let weather = RealWeather {
        from: from.unwrap_or_else(|| known.map_or(start, |it| it.same_day(start))),
        year,
        since: None,
    };
    match building.with_weather(weather) {
        Ok(building) => Some(building),
        Err(problem) => {
            eprintln!("cannot use the weather: {problem}");
            None
        }
    }
}

/// Reads a building, or prints its problems.
fn load(folder: &Path, library: &Library) -> Option<Building> {
    match model::file::load(folder, library) {
        Ok(building) => Some(building),
        Err(problems) => {
            for problem in problems {
                eprintln!("{problem}");
            }
            None
        }
    }
}
