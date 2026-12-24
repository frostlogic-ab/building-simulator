//! The project folder of the BMS: which devices there are, and how to reach them.
//!
//! | File | Content |
//! |---|---|
//! | `project.json` | The name, and how often devices are read |
//! | `devices/*.json` | The address list of each device, as `bsim-core addresses --out` writes it |
//!
//! The devices are in the order of their file names.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;

/// The version of the project format that this program reads.
pub const FORMAT_VERSION: u32 = 1;

const PROJECT: &str = "project.json";
const DEVICES: &str = "devices";

/// All that the BMS is told about the building.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    pub poll: Poll,
    pub devices: Vec<Device>,
}

/// How devices are read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Poll {
    /// From one reading to the next, in the time of the BMS.
    pub interval: Duration,
    /// How long a device may take to connect, and to answer each request. This is
    /// always in real time, because the network is real.
    pub timeout: Duration,
    /// How many readings in a row must fail before a device is silent.
    pub tries: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile {
    format_version: u32,
    name: String,
    poll: PollSettings,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PollSettings {
    interval_s: f64,
    timeout_s: f64,
    tries: u32,
}

/// The address list of one device. A list may say more than the BMS needs, so
/// other fields are allowed.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Device {
    #[serde(rename = "device")]
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub host: IpAddr,
    pub port: u16,
    pub points: Vec<Point>,
}

/// Where a point is, and how to understand what is read there.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Point {
    #[serde(rename = "point")]
    pub id: String,
    pub access: Access,
    pub table: Table,
    /// The number that is sent, from 0 in each table.
    pub address: u16,
    pub data_type: DataType,
    pub kind: Kind,
    /// The value is what the register holds times this.
    pub scale: f64,
    pub unit: Option<String>,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    ModbusTcp,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    Read,
    ReadWrite,
}

/// A table of Modbus registers. Each has addresses of its own.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "kebab-case")]
pub enum Table {
    Input,
    Holding,
}

/// How the bits of a register are to be read.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum DataType {
    Int16,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Number,
    /// 0 for off and 1 for on.
    Switch,
}

impl Device {
    pub fn address(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Input => "input",
            Self::Holding => "holding",
        })
    }
}

/// Why a project cannot be used.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub file: PathBuf,
    pub text: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file.display(), self.text)
    }
}

impl std::error::Error for Problem {}

impl Project {
    /// Reads the project in `folder`.
    ///
    /// # Errors
    /// The first problem that is found.
    pub fn load(folder: &Path) -> Result<Self, Problem> {
        let file = folder.join(PROJECT);
        let project: ProjectFile = read(&file)?;
        let poll = check_project(&project).map_err(|text| Problem { file, text })?;

        let mut devices: Vec<Device> = Vec::new();
        for file in device_files(&folder.join(DEVICES))? {
            let device = read(&file)?;
            check_device(&device, &devices).map_err(|text| Problem { file, text })?;
            devices.push(device);
        }
        Ok(Self {
            name: project.name,
            poll,
            devices,
        })
    }
}

fn device_files(folder: &Path) -> Result<Vec<PathBuf>, Problem> {
    let files = fs::read_dir(folder).and_then(|entries| {
        let files = entries.map(|entry| Ok(entry?.path()));
        files.collect::<Result<Vec<_>, std::io::Error>>()
    });
    let mut files = files.map_err(|error| Problem {
        file: folder.to_owned(),
        text: format!("cannot read the folder: {error}"),
    })?;
    files.retain(|it| it.extension().is_some_and(|ending| ending == "json"));
    files.sort();
    Ok(files)
}

fn read<T: DeserializeOwned>(file: &Path) -> Result<T, Problem> {
    let problem = |text| Problem {
        file: file.to_owned(),
        text,
    };
    let text = fs::read_to_string(file).map_err(|it| problem(format!("cannot read it: {it}")))?;
    let mut json = serde_json::Deserializer::from_str(&text);
    let content = serde_path_to_error::deserialize(&mut json);
    let content = content.map_err(|it| problem(it.to_string()))?;
    json.end().map_err(|it| problem(it.to_string()))?;
    Ok(content)
}

fn check_project(project: &ProjectFile) -> Result<Poll, String> {
    let ProjectFile {
        format_version,
        poll,
        ..
    } = project;
    if *format_version != FORMAT_VERSION {
        return Err(format!(
            "format_version: this program reads version {FORMAT_VERSION}, not {format_version}"
        ));
    }
    let time = |name, seconds| match Duration::try_from_secs_f64(seconds) {
        Ok(time) if !time.is_zero() => Ok(time),
        _ => Err(format!("poll.{name}: must be more than 0 seconds")),
    };
    let interval = time("interval_s", poll.interval_s)?;
    let timeout = time("timeout_s", poll.timeout_s)?;
    if timeout >= interval {
        return Err("poll.timeout_s: must be shorter than interval_s".to_owned());
    }
    if poll.tries == 0 {
        return Err("poll.tries: must be at least 1".to_owned());
    }
    Ok(Poll {
        interval,
        timeout,
        tries: poll.tries,
    })
}

fn check_device(device: &Device, others: &[Device]) -> Result<(), String> {
    if others.iter().any(|it| it.id == device.id) {
        return Err(format!("device: there are two with the name {}", device.id));
    }
    if let Some(other) = others.iter().find(|it| it.address() == device.address()) {
        let address = device.address();
        return Err(format!("port: {} is already at {address}", other.id));
    }
    let mut ids = BTreeSet::new();
    let mut registers = BTreeSet::new();
    for point in &device.points {
        let Point { id, address, .. } = point;
        if !ids.insert(id) {
            return Err(format!("{id}: there are two points with this name"));
        }
        if !registers.insert((point.table, address)) {
            let table = point.table;
            return Err(format!(
                "{id}: another point has {table} register {address}"
            ));
        }
        if point.access == Access::ReadWrite && point.table == Table::Input {
            return Err(format!("{id}: an input register cannot be written"));
        }
        if !(point.scale.is_finite() && point.scale > 0.0) {
            return Err(format!("{id}: the scale must be more than 0"));
        }
        if point.min > point.max {
            return Err(format!("{id}: min is more than max"));
        }
    }
    Ok(())
}
