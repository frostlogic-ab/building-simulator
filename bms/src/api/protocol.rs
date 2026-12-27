//! The messages between the BMS and a client, as JSON. This is the one definition
//! of them: [`super::typescript`] makes the types of the app from it.
//!
//! After the handshake the BMS sends one [`ServerMessage::Project`], and then a
//! [`ServerMessage::State`] after each reading, but at most 20 times a second. The
//! client sends a [`ClientMessage`] whenever it wants, and gets one answer to each.
//!
//! Every time is in milliseconds since 1970, in the time of the BMS. [`TimeZone`]
//! says how to show it.

use std::collections::BTreeMap;
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::alarms;
use crate::bacnet_client::{self, Service};
use crate::config::{
    self, Access, AddressList, ControlSettings, Kind, ObjectType, Place, PointId, Priority,
    Protocol, Table,
};
use crate::control::heating_curve::CurvePoint;
use crate::control::rooms::Mode;
use crate::modbus_client;
use crate::opcua_client::{self, Certificate};
use crate::points::{Quality, Value};
use crate::poller::{Answer, Asked, Exchange, Poller};
use crate::schedule::{Period, Schedule};
use crate::time::to_milliseconds;

/// What a client sends: one command.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
pub struct ClientMessage {
    /// Chosen by the client. The answer has the same one.
    pub id: u32,
    pub command: Command,
}

/// What a client can ask for.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Command {
    /// Writes a setpoint at the next reading, for example that of the room. One that
    /// the BMS adjusts itself is refused.
    SetSetpoint { point: PointId, value: f64 },
    /// Takes back what the BMS has written to a point, at the next reading. What the next one
    /// in the order of priorities asks for is then in force. Only a BACnet device has
    /// priorities, and one that the BMS adjusts itself is refused.
    LetGo { point: PointId },
    /// Replaces the whole week. It is stored in `control.json`, and counts from the
    /// next reading.
    SetSchedule { schedule: Schedule },
    /// Makes the heating water this much warmer at every outdoor temperature than the
    /// curve says. It is stored in `control.json`, as the next two are.
    ShiftHeatingCurve { shift_k: f64 },
    /// Makes the setpoint of every room this much higher than its own one.
    ShiftRooms { shift_k: f64 },
    /// Lets the rooms be this much colder while nobody is there.
    SetNightSetback { setback_k: f64 },
    /// A person has seen the alarm with this id. If its device wants to know, it is
    /// written there at the next reading.
    Acknowledge { alarm: String },
    /// Asks for the stored values of a point. The answer is a `trend`.
    GetTrend {
        point: PointId,
        /// The first time. Without it, from the oldest value.
        #[serde(skip_serializing_if = "Option::is_none")]
        from_ms: Option<i64>,
        /// The last time. Without it, to the newest value.
        #[serde(skip_serializing_if = "Option::is_none")]
        to_ms: Option<i64>,
    },
    /// Searches the BACnet network for devices, and asks each what points it has. The answer is
    /// `found`. It takes a few seconds, and the BMS goes on in the meantime.
    FindDevices,
    /// Asks an OPC UA server for its points. The answer is `found`, with one device, or
    /// `untrusted`. The BMS goes on in the meantime.
    BrowseServer {
        /// For example `127.0.0.1:4840` or `opc.tcp://127.0.0.1:4840`.
        address: String,
    },
    /// A person has compared the certificate of an OPC UA device, and it is right. The BMS trusts
    /// it from the next reading on, also after its next start.
    TrustCertificate {
        /// That of a certificate that the BMS has told of.
        fingerprint: String,
    },
}

impl Command {
    /// Whether others have to answer first, which takes some time.
    pub(super) fn is_search(&self) -> bool {
        matches!(self, Self::FindDevices | Self::BrowseServer { .. })
    }
}

