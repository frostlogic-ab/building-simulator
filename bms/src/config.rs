//! The project folder of the BMS: which devices there are, and how to reach them.
//!
//! | File | Content |
//! |---|---|
//! | `project.json` | The name, and how often devices are read |
//! | `devices/*.json` | The address list of each device, as `bsim-core addresses --out` writes it |
//! | `control.json` | The schedule, how the supply air is adjusted, the heating curve and the setpoints of the rooms. Without it, the BMS only reads |
//! | `alarms.json` | Which points raise an alarm, and when. Without it, only a silent device does |
//! | `trends.json` | Which points are stored, and how often. Without it, none are |
//! | `data/` | What the BMS stores while it runs. It makes this folder itself |
//!
//! The devices are in the order of their file names. `control.json` can be changed
//! while the BMS runs: see [`ControlFile`]. The others are read at the start.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::control::heating_curve::{Curve, CurvePoint};
use crate::control::rooms::{Mode, Room, RoomsSettings};
use crate::schedule::Schedule;

/// The version of the project format that this program reads.
pub const FORMAT_VERSION: u32 = 1;

const PROJECT: &str = "project.json";
const DEVICES: &str = "devices";
const CONTROL: &str = "control.json";
const ALARMS: &str = "alarms.json";
const TRENDS: &str = "trends.json";

/// The folder in the project for what the BMS stores while it runs. It is not part of the
/// project: Git ignores it.
pub(crate) const DATA: &str = "data";

/// All that the BMS is told about the building.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    pub poll: Poll,
    pub devices: Vec<Device>,
    pub alarms: Vec<AlarmSettings>,
    pub trends: Option<TrendSettings>,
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

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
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
#[derive(
    Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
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
    /// `None` when nobody sets the heating water by the outdoor temperature.
    pub heating_curve: Option<HeatingCurveSettings>,
    /// `None` when the BMS leaves the setpoints of the rooms as they are.
    pub rooms: Option<RoomsSettings>,
}

/// Which points the supply air follows, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyAirSettings {
    /// At least one. With `rooms` in `control.json`, these are the ones where people
    /// work.
    pub rooms: Vec<RoomPoints>,
    /// How much warmer than its setpoint a room may get before the supply air cools it,
    /// in K. Without this, the supply air and the radiators would work against each
    /// other.
    pub warmer_by: f64,
    /// Lets the unit run.
    pub unit_on: PointId,
    /// Says that it does.
    pub unit_running: PointId,
    pub supply_air_setpoint: PointId,
    pub limits: Limits,
}

/// Where to read how warm a room is and should be.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomPoints {
    pub temperature: PointId,
    /// The room unit has it, so it can be changed there by anyone who may.
    pub setpoint: PointId,
}

/// Which points set the heating water by the outdoor temperature, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatingCurveSettings {
    /// Of the weather station.
    pub outdoor_temperature: PointId,
    /// Of the substation, or whatever else warms the water.
    pub supply_setpoint: PointId,
    pub curve: Curve,
    /// From one adjustment to the next.
    pub interval: Duration,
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
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct PointId {
    pub device: String,
    pub point: String,
}

/// Something that raises an alarm.
#[derive(Clone, Debug, PartialEq)]
pub struct AlarmSettings {
    pub id: String,
    /// What a person reads in the alarm list.
    pub text: String,
    pub priority: Priority,
    pub condition: Condition,
}

/// How much an alarm matters.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Priority {
    High,
    Low,
}

/// When there is an alarm.
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// A number stays out of its limits.
    Limits {
        point: PointId,
        /// The limits are then for how much more it is than this one, for example its
        /// setpoint.
        compared_to: Option<PointId>,
        below: f64,
        above: f64,
        /// How long it must be outside before there is an alarm, and inside before
        /// it is over.
        delay: Duration,
    },
    /// A device says so with a switch.
    Device {
        point: PointId,
        /// The switch that tells the device that a person has seen the alarm.
        acknowledge: Option<PointId>,
    },
}

