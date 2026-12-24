//! The project folder of the BMS: which devices there are, and how to reach them.
//!
//! | File | Content |
//! |---|---|
//! | `project.json` | The name, and how often devices are read |
//! | `devices/*.json` | The address list of each device, as `bsim-core addresses --out` writes it |
//! | `control.json` | The schedule, and how the supply air is adjusted. Without it, the BMS only reads |
//!
//! The devices are in the order of their file names. `control.json` can be changed
//! while the BMS runs: see [`ControlFile`].

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::schedule::Schedule;

/// The version of the project format that this program reads.
pub const FORMAT_VERSION: u32 = 1;

const PROJECT: &str = "project.json";
const DEVICES: &str = "devices";
const CONTROL: &str = "control.json";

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

/// What `control.json` says.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlSettings {
    pub schedule: Schedule,
    pub supply_air: SupplyAirSettings,
}

/// Which points hold a room at its temperature, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyAirSettings {
    pub room_temperature: PointId,
    /// What the room should be. The room unit has it, so it can be changed there by
    /// anyone who may.
    pub room_setpoint: PointId,
    /// Lets the unit run.
    pub unit_on: PointId,
    /// Says that it does.
    pub unit_running: PointId,
    pub supply_air_setpoint: PointId,
    pub limits: Limits,
}

/// How the supply air may be adjusted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// The coldest and the warmest supply air, in °C.
    pub min: f64,
    pub max: f64,
    /// How much warmer the supply air gets for each K that the room is too cold.
    pub gain: f64,
    /// While the room stays too cold, the supply air gets as much warmer again in
    /// this time.
    pub integral_time: Duration,
    /// From one adjustment to the next.
    pub interval: Duration,
}

/// A point of a device, written as `ahu-1/auto`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(try_from = "String")]
pub struct PointId {
    pub device: String,
    pub point: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlInFile {
    format_version: u32,
    schedule: Schedule,
    supply_air: SupplyAirInFile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SupplyAirInFile {
    room_temperature: PointId,
    room_setpoint: PointId,
    unit_on: PointId,
    unit_running: PointId,
    supply_air_setpoint: PointId,
    min_c: f64,
    max_c: f64,
    gain: f64,
    integral_time_s: f64,
    interval_s: f64,
}

/// Reads `control.json` again whenever it has changed.
pub struct ControlFile {
    file: PathBuf,
    /// What was read last, or why it could not be.
    last: Option<Result<String, String>>,
}

impl TryFrom<String> for PointId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        match text.split_once('/') {
            Some((device, point)) => Ok(Self {
                device: device.to_owned(),
                point: point.to_owned(),
            }),
            None => Err(format!(
                "{text:?} is not a device and a point, such as \"ahu-1/auto\""
            )),
        }
    }
}

impl fmt::Display for PointId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.device, self.point)
    }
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

impl ControlFile {
    /// The file in the project `folder`. Nothing is read yet.
    pub fn new(folder: &Path) -> Self {
        Self {
            file: folder.join(CONTROL),
            last: None,
        }
    }

    pub fn exists(&self) -> bool {
        self.file.exists()
    }