/// What the BMS sends.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ServerMessage {
    /// What the BMS was told about the building. It is the first message, and is
    /// sent once.
    Project(Box<Project>),
    /// What the BMS knows now. The first one has everything, and the others what
    /// changed since the last one.
    State(Box<State>),
    /// The command with this id was accepted.
    Accepted { id: u32 },
    /// The command with this id was refused, and the BMS goes on as before.
    Refused { id: u32, reason: String },
    /// The stored values that the command with this id asked for, the oldest first.
    /// There are none for the time that a device was silent or the BMS was stopped.
    Trend {
        id: u32,
        times_ms: Vec<i64>,
        /// One for each time. A switch is 0 or 1.
        values: Vec<f64>,
    },
    /// The devices that the command with this id found, in the order of their numbers. Those
    /// that the BMS has already are here too. Each is as its file in the project would be, but
    /// the BMS changes no project itself.
    Found { id: u32, devices: Vec<AddressList> },
    /// The server that the command with this id asks for has a certificate that nobody has said
    /// yes to. After that, the same command can find its points.
    Untrusted { id: u32, certificate: Certificate },
}

/// The devices of the building, and what is stored.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Project {
    pub name: String,
    pub time_zone: TimeZone,
    /// From one reading to the next, in the time of the BMS.
    pub poll_interval_s: f64,
    pub devices: Vec<Device>,
    /// Left out when nothing is stored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trends: Option<Trends>,
}

/// Where a time has to be shown to be the one on the wall of the building.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimeZone {
    /// In UTC. The time is that of a simulated building, which has no time zone.
    Utc,
    /// In the time zone of this computer. The time is that of its clock.
    Computer,
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    /// For example `127.0.0.1:5021`. For a BACnet device it is that of its router.
    pub address: String,
    /// The number of a BACnet device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_number: Option<u32>,
    /// The unit number of a device behind a Modbus gateway, whose address it has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_number: Option<u8>,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Point {
    pub id: PointId,
    pub writable: bool,
    pub place: Place,
    /// What a number can be. A switch has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
}

/// The unit of a number, and its limits.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Range {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub min: f64,
    pub max: f64,
    /// The smallest difference that the BMS makes, for example 0.1.
    pub step: f64,
}

/// What is stored.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Trends {
    pub points: Vec<PointId>,
    /// From one stored value to the next.
    pub interval_s: f64,
    pub keep_days: f64,
}

/// What the BMS knows after a reading or a command.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct State {
    /// The time of the last reading. `null` before the first one.
    pub time_ms: Option<i64>,
    /// The devices that changed.
    pub devices: BTreeMap<String, DeviceState>,
    /// The points that changed, each with all that is known about it.
    pub points: BTreeMap<PointId, PointState>,
    /// How the BMS runs the building, if that changed. Never there when it only
    /// reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<Control>,
    /// The whole alarm list, the oldest first, if anything in it changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alarms: Option<Vec<Alarm>>,
    /// The new requests on the network, the oldest first. Only the last 200 are
    /// kept, so at a high speed some are left out.
    pub requests: Vec<Request>,
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct DeviceState {
    pub contact: Quality,
    /// What went wrong at the last reading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The certificate of an OPC UA device that nobody has said yes to. The BMS does not speak
    /// with the device until then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate: Option<Certificate>,
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct PointState {
    /// If the value could be read lately. It is an old one when this is `silent`.
    pub contact: Quality,
    /// The last value that was read. It is left out when there never was one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// When it was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_at_ms: Option<i64>,
    /// What the BMS wants it to be. The value differs while that is not written yet,
    /// or when someone else has changed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_for: Option<Value>,
    /// Why the device did not accept what the BMS wants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
}

/// How the BMS holds the rooms at their temperature.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Control {
    pub schedule: Schedule,
    /// What the schedule says now.
    pub period: Period,
    /// The one room of the unit. It is left out when there are `rooms`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_temperature: Option<PointId>,
    /// What that room should be. This is the one to change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_setpoint: Option<PointId>,
    pub unit_on: PointId,
    pub unit_running: PointId,
    /// What the BMS adjusts.
    pub supply_air_setpoint: PointId,
    /// How warm the heating water is. It is left out when the BMS does not decide that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heating_curve: Option<HeatingCurve>,
    /// The rooms whose setpoints the BMS decides. They are left out when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rooms: Option<Rooms>,
}

