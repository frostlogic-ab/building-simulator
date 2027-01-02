//! The project folder of the BMS: which devices there are, and how to reach them.
//!
//! | File | Content |
//! |---|---|
//! | `project.json` | The name, how often devices are read, and how the BMS uses BACnet |
//! | `devices/*.json` | The address list of each device, as `bsim-core addresses --out` writes it, over any protocol |
//! | `control.json` | The schedule, how the supply air and the pressure in its ducts are adjusted, the heating curve and the setpoints of the rooms. Without it, the BMS only reads |
//! | `alarms.json` | Which points raise an alarm, and when. Without it, only a silent device does |
//! | `trends.json` | Which points are stored, and how often. Without it, none are |
//! | `data/` | What the BMS stores while it runs. It makes this folder itself |
//!
//! All other files name a point by its device and itself, and never by its address. A device can
//! therefore get a list for another protocol, and keeps its trends, schedules and alarms.
//!
//! The devices are in the order of their file names. `control.json` can be changed
//! while the BMS runs: see [`ControlFile`]. The others are read at the start.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::time::Duration;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::control::duct_pressure::{DuctPressureSettings, RoomDamper, Steps};
use crate::control::heating_curve::{Curve, CurvePoint};
use crate::control::rooms::{CoolingSetpoint, Mode, Room, RoomsSettings};
use crate::schedule::Schedule;

/// The version of the project format that this program reads.
pub const FORMAT_VERSION: u32 = 1;

/// The largest number that a BACnet device can have.
const LAST_DEVICE: u32 = 4_194_302;

/// The largest unit number that a Modbus device can have.
const LAST_UNIT: u8 = 247;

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
    pub bacnet: BacnetSettings,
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

/// How the BMS uses BACnet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BacnetSettings {
    /// Where to search for devices. The devices of the project have an address of their own.
    pub router: SocketAddrV4,
    /// The priority of all that the BMS writes, from 1, the strongest, to 16.
    pub write_priority: u8,
}

impl Default for BacnetSettings {
    fn default() -> Self {
        Self {
            // The usual port for BACnet.
            router: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 47808),
            // The last one who writes decides, as over Modbus.
            write_priority: 16,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile {
    format_version: u32,
    name: String,
    poll: PollSettings,
    #[serde(default)]
    bacnet: BacnetInFile,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct BacnetInFile {
    router: Option<SocketAddrV4>,
    write_priority: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PollSettings {
    interval_s: f64,
    timeout_s: f64,
    tries: u32,
}

/// A device, and how to reach it.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub host: IpAddr,
    pub port: u16,
    /// The number of a BACnet device. All of them have the address of their router. Others have
    /// none.
    pub number: Option<u32>,
    /// The unit number of a device behind a Modbus gateway. All of them have the address of the
    /// gateway. A device with an address of its own has none.
    pub unit: Option<u8>,
    pub points: Vec<Point>,
}

/// Where a point is, and how to understand what is read there.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub id: String,
    pub access: Access,
    pub place: Place,
    pub kind: Kind,
    /// The smallest difference that matters, for example 0.1. What the BMS decides is rounded to
    /// it. Over Modbus, the register holds nothing finer.
    pub step: f64,
    pub unit: Option<String>,
    pub min: f64,
    pub max: f64,
}

/// Where a point is in its device.
#[derive(Clone, Debug, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Place {
    /// Over Modbus.
    Register {
        table: Table,
        /// The number that is sent, from 0 in each table.
        address: u16,
    },
    /// Over BACnet. The value is its present value.
    Object {
        object_type: ObjectType,
        instance: u32,
    },
    /// Over OPC UA.
    Node {
        /// For example `ns=2;s=supply-air`.
        node_id: String,
        /// What is written there.
        data_type: VariableType,
    },
}

/// The address list of one device, as in its file. A list may say more than the BMS needs, so
/// other fields are allowed.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct AddressList {
    pub device: String,
    pub name: String,
    pub protocol: Protocol,
    pub host: IpAddr,
    pub port: u16,
    /// Of a BACnet device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_number: Option<u32>,
    /// Of a device behind a Modbus gateway.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_number: Option<u8>,
    pub points: Vec<PointAddress>,
}