/// Which points are stored.
#[derive(Clone, Debug, PartialEq)]
pub struct TrendSettings {
    /// From one stored value to the next.
    pub interval: Duration,
    /// How long values are kept.
    pub keep: Duration,
    pub points: Vec<PointId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AlarmsInFile {
    format_version: u32,
    #[serde(default)]
    limits: Vec<LimitsInFile>,
    #[serde(default)]
    devices: Vec<DeviceAlarmInFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitsInFile {
    id: String,
    text: String,
    priority: Priority,
    point: PointId,
    compared_to: Option<PointId>,
    below: Option<f64>,
    above: Option<f64>,
    delay_s: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceAlarmInFile {
    id: String,
    text: String,
    priority: Priority,
    point: PointId,
    acknowledge: Option<PointId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrendsInFile {
    format_version: u32,
    interval_s: f64,
    keep_days: u32,
    points: Vec<PointId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlInFile {
    format_version: u32,
    schedule: Schedule,
    supply_air: SupplyAirInFile,
    heating_curve: Option<HeatingCurveInFile>,
    rooms: Option<RoomsInFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SupplyAirInFile {
    /// The one room that the unit has. It is left out when there are `rooms`.
    room_temperature: Option<PointId>,
    room_setpoint: Option<PointId>,
    #[serde(default)]
    warmer_by_k: f64,
    unit_on: PointId,
    unit_running: PointId,
    supply_air_setpoint: PointId,
    min_c: f64,
    max_c: f64,
    gain: f64,
    integral_time_s: f64,
    interval_s: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeatingCurveInFile {
    outdoor_temperature: PointId,
    supply_setpoint: PointId,
    points: Vec<CurvePoint>,
    #[serde(default)]
    shift_k: f64,
    min_c: f64,
    max_c: f64,
    interval_s: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomsInFile {
    #[serde(default)]
    shift_k: f64,
    #[serde(default)]
    night_setback_k: f64,
    #[serde(default)]
    warm_up_h: f64,
    rooms: Vec<RoomInFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomInFile {
    name: String,
    temperature: PointId,
    setpoint: PointId,
    setpoint_c: f64,
    #[serde(default = "yes")]
    occupied: bool,
}

fn yes() -> bool {
    true
}

/// Something in `control.json` that a person can change at the BMS.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Schedule(Box<Schedule>),
    /// In K, for the whole heating curve.
    CurveShift(f64),
    /// In K, for every room.
    RoomsShift(f64),
    /// In K.
    NightSetback(f64),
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

impl From<PointId> for String {
    fn from(id: PointId) -> Self {
        id.to_string()
    }
}

impl JsonSchema for PointId {
    fn schema_name() -> Cow<'static, str> {
        "PointId".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A point of a device, for example \"ahu-1/supply-air\".",
            "type": "string",
        })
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
        let alarms = read_if_any(&folder.join(ALARMS), |it| check_alarms(it, &devices))?;
        let trends = read_if_any(&folder.join(TRENDS), |it| check_trends(it, &devices))?;
        Ok(Self {
            name: project.name,
            poll,
            devices,
            alarms: alarms.unwrap_or_default(),
            trends,
        })
    }
}

impl ControlSettings {
    /// If the BMS decides what this point is, so that nobody else at the BMS can.
    pub fn adjusts(&self, point: &PointId) -> bool {
        let curve = self.heating_curve.iter().map(|it| &it.supply_setpoint);
        let rooms = self.rooms.iter().flat_map(|it| &it.rooms);
        let mut own = curve
            .chain(rooms.map(|it| &it.setpoint))
            .chain([&self.supply_air.supply_air_setpoint]);
        own.any(|it| it == point)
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

    /// Writes `change` to the file, and leaves the rest of it as it is.
    /// [`Self::changed`] then finds it.
    ///
    /// # Errors
    /// Why it could not be done. Then the file is as it was.
    pub fn change(&self, change: &Change, project: &Project) -> Result<(), String> {
        let old = read_text(&self.file)?;
        let mut control: serde_json::Value = parse(&old)?;
        change.write_to(&mut control)?;
        let mut text = serde_json::to_string_pretty(&control).map_err(|it| it.to_string())?;
        text.push('\n');

        let check = |text: &str| check_control(parse(text)?, &project.devices);
        if let Err(problem) = check(&text) {
            // Someone may have made a mistake in the rest of the file.
            return Err(match check(&old) {
                Ok(_) => problem,
                Err(problem) => format!(
                    "there is a mistake in another place, so the last settings still count: {problem}"
                ),
            });
        }
        // Nobody may ever see half a file, also when the computer stops now.
        let new = self.file.with_extension("json.new");
        let written = fs::write(&new, text).and_then(|()| fs::rename(&new, &self.file));
        written.map_err(|it| format!("cannot write it: {it}"))
    }
}

impl Change {
    fn write_to(&self, control: &mut serde_json::Value) -> Result<(), String> {
        let number = |it: f64| Ok(serde_json::Value::from(it));
        let (part, name, value) = match self {
            Self::Schedule(it) => (None, "schedule", serde_json::to_value(it)),
            Self::CurveShift(it) => (Some("heating_curve"), "shift_k", number(*it)),
            Self::RoomsShift(it) => (Some("rooms"), "shift_k", number(*it)),
            Self::NightSetback(it) => (Some("rooms"), "night_setback_k", number(*it)),
        };
        let value = value.map_err(|it| it.to_string())?;
        let place = match part {
            None => Some(control),
            Some(part) => control.get_mut(part),
        };
        let place = place.and_then(serde_json::Value::as_object_mut);
        let place = place.ok_or_else(|| format!("it has no {}", part.unwrap_or("settings")))?;
        place.insert(name.to_owned(), value);
        Ok(())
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

/// `None` when there is no such file.
fn read_if_any<T: DeserializeOwned, U>(
    file: &Path,
    check: impl FnOnce(T) -> Result<U, String>,
) -> Result<Option<U>, Problem> {
    if !file.exists() {
        return Ok(None);
    }
    let checked = check(read(file)?).map_err(|text| Problem {
        file: file.to_owned(),
        text,
    })?;
    Ok(Some(checked))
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

/// The point `id`, if it is as it has to be.
fn find<'a>(
    devices: &'a [Device],
    id: &PointId,
    kind: Kind,
    access: Access,
) -> Result<&'a Point, String> {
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
    Err(format!("{id}: {problem}"))
}

fn check_alarms(alarms: AlarmsInFile, devices: &[Device]) -> Result<Vec<AlarmSettings>, String> {
    check_format(alarms.format_version)?;
    let mut checked: Vec<AlarmSettings> = Vec::new();
    for it in alarms.limits {
        let wrong = |problem: String| format!("limits: {}: {problem}", it.id);
        for point in [Some(&it.point), it.compared_to.as_ref()]
            .into_iter()
            .flatten()
        {
            find(devices, point, Kind::Number, Access::Read).map_err(wrong)?;
        }
        if it.below.is_none() && it.above.is_none() {
            return Err(wrong("it needs below, above or both".to_owned()));
        }
        let below = it.below.unwrap_or(f64::NEG_INFINITY);
        let above = it.above.unwrap_or(f64::INFINITY);
        if below >= above {
            return Err(wrong("below must be less than above".to_owned()));
        }
        let delay = Duration::try_from_secs_f64(it.delay_s);
        let delay = delay.map_err(|_| wrong("delay_s: must not be less than 0".to_owned()))?;
        checked.push(AlarmSettings {
            id: it.id,
            text: it.text,
            priority: it.priority,
            condition: Condition::Limits {
                point: it.point,
                compared_to: it.compared_to,
                below,
                above,
                delay,
            },
        });
    }
    for it in alarms.devices {
        let wrong = |problem: String| format!("devices: {}: {problem}", it.id);
        find(devices, &it.point, Kind::Switch, Access::Read).map_err(wrong)?;
        if let Some(acknowledge) = &it.acknowledge {
            find(devices, acknowledge, Kind::Switch, Access::ReadWrite).map_err(wrong)?;
        }
        checked.push(AlarmSettings {
            id: it.id,
            text: it.text,
            priority: it.priority,
            condition: Condition::Device {
                point: it.point,
                acknowledge: it.acknowledge,
            },
        });
    }
    let mut ids = BTreeSet::new();
    for AlarmSettings { id, .. } in &checked {
        // The BMS makes ids with a slash itself, for silent devices.
        if id.is_empty() || id.contains('/') {
            return Err(format!("{id:?}: an id needs text, and no \"/\""));
        }
        if !ids.insert(id) {
            return Err(format!("{id}: there are two alarms with this id"));
        }
    }
    Ok(checked)
}

fn check_trends(trends: TrendsInFile, devices: &[Device]) -> Result<TrendSettings, String> {
    const LEAST_DAYS: u32 = 30;

    check_format(trends.format_version)?;
    if trends.keep_days < LEAST_DAYS {
        return Err(format!("keep_days: must be at least {LEAST_DAYS}"));
    }
    let interval = time("interval_s", trends.interval_s)?;
    if interval < Duration::from_secs(1) {
        return Err("interval_s: must be at least 1".to_owned());
    }
    let mut points = BTreeSet::new();
    for id in &trends.points {
        let is_there = [Kind::Number, Kind::Switch]
            .iter()
            .any(|&kind| find(devices, id, kind, Access::Read).is_ok());
        if !is_there {
            return Err(format!("points: {id}: there is no such point"));
        }
        if !points.insert(id) {
            return Err(format!("points: {id}: it is there twice"));
        }
    }
    Ok(TrendSettings {
        interval,
        keep: Duration::from_secs(u64::from(trends.keep_days) * 24 * 3600),
        points: trends.points,
    })
}

/// Checks all that could go wrong later, when nobody looks at the file any more.
fn check_control(control: ControlInFile, devices: &[Device]) -> Result<ControlSettings, String> {
    check_format(control.format_version)?;
    let rooms = control.rooms.map(|it| check_rooms(it, devices));
    let rooms = rooms.transpose()?;
    let heating_curve = control.heating_curve.map(|it| check_curve(it, devices));
    Ok(ControlSettings {
        schedule: control.schedule,
        supply_air: check_supply_air(control.supply_air, rooms.as_ref(), devices)?,
        heating_curve: heating_curve.transpose()?,
        rooms,
    })
}

fn check_supply_air(
    it: SupplyAirInFile,
    rooms: Option<&RoomsSettings>,
    devices: &[Device],
) -> Result<SupplyAirSettings, String> {
    let point = |name: &str, id: &PointId, kind: Kind, access: Access| {
        let point = find(devices, id, kind, access);
        point.map_err(|problem| format!("supply_air.{name}: {problem}"))
    };
    let followed = match (rooms, it.room_temperature, it.room_setpoint) {
        (None, Some(temperature), Some(setpoint)) => {
            point("room_temperature", &temperature, Kind::Number, Access::Read)?;
            point("room_setpoint", &setpoint, Kind::Number, Access::Read)?;
            vec![RoomPoints {
                temperature,
                setpoint,
            }]
        }
        (None, ..) => {
            return Err(
                "supply_air: it needs room_temperature and room_setpoint, or there must be rooms"
                    .to_owned(),
            );
        }
        (Some(rooms), None, None) => {
            let occupied = rooms.rooms.iter().filter(|it| it.is_occupied);
            let points = occupied.map(|it| RoomPoints {
                temperature: it.temperature.clone(),
                setpoint: it.setpoint.clone(),
            });
            points.collect()
        }
        (Some(_), ..) => {
            return Err(
                "supply_air: it follows the rooms, so leave out room_temperature and room_setpoint"
                    .to_owned(),
            );
        }
    };
    if it.warmer_by_k < 0.0 {
        return Err("supply_air.warmer_by_k: must not be less than 0".to_owned());
    }
    point("unit_on", &it.unit_on, Kind::Switch, Access::ReadWrite)?;
    point("unit_running", &it.unit_running, Kind::Switch, Access::Read)?;
    let setpoint = point(
        "supply_air_setpoint",
        &it.supply_air_setpoint,
        Kind::Number,
        Access::ReadWrite,
    )?;

    let (min, max) = (it.min_c, it.max_c);
    check_limits("supply_air", min, max, setpoint)?;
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
    Ok(SupplyAirSettings {
        rooms: followed,
        warmer_by: it.warmer_by_k,
        unit_on: it.unit_on,
        unit_running: it.unit_running,
        supply_air_setpoint: it.supply_air_setpoint,
        limits,
    })
}

/// Checks that `setpoint` can have every value from `min` to `max`.
fn check_limits(part: &str, min: f64, max: f64, setpoint: &Point) -> Result<(), String> {
    if min > max {
        return Err(format!("{part}.min_c: is more than max_c"));
    }
    for (name, limit) in [("min_c", min), ("max_c", max)] {
        if !(setpoint.min..=setpoint.max).contains(&limit) {
            let Point { min, max, .. } = setpoint;
            return Err(format!(
                "{part}.{name}: the unit takes {min} to {max}, not {limit}"
            ));
        }
    }
    Ok(())
}

fn check_curve(it: HeatingCurveInFile, devices: &[Device]) -> Result<HeatingCurveSettings, String> {
    let point = |name: &str, id: &PointId, access: Access| {
        let point = find(devices, id, Kind::Number, access);
        point.map_err(|problem| format!("heating_curve.{name}: {problem}"))
    };
    point("outdoor_temperature", &it.outdoor_temperature, Access::Read)?;
    let setpoint = point("supply_setpoint", &it.supply_setpoint, Access::ReadWrite)?;
    check_limits("heating_curve", it.min_c, it.max_c, setpoint)?;
    if it.points.is_empty() {
        return Err("heating_curve.points: there must be at least one".to_owned());
    }
    if !it
        .points
        .is_sorted_by(|a, b| a.outdoor_c < b.outdoor_c && a.supply_c >= b.supply_c)
    {
        return Err(
            "heating_curve.points: each must be milder outdoors than the one before it, \
             and the water not warmer"
                .to_owned(),
        );
    }
    Ok(HeatingCurveSettings {
        outdoor_temperature: it.outdoor_temperature,
        supply_setpoint: it.supply_setpoint,
        curve: Curve {
            points: it.points,
            shift: it.shift_k,
            min: it.min_c,
            max: it.max_c,
        },
        interval: time("heating_curve.interval_s", it.interval_s)?,
    })
}

fn check_rooms(it: RoomsInFile, devices: &[Device]) -> Result<RoomsSettings, String> {
    if it.night_setback_k < 0.0 {
        return Err("rooms.night_setback_k: must not be less than 0".to_owned());
    }
    let warm_up = Duration::try_from_secs_f64(it.warm_up_h * 3600.0);
    let warm_up = warm_up.map_err(|_| "rooms.warm_up_h: must not be less than 0".to_owned())?;
    let rooms = it.rooms.into_iter().map(|it| Room {
        name: it.name,
        temperature: it.temperature,
        setpoint: it.setpoint,
        warm: it.setpoint_c,
        is_occupied: it.occupied,
    });
    let settings = RoomsSettings {
        rooms: rooms.collect(),
        shift: it.shift_k,
        night_setback: it.night_setback_k,
        warm_up,
    };
    if !settings.rooms.iter().any(|it| it.is_occupied) {
        return Err("rooms.rooms: there must be one that is occupied".to_owned());
    }
    let mut setpoints = BTreeSet::new();
    for room in &settings.rooms {
        let wrong = |problem: String| format!("rooms: {}: {problem}", room.name);
        find(devices, &room.temperature, Kind::Number, Access::Read).map_err(wrong)?;
        let id = &room.setpoint;
        let Point { min, max, .. } =
            find(devices, id, Kind::Number, Access::ReadWrite).map_err(wrong)?;
        if !setpoints.insert(id) {
            return Err(wrong(format!("another room has {id} too")));
        }
        for mode in [Mode::Day, Mode::Night] {
            let setpoint = settings.setpoint(room, mode);
            if !(*min..=*max).contains(&setpoint) {
                return Err(wrong(format!("{id} takes {min} to {max}, not {setpoint}")));
            }
        }
    }
    Ok(settings)
}