/// How the BMS sets the heating water by the outdoor temperature.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct HeatingCurve {
    /// Where the outdoor temperature is read.
    pub outdoor_temperature: PointId,
    /// What the BMS adjusts.
    pub supply_setpoint: PointId,
    /// How much warmer the water is than the settings say, in K.
    pub shift_k: f64,
    /// The corners of the curve as it counts, with its shift and within its limits, from
    /// the coldest outdoor temperature to the mildest. Beyond them it goes on level.
    pub line: Vec<CurvePoint>,
    /// Where on the curve the BMS is. It stays there while the weather station is
    /// silent. It is left out until that has answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<CurvePoint>,
}

/// How warm the BMS wants the rooms.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Rooms {
    pub mode: Mode,
    /// How much higher every setpoint is than that of the room itself, in K.
    pub shift_k: f64,
    /// How much colder the rooms may be while nobody is there, in K.
    pub night_setback_k: f64,
    /// How long before people come the rooms get the setpoints of the day.
    pub warm_up_h: f64,
    pub rooms: Vec<Room>,
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Room {
    pub name: String,
    pub temperature: PointId,
    /// What the BMS adjusts.
    pub setpoint: PointId,
    /// If people work there. A room without them is as warm at night as by day.
    pub occupied: bool,
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Alarm {
    pub id: String,
    pub text: String,
    pub priority: Priority,
    pub device: String,
    /// It is left out when the device does not answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<PointId>,
    pub state: alarms::State,
    /// When the BMS found the cause.
    pub since_ms: i64,
    /// Why the device did not accept the acknowledge. The alarm is active again then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
}

/// A request to a device, and its answer. Or a notice from a device that a value has changed.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Request {
    /// Counts all requests, from 1.
    pub number: u64,
    pub time_ms: i64,
    pub device: String,
    /// Where it came from, for example `127.0.0.1:50354`. The device knows the BMS by
    /// this address. It is left out when there was no connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub message: Message,
    /// Whether the device answered at all. It also does that to refuse a request.
    pub answered: bool,
    /// Why it did not succeed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// What was said, as the protocol has it.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "protocol", rename_all = "kebab-case")]
pub enum Message {
    ModbusTcp {
        action: Action,
        table: Table,
        /// The first register, from 0 in each table.
        address: u16,
        /// How many registers.
        count: u16,
        /// What the registers hold, as they were sent. It is left out when there was no
        /// good answer to a read.
        #[serde(skip_serializing_if = "Option::is_none")]
        registers: Option<Vec<u16>>,
    },
    BacnetIp {
        service: Service,
        /// Those that it is about, with their present values. There are none in a search for the
        /// device.
        objects: Vec<ObjectValue>,
        /// Of a write.
        #[serde(skip_serializing_if = "Option::is_none")]
        priority: Option<u8>,
    },
    OpcUa {
        service: opcua_client::Service,
        /// Those that it is about, with their values. There are none when it is about the
        /// connection.
        nodes: Vec<NodeValue>,
    },
}

/// A variable of an OPC UA device.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct NodeValue {
    pub node_id: String,
    /// What was read or written. It is left out when nothing was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

/// An object of a BACnet device.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct ObjectValue {
    pub object_type: ObjectType,
    pub instance: u32,
    /// What was read or written. It is left out when nothing was read, and when a write lets go
    /// of the object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Read,
    Write,
}

/// What a [`State`] is made from.
pub(crate) struct Look<'a> {
    pub read: Option<SystemTime>,
    pub poller: &'a Poller,
    pub alarms: Vec<alarms::Alarm>,
    pub control: Option<(&'a ControlSettings, Period)>,
    pub rooms: Option<Mode>,
    pub place_on_curve: Option<CurvePoint>,
}