/// One point in an [`AddressList`].
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct PointAddress {
    pub point: String,
    pub access: Access,
    /// This and the next one are for Modbus, with the data type and the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<Table>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<u16>,
    /// Of a register, or of a variable over OPC UA.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_type: Option<DataType>,
    /// The value is what the register holds times this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// This and the next one are for BACnet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_type: Option<ObjectType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<u32>,
    /// For OPC UA, with the data type. For example `ns=2;s=supply-air`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    pub kind: Kind,
    pub unit: Option<String>,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    ModbusTcp,
    BacnetIp,
    OpcUa,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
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

/// The types of BACnet objects that can be points. An input can only be read.
#[derive(
    Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum ObjectType {
    AnalogInput,
    AnalogOutput,
    AnalogValue,
    BinaryInput,
    BinaryOutput,
    BinaryValue,
    MultiStateInput,
    MultiStateOutput,
    MultiStateValue,
}

/// How a value is sent, as the protocol calls it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(
    untagged,
    expecting = "it must be the type of a register or of an OPC UA variable, such as \"int16\" or \"Double\""
)]
pub enum DataType {
    Register(RegisterType),
    Variable(VariableType),
}

/// How the bits of a register are to be read.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RegisterType {
    Int16,
}

/// The types of OPC UA variables that can be points.
#[derive(
    Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
pub enum VariableType {
    Boolean,
    SByte,
    Byte,
    Int16,
    UInt16,
    Int32,
    UInt32,
    Int64,
    UInt64,
    Float,
    Double,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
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
    /// `None` when the rooms have no dampers, or the BMS leaves the pressure as it is.
    pub duct_pressure: Option<DuctPressureSettings>,
    /// `None` when the BMS leaves the cold water as it is.
    pub cold_water: Option<ColdWaterSettings>,
    /// `None` when the BMS leaves the setpoints of the rooms as they are.
    pub rooms: Option<RoomsSettings>,
    /// Switches that are on while the building is open, as the unit is, such as that of an air
    /// curtain at the entrance. Can be empty.
    pub on_when_open: Vec<PointId>,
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

/// How cold the water from a chiller has to be.
#[derive(Clone, Debug, PartialEq)]
pub struct ColdWaterSettings {
    /// Of the chiller. A person can write another value there, which stays until this one is
    /// changed.
    pub setpoint: PointId,
    /// How cold it is when the rooms are dry, in °C.
    pub cold: f64,
    /// Of the rooms with chilled beams. Can be empty.
    pub dew_points: Vec<PointId>,
    /// How much warmer than the highest of these the water always is, in K.
    pub above_dew_point: f64,
    /// It never gets warmer than this for that, in °C.
    pub warmest: f64,
    /// Where the room units take how cold the water is, for they cannot feel it while their
    /// valves are shut. Can be empty.
    pub tell: Vec<PointId>,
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
    duct_pressure: Option<DuctPressureInFile>,
    cold_water: Option<ColdWaterInFile>,
    rooms: Option<RoomsInFile>,
    #[serde(default)]
    on_when_open: Vec<PointId>,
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
struct DuctPressureInFile {
    setpoint: PointId,
    dampers: Vec<RoomDamperInFile>,
    min_pa: f64,
    max_pa: f64,
    step_pa: f64,
    more_above_percent: f64,
    less_below_percent: f64,
    interval_s: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomDamperInFile {
    position: PointId,
    in_use: PointId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColdWaterInFile {
    setpoint: PointId,
    setpoint_c: f64,
    #[serde(default)]
    dew_points: Vec<PointId>,
    #[serde(default)]
    above_dew_point_k: f64,
    /// Without it, the water stays at `setpoint_c`.
    max_c: Option<f64>,
    #[serde(default)]
    tell: Vec<PointId>,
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
    /// Where the room unit takes the setpoint of its cooling. It and `cooling_setpoint_c` go
    /// together.
    cooling_setpoint: Option<PointId>,
    cooling_setpoint_c: Option<f64>,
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

/// Where it is, for example `127.0.0.1:5021`, `127.0.0.1:5021 unit 3` behind a gateway, or
/// `127.0.0.1:47808 device 1004`.
impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.address())?;
        if let Some(number) = self.number {
            write!(f, " device {number}")?;
        }
        if let Some(unit) = self.unit {
            write!(f, " unit {unit}")?;
        }
        Ok(())
    }
}

impl TryFrom<AddressList> for Device {
    type Error = String;