    /// The settings, if the file is not as it was the last time. They are for the
    /// devices of `project`.
    ///
    /// # Errors
    /// The first problem that is found, also only once.
    pub fn changed(&mut self, project: &Project) -> Option<Result<ControlSettings, Problem>> {
        // The time of a change is too coarse to rely on, and the file is small.
        let text = read_text(&self.file);
        if self.last.as_ref() == Some(&text) {
            return None;
        }
        self.last = Some(text.clone());
        let settings = text
            .and_then(|it| parse(&it))
            .and_then(|it| check_control(it, &project.devices));
        Some(settings.map_err(|text| Problem {
            file: self.file.clone(),
            text,
        }))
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
    let content = read_text(file).and_then(|it| parse(&it));
    content.map_err(|text| Problem {
        file: file.to_owned(),
        text,
    })
}

fn read_text(file: &Path) -> Result<String, String> {
    fs::read_to_string(file).map_err(|it| format!("cannot read it: {it}"))
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    let mut json = serde_json::Deserializer::from_str(text);
    let content = serde_path_to_error::deserialize(&mut json).map_err(|it| it.to_string())?;
    json.end().map_err(|it| it.to_string())?;
    Ok(content)
}

fn check_format(version: u32) -> Result<(), String> {
    if version == FORMAT_VERSION {
        return Ok(());
    }
    Err(format!(
        "format_version: this program reads version {FORMAT_VERSION}, not {version}"
    ))
}

/// A setting with the name `name`.
fn time(name: &str, seconds: f64) -> Result<Duration, String> {
    match Duration::try_from_secs_f64(seconds) {
        Ok(time) if !time.is_zero() => Ok(time),
        _ => Err(format!("{name}: must be more than 0 seconds")),
    }
}

fn check_project(project: &ProjectFile) -> Result<Poll, String> {
    let ProjectFile {
        format_version,
        poll,
        ..
    } = project;
    check_format(*format_version)?;
    let interval = time("poll.interval_s", poll.interval_s)?;
    let timeout = time("poll.timeout_s", poll.timeout_s)?;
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

/// Checks all that could go wrong later, when nobody looks at the file any more.
fn check_control(control: ControlInFile, devices: &[Device]) -> Result<ControlSettings, String> {
    check_format(control.format_version)?;
    let it = control.supply_air;
    let point = |name: &str, id: &PointId, kind: Kind, access: Access| {
        let device = devices.iter().find(|it| it.id == id.device);
        let point = device.and_then(|device| device.points.iter().find(|it| it.id == id.point));
        let problem = match point {
            None => "there is no such point",
            Some(point) if point.kind != kind => match kind {
                Kind::Number => "it must be a number, not a switch",
                Kind::Switch => "it must be a switch, not a number",
            },
            Some(point) if access == Access::ReadWrite && point.access == Access::Read => {
                "it can only be read"
            }
            Some(point) => return Ok(point),
        };
        Err(format!("supply_air.{name}: {id}: {problem}"))
    };
    point(
        "room_temperature",
        &it.room_temperature,
        Kind::Number,
        Access::Read,
    )?;
    point(
        "room_setpoint",
        &it.room_setpoint,
        Kind::Number,
        Access::Read,
    )?;
    point("unit_on", &it.unit_on, Kind::Switch, Access::ReadWrite)?;
    point("unit_running", &it.unit_running, Kind::Switch, Access::Read)?;
    let setpoint = &it.supply_air_setpoint;
    let setpoint = point(
        "supply_air_setpoint",
        setpoint,
        Kind::Number,
        Access::ReadWrite,
    )?;

    let (min, max) = (it.min_c, it.max_c);
    if min > max {
        return Err("supply_air.min_c: is more than max_c".to_owned());
    }
    for (name, limit) in [("min_c", min), ("max_c", max)] {
        if !(setpoint.min..=setpoint.max).contains(&limit) {
            let Point { min, max, .. } = setpoint;
            return Err(format!(
                "supply_air.{name}: the unit takes {min} to {max}, not {limit}"
            ));
        }
    }
    // JSON has no infinite numbers.
    if it.gain <= 0.0 {
        return Err("supply_air.gain: must be more than 0".to_owned());
    }
    let limits = Limits {
        min,
        max,
        gain: it.gain,
        integral_time: time("supply_air.integral_time_s", it.integral_time_s)?,
        interval: time("supply_air.interval_s", it.interval_s)?,
    };
    Ok(ControlSettings {
        schedule: control.schedule,
        supply_air: SupplyAirSettings {
            room_temperature: it.room_temperature,
            room_setpoint: it.room_setpoint,
            unit_on: it.unit_on,
            unit_running: it.unit_running,
            supply_air_setpoint: it.supply_air_setpoint,
            limits,
        },
    })
}