impl Project {
    pub fn new(project: &config::Project, time_zone: TimeZone) -> Self {
        let trends = project.trends.as_ref().map(|it| Trends {
            points: it.points.clone(),
            interval_s: it.interval.as_secs_f64(),
            keep_days: it.keep.as_secs_f64() / (24.0 * 3600.0),
        });
        Self {
            name: project.name.clone(),
            time_zone,
            poll_interval_s: project.poll.interval.as_secs_f64(),
            devices: project.devices.iter().map(Device::new).collect(),
            trends,
        }
    }
}

impl Device {
    fn new(device: &config::Device) -> Self {
        let points = device.points.iter().map(|point| Point {
            id: id(device, point),
            writable: point.access == Access::ReadWrite,
            place: point.place.clone(),
            range: (point.kind == Kind::Number).then(|| Range {
                unit: point.unit.clone(),
                min: point.min,
                max: point.max,
                step: point.step,
            }),
        });
        Self {
            id: device.id.clone(),
            name: device.name.clone(),
            protocol: device.protocol,
            address: device.address().to_string(),
            device_number: device.number,
            unit_number: device.unit,
            points: points.collect(),
        }
    }
}

fn id(device: &config::Device, point: &config::Point) -> PointId {
    PointId {
        device: device.id.clone(),
        point: point.id.clone(),
    }
}

impl State {
    /// All that the BMS knows.
    pub(crate) fn of(look: &Look) -> Self {
        let devices = look.poller.points().devices();
        let states = devices.iter().map(|it| {
            let state = DeviceState {
                contact: it.quality(),
                problem: it.problem().map(str::to_owned),
                certificate: it.certificate().cloned(),
            };
            (it.config().id.clone(), state)
        });
        let points = devices.iter().flat_map(|device| {
            let points = device.points().iter();
            points.map(|it| {
                let last = it.last();
                let state = PointState {
                    contact: it.quality(),
                    value: last.map(|it| it.value),
                    read_at_ms: last.map(|it| to_milliseconds(it.at)),
                    asked_for: it.asked_for(),
                    refusal: it.refusal().map(str::to_owned),
                };
                (id(device.config(), it.config()), state)
            })
        });
        Self {
            time_ms: look.read.map(to_milliseconds),
            devices: states.collect(),
            points: points.collect(),
            control: look
                .control
                .map(|(settings, period)| Control::new(settings, period, look)),
            alarms: Some(look.alarms.iter().map(Alarm::new).collect()),
            requests: look.poller.exchanges().map(Request::new).collect(),
        }
    }

    /// What someone who knows `old` must be told to know this. Both have everything.
    pub(crate) fn since(&self, old: &Self) -> Self {
        fn changed<K: Clone + Ord, V: Clone + PartialEq>(
            new: &BTreeMap<K, V>,
            old: &BTreeMap<K, V>,
        ) -> BTreeMap<K, V> {
            let new = new.iter().filter(|(id, it)| old.get(id) != Some(it));
            new.map(|(id, it)| (id.clone(), it.clone())).collect()
        }
        let told = old.requests.last().map_or(0, |it| it.number);
        let requests = self.requests.iter().filter(|it| it.number > told);
        Self {
            time_ms: self.time_ms,
            devices: changed(&self.devices, &old.devices),
            points: changed(&self.points, &old.points),
            control: self.control.clone().filter(|_| self.control != old.control),
            alarms: self.alarms.clone().filter(|_| self.alarms != old.alarms),
            requests: requests.cloned().collect(),
        }
    }
}