    /// Checks all that can be wrong with one device.
    fn try_from(list: AddressList) -> Result<Self, String> {
        let AddressList {
            device: id,
            name,
            protocol,
            host,
            port,
            device_number,
            unit_number,
            points,
        } = list;
        let number = match (protocol, device_number) {
            (Protocol::ModbusTcp | Protocol::OpcUa, _) => None,
            (Protocol::BacnetIp, Some(number)) if number <= LAST_DEVICE => Some(number),
            (Protocol::BacnetIp, Some(number)) => {
                return Err(format!(
                    "device_number: must be at most {LAST_DEVICE}, not {number}"
                ));
            }
            (Protocol::BacnetIp, None) => {
                return Err("device_number: a BACnet device needs it".to_owned());
            }
        };
        // The standard keeps 0 for all devices at once, and those above for other uses.
        if let Some(unit) = unit_number
            && !(1..=LAST_UNIT).contains(&unit)
        {
            return Err(format!(
                "unit_number: must be from 1 to {LAST_UNIT}, not {unit}"
            ));
        }
        if protocol != Protocol::ModbusTcp && unit_number.is_some() {
            return Err("unit_number: only a Modbus device has one".to_owned());
        }
        if protocol == Protocol::BacnetIp && !host.is_ipv4() {
            return Err("host: BACnet/IP needs an address with four numbers".to_owned());
        }
        let mut ids = BTreeSet::new();
        let mut places = BTreeSet::new();
        let mut checked = Vec::new();
        for point in points {
            let id = point.point.clone();
            let point =
                Point::new(point, protocol).map_err(|problem| format!("{id}: {problem}"))?;
            if !places.insert(point.place.clone()) {
                return Err(format!("{id}: another point has {}", point.place));
            }
            if !ids.insert(id.clone()) {
                return Err(format!("{id}: there are two points with this name"));
            }
            checked.push(point);
        }
        Ok(Self {
            id,
            name,
            protocol,
            host,
            port,
            number,
            unit: unit_number,
            points: checked,
        })
    }
}

impl Point {
    fn new(it: PointAddress, protocol: Protocol) -> Result<Self, String> {
        fn needed<T>(name: &str, value: Option<T>) -> Result<T, String> {
            value.ok_or_else(|| format!("it needs {name}"))
        }
        if it.min.is_nan() || it.max.is_nan() || it.min > it.max {
            return Err("min is more than max".to_owned());
        }
        let is_written = it.access == Access::ReadWrite;
        let (place, step) = match protocol {
            Protocol::ModbusTcp => {
                let table = needed("table", it.table)?;
                let address = needed("address", it.address)?;
                let DataType::Register(RegisterType::Int16) = needed("data_type", it.data_type)?
                else {
                    return Err("the data_type is not one of a register".to_owned());
                };
                let scale = needed("scale", it.scale)?;
                if is_written && table == Table::Input {
                    return Err("an input register cannot be written".to_owned());
                }
                if !(scale.is_finite() && scale > 0.0) {
                    return Err("the scale must be more than 0".to_owned());
                }
                (Place::Register { table, address }, scale)
            }
            Protocol::BacnetIp => {
                let object_type = needed("object_type", it.object_type)?;
                let instance = needed("instance", it.instance)?;
                if is_written && object_type.is_input() {
                    return Err("an input object cannot be written".to_owned());
                }
                if object_type.kind() != it.kind {
                    return Err("the object is of another kind".to_owned());
                }
                let step = if object_type.is_choice() {
                    1.0
                } else {
                    step(it.min, it.max)
                };
                (
                    Place::Object {
                        object_type,
                        instance,
                    },
                    step,
                )
            }
            Protocol::OpcUa => {
                let node_id = needed("node_id", it.node_id)?;
                let DataType::Variable(data_type) = needed("data_type", it.data_type)? else {
                    return Err("the data_type is not one of OPC UA".to_owned());
                };
                if data_type.kind() != it.kind {
                    return Err("the variable is of another kind".to_owned());
                }
                let step = if data_type.is_whole() {
                    1.0
                } else {
                    step(it.min, it.max)
                };
                (Place::Node { node_id, data_type }, step)
            }
        };
        Ok(Self {
            id: it.point,
            access: it.access,
            place,
            kind: it.kind,
            step,
            unit: it.unit,
            min: it.min,
            max: it.max,
        })
    }
}

/// The step of a number whose device does not say what it can tell apart: a power of ten that
/// divides its range in a hundred steps or more, and is 0.1 at most, but in no more steps than a
/// Modbus register has. The BMS then decides the same whatever the protocol.
fn step(min: f64, max: f64) -> f64 {
    let largest = min.abs().max(max.abs());
    let is_fine = |decimals: i32| (max - min) * 10_f64.powi(decimals) >= 100.0;
    let fits = |decimals: i32| largest * 10_f64.powi(decimals) <= f64::from(i16::MAX);
    let enough = (1..4).find(|&it| is_fine(it)).unwrap_or(4);
    let decimals = (0..=enough).rev().find(|&it| fits(it)).unwrap_or(0);
    1.0 / 10_f64.powi(decimals)
}

impl ObjectType {
    pub fn kind(self) -> Kind {
        match self {
            Self::BinaryInput | Self::BinaryOutput | Self::BinaryValue => Kind::Switch,
            _ => Kind::Number,
        }
    }

    /// Whether it can only be read.
    pub fn is_input(self) -> bool {
        matches!(
            self,
            Self::AnalogInput | Self::BinaryInput | Self::MultiStateInput
        )
    }

    /// Whether its number is one of some states, from 1.
    pub fn is_choice(self) -> bool {
        matches!(
            self,
            Self::MultiStateInput | Self::MultiStateOutput | Self::MultiStateValue
        )
    }
}

impl VariableType {
    pub fn kind(self) -> Kind {
        match self {
            Self::Boolean => Kind::Switch,
            _ => Kind::Number,
        }
    }

    /// The least and the most that it can hold.
    pub fn limits(self) -> (f64, f64) {
        match self {
            Self::Boolean => (0.0, 1.0),
            Self::SByte => (i8::MIN.into(), i8::MAX.into()),
            Self::Byte => (u8::MIN.into(), u8::MAX.into()),
            Self::Int16 => (i16::MIN.into(), i16::MAX.into()),
            Self::UInt16 => (u16::MIN.into(), u16::MAX.into()),
            Self::Int32 => (i32::MIN.into(), i32::MAX.into()),
            Self::UInt32 => (u32::MIN.into(), u32::MAX.into()),
            Self::Int64 => (i64::MIN as f64, i64::MAX as f64),
            Self::UInt64 => (0.0, u64::MAX as f64),
            Self::Float => (f32::MIN.into(), f32::MAX.into()),
            Self::Double => (f64::MIN, f64::MAX),
        }
    }

    /// Whether it has no decimals.
    pub fn is_whole(self) -> bool {
        !matches!(self, Self::Float | Self::Double)
    }
}

/// As the standard writes it, for example `analog-input`.
impl fmt::Display for ObjectType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AnalogInput => "analog-input",
            Self::AnalogOutput => "analog-output",
            Self::AnalogValue => "analog-value",
            Self::BinaryInput => "binary-input",
            Self::BinaryOutput => "binary-output",
            Self::BinaryValue => "binary-value",
            Self::MultiStateInput => "multi-state-input",
            Self::MultiStateOutput => "multi-state-output",
            Self::MultiStateValue => "multi-state-value",
        })
    }
}