impl Control {
    fn new(settings: &ControlSettings, period: Period, look: &Look) -> Self {
        let it = &settings.supply_air;
        // With rooms, the unit has no room of its own.
        let own_room = it.rooms.first().filter(|_| settings.rooms.is_none());
        let heating_curve = settings.heating_curve.as_ref().map(|it| HeatingCurve {
            outdoor_temperature: it.outdoor_temperature.clone(),
            supply_setpoint: it.supply_setpoint.clone(),
            shift_k: it.curve.shift,
            line: it.curve.line(),
            now: look.place_on_curve,
        });
        let rooms = settings.rooms.as_ref().zip(look.rooms);
        let rooms = rooms.map(|(it, mode)| Rooms {
            mode,
            shift_k: it.shift,
            night_setback_k: it.night_setback,
            warm_up_h: it.warm_up.as_secs_f64() / 3600.0,
            rooms: { it.rooms.iter() }
                .map(|it| Room {
                    name: it.name.clone(),
                    temperature: it.temperature.clone(),
                    setpoint: it.setpoint.clone(),
                    occupied: it.is_occupied,
                })
                .collect(),
        });
        Self {
            schedule: settings.schedule.clone(),
            period,
            room_temperature: own_room.map(|it| it.temperature.clone()),
            room_setpoint: own_room.map(|it| it.setpoint.clone()),
            unit_on: it.unit_on.clone(),
            unit_running: it.unit_running.clone(),
            supply_air_setpoint: it.supply_air_setpoint.clone(),
            heating_curve,
            rooms,
        }
    }
}

impl Alarm {
    fn new(alarm: &alarms::Alarm) -> Self {
        let alarms::Alarm {
            id,
            text,
            priority,
            device,
            point,
            state,
            since,
            refusal,
        } = alarm.clone();
        Self {
            id,
            text,
            priority,
            device,
            point,
            state,
            since_ms: to_milliseconds(since),
            refusal,
        }
    }
}

impl Request {
    fn new(exchange: &Exchange) -> Self {
        let Exchange {
            number,
            at,
            device,
            from,
            request,
            answer,
            answered,
        } = exchange.clone();
        let (answer, problem) = match answer {
            Ok(answer) => (Some(answer), None),
            Err(problem) => (None, Some(problem)),
        };
        Self {
            number,
            time_ms: to_milliseconds(at),
            device,
            from: from.map(|it| it.to_string()),
            message: match request {
                Asked::Modbus(asked) => Message::over_modbus(asked, answer),
                Asked::Bacnet(asked) => Message::over_bacnet(asked, answer),
                Asked::OpcUa(asked) => Message::over_opcua(asked, answer),
            },
            answered,
            problem,
        }
    }
}

impl Message {
    fn over_modbus(asked: modbus_client::Asked, answer: Option<Answer>) -> Self {
        match asked {
            modbus_client::Asked::Read {
                table,
                first,
                count,
            } => Self::ModbusTcp {
                action: Action::Read,
                table,
                address: first,
                count,
                registers: match answer {
                    Some(Answer::Registers(registers)) => Some(registers),
                    _ => None,
                },
            },
            modbus_client::Asked::Write { address, register } => Self::ModbusTcp {
                action: Action::Write,
                table: Table::Holding,
                address,
                count: 1,
                registers: Some(vec![register]),
            },
        }
    }

    fn over_bacnet(asked: bacnet_client::Asked, answer: Option<Answer>) -> Self {
        let bacnet_client::Asked {
            service,
            objects,
            value: written,
            priority,
        } = asked;
        let values = values_in(answer);
        let objects = objects.into_iter().enumerate().map(|(at, it)| ObjectValue {
            object_type: it.object_type,
            instance: it.instance,
            value: written.or_else(|| values.get(at).copied().flatten()),
        });
        Self::BacnetIp {
            service,
            objects: objects.collect(),
            priority,
        }
    }

    fn over_opcua(asked: opcua_client::Asked, answer: Option<Answer>) -> Self {
        let opcua_client::Asked {
            service,
            nodes,
            value: written,
        } = asked;
        let values = values_in(answer);
        let nodes = nodes.into_iter().enumerate().map(|(at, it)| NodeValue {
            node_id: it,
            value: written.or_else(|| values.get(at).copied().flatten()),
        });
        Self::OpcUa {
            service,
            nodes: nodes.collect(),
        }
    }
}

fn values_in(answer: Option<Answer>) -> Vec<Option<Value>> {
    match answer {
        Some(Answer::Values(values)) => values,
        _ => Vec::new(),
    }
}