/// For example `input register 4`, `analog-input 1`, or `node ns=2;s=supply-air`.
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Register { table, address } => write!(f, "{table} register {address}"),
            Self::Object {
                object_type,
                instance,
            } => write!(f, "{object_type} {instance}"),
            Self::Node { node_id, .. } => write!(f, "node {node_id}"),
        }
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
        let (poll, bacnet) = check_project(&project).map_err(|text| Problem { file, text })?;

        let mut devices: Vec<Device> = Vec::new();
        for file in device_files(&folder.join(DEVICES))? {
            let list: AddressList = read(&file)?;
            let device = Device::try_from(list);
            let device = device.and_then(|it| check_device(&it, &devices).map(|()| it));
            devices.push(device.map_err(|text| Problem { file, text })?);
        }
        let alarms = read_if_any(&folder.join(ALARMS), |it| check_alarms(it, &devices))?;
        let trends = read_if_any(&folder.join(TRENDS), |it| check_trends(it, &devices))?;
        Ok(Self {
            name: project.name,
            poll,
            bacnet,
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
        let ducts = self.duct_pressure.iter();
        let ducts = ducts.flat_map(|it| {
            let dampers = it.dampers.iter().map(|it| &it.in_use);
            dampers.chain([&it.setpoint])
        });
        let mut own = curve
            .chain(rooms.map(|it| &it.setpoint))
            .chain(ducts)
            .chain(&self.on_when_open)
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

fn check_project(project: &ProjectFile) -> Result<(Poll, BacnetSettings), String> {
    let ProjectFile {
        format_version,
        poll,
        bacnet,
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
    let poll = Poll {
        interval,
        timeout,
        tries: poll.tries,
    };
    let usual = BacnetSettings::default();
    let write_priority = bacnet.write_priority.unwrap_or(usual.write_priority);
    // The standard keeps 6 for equipment that must run or rest for a shortest time.
    if !(1..=16).contains(&write_priority) || write_priority == 6 {
        return Err("bacnet.write_priority: must be from 1 to 16, and not 6".to_owned());
    }
    let bacnet = BacnetSettings {
        router: bacnet.router.unwrap_or(usual.router),
        write_priority,
    };
    Ok((poll, bacnet))
}

fn check_device(device: &Device, others: &[Device]) -> Result<(), String> {
    if others.iter().any(|it| it.id == device.id) {
        return Err(format!("device: there are two with the name {}", device.id));
    }
    let is_same = |it: &&Device| {
        // One without a unit number has the port for itself.
        let is_same_unit = it.unit == device.unit || it.unit.is_none() || device.unit.is_none();
        it.address() == device.address() && it.number == device.number && is_same_unit
    };
    if let Some(other) = others.iter().find(is_same) {
        let place = match (device.number, device.unit) {
            (Some(_), _) => "device_number",
            (None, Some(_)) => "unit_number",
            (None, None) => "port",
        };
        return Err(format!("{place}: {} is already at {device}", other.id));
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
    let duct_pressure = control.duct_pressure.map(|it| check_ducts(it, devices));
    let cold_water = control.cold_water.map(|it| check_cold_water(it, devices));
    for switch in &control.on_when_open {
        find(devices, switch, Kind::Switch, Access::ReadWrite)
            .map_err(|problem| format!("on_when_open: {problem}"))?;
    }
    Ok(ControlSettings {
        schedule: control.schedule,
        supply_air: check_supply_air(control.supply_air, rooms.as_ref(), devices)?,
        heating_curve: heating_curve.transpose()?,
        duct_pressure: duct_pressure.transpose()?,
        cold_water: cold_water.transpose()?,
        rooms,
        on_when_open: control.on_when_open,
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
    check_limits("supply_air", "c", min, max, setpoint)?;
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
/// The names of the limits end with the `unit`.
fn check_limits(
    part: &str,
    unit: &str,
    min: f64,
    max: f64,
    setpoint: &Point,
) -> Result<(), String> {
    if min > max {
        return Err(format!("{part}.min_{unit}: is more than max_{unit}"));
    }
    for (name, limit) in [("min", min), ("max", max)] {
        if !(setpoint.min..=setpoint.max).contains(&limit) {
            let Point { min, max, .. } = setpoint;
            return Err(format!(
                "{part}.{name}_{unit}: the unit takes {min} to {max}, not {limit}"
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
    check_limits("heating_curve", "c", it.min_c, it.max_c, setpoint)?;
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

fn check_ducts(it: DuctPressureInFile, devices: &[Device]) -> Result<DuctPressureSettings, String> {
    let point = |name: &str, id: &PointId, kind: Kind, access: Access| {
        let point = find(devices, id, kind, access);
        point.map_err(|problem| format!("duct_pressure.{name}: {problem}"))
    };
    let setpoint = point("setpoint", &it.setpoint, Kind::Number, Access::ReadWrite)?;
    check_limits("duct_pressure", "pa", it.min_pa, it.max_pa, setpoint)?;
    if it.step_pa <= 0.0 {
        return Err("duct_pressure.step_pa: must be more than 0".to_owned());
    }
    // Otherwise the pressure would go up and down for ever.
    if it.less_below_percent >= it.more_above_percent {
        return Err(
            "duct_pressure.less_below_percent: must be less than more_above_percent".to_owned(),
        );
    }
    if it.dampers.is_empty() {
        return Err("duct_pressure.dampers: there must be at least one".to_owned());
    }
    for damper in &it.dampers {
        let (position, in_use) = (&damper.position, &damper.in_use);
        point("dampers.position", position, Kind::Number, Access::Read)?;
        point("dampers.in_use", in_use, Kind::Switch, Access::ReadWrite)?;
    }
    let dampers = it.dampers.into_iter().map(|it| RoomDamper {
        position: it.position,
        in_use: it.in_use,
    });
    Ok(DuctPressureSettings {
        setpoint: it.setpoint,
        dampers: dampers.collect(),
        steps: Steps {
            min: it.min_pa,
            max: it.max_pa,
            step: it.step_pa,
            more_above: it.more_above_percent,
            less_below: it.less_below_percent,
            interval: time("duct_pressure.interval_s", it.interval_s)?,
        },
    })
}

fn check_cold_water(it: ColdWaterInFile, devices: &[Device]) -> Result<ColdWaterSettings, String> {
    let setpoint = find(devices, &it.setpoint, Kind::Number, Access::ReadWrite);
    let setpoint = setpoint.map_err(|problem| format!("cold_water.setpoint: {problem}"))?;
    let Point { min, max, .. } = setpoint;
    if !(*min..=*max).contains(&it.setpoint_c) {
        return Err(format!(
            "cold_water.setpoint_c: the unit takes {min} to {max}, not {}",
            it.setpoint_c
        ));
    }
    for dew_point in &it.dew_points {
        find(devices, dew_point, Kind::Number, Access::Read)
            .map_err(|problem| format!("cold_water.dew_points: {problem}"))?;
    }
    for told in &it.tell {
        let wrong = |problem: String| format!("cold_water.tell: {problem}");
        let Point { min, max, .. } =
            find(devices, told, Kind::Number, Access::ReadWrite).map_err(wrong)?;
        for cold in [it.setpoint_c, it.max_c.unwrap_or(it.setpoint_c)] {
            if !(*min..=*max).contains(&cold) {
                return Err(wrong(format!("{told} takes {min} to {max}, not {cold}")));
            }
        }
    }
    if it.above_dew_point_k < 0.0 {
        return Err("cold_water.above_dew_point_k: must not be less than 0".to_owned());
    }
    let warmest = it.max_c.unwrap_or(it.setpoint_c);
    if !(it.setpoint_c..=*max).contains(&warmest) {
        return Err(format!(
            "cold_water.max_c: must be from setpoint_c, {}, to the {max} that the unit takes",
            it.setpoint_c
        ));
    }
    if it.dew_points.is_empty() == it.max_c.is_some() {
        return Err("cold_water: dew_points and max_c only work together".to_owned());
    }
    Ok(ColdWaterSettings {
        setpoint: it.setpoint,
        cold: it.setpoint_c,
        dew_points: it.dew_points,
        above_dew_point: it.above_dew_point_k,
        warmest,
        tell: it.tell,
    })
}

fn check_rooms(it: RoomsInFile, devices: &[Device]) -> Result<RoomsSettings, String> {
    if it.night_setback_k < 0.0 {
        return Err("rooms.night_setback_k: must not be less than 0".to_owned());
    }
    let warm_up = Duration::try_from_secs_f64(it.warm_up_h * 3600.0);
    let warm_up = warm_up.map_err(|_| "rooms.warm_up_h: must not be less than 0".to_owned())?;
    let rooms = it.rooms.into_iter().map(|it| {
        let cooling = match (it.cooling_setpoint, it.cooling_setpoint_c) {
            (Some(setpoint), Some(cool)) => Some(CoolingSetpoint { setpoint, cool }),
            (None, None) => None,
            _ => {
                return Err(format!(
                    "rooms: {}: cooling_setpoint and cooling_setpoint_c only work together",
                    it.name
                ));
            }
        };
        Ok(Room {
            name: it.name,
            temperature: it.temperature,
            setpoint: it.setpoint,
            warm: it.setpoint_c,
            cooling,
            is_occupied: it.occupied,
        })
    });
    let settings = RoomsSettings {
        rooms: rooms.collect::<Result<_, _>>()?,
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
        if let Some(CoolingSetpoint { setpoint: id, cool }) = &room.cooling {
            let Point { min, max, .. } =
                find(devices, id, Kind::Number, Access::ReadWrite).map_err(wrong)?;
            if !setpoints.insert(id) {
                return Err(wrong(format!("another room has {id} too")));
            }
            if !(*min..=*max).contains(cool) {
                return Err(wrong(format!("{id} takes {min} to {max}, not {cool}")));
            }
            // With a shift, the room unit keeps the two apart.
            if *cool <= room.warm {
                let warm = room.warm;
                return Err(wrong(format!(
                    "it cannot be cooled to {cool} and heated to {warm}"
                )));
            }
        }
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn a_step_is_as_fine_as_a_register_would_have() {
        for (min, max, wanted) in [
            (-50.0, 100.0, 0.1),
            (0.0, 100.0, 0.1),
            (0.0, 5000.0, 1.0),
            (0.0, 100_000.0, 1.0),
            (0.0, 5.0, 0.01),
            (0.0, 0.0, 0.0001),
        ] {
            assert_eq!(step(min, max), wanted, "{min} to {max}");
        }
    }
}
