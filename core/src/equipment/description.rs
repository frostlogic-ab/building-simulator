//! What `equipment.json` says about a type of equipment. This is the one
//! definition of the format: the JSON Schema is made from it.

use std::collections::{BTreeMap, BTreeSet};
use std::env::consts::EXE_SUFFIX;
use std::fmt;
use std::net::SocketAddrV4;
use std::path::PathBuf;

use clap::ValueEnum;
use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::controller::FunctionType;
use super::parts::PartType;
use super::refrigeration::RefrigerantName;
use crate::clock::STEP;
use crate::model::Id;
use crate::model::connection::Port;
use crate::model::equipment::Equipment;
use crate::model::room::Position;
use crate::model::tour::EquipmentStop;
use crate::model::values::{Quantity, Value, ValueKind, ValueSpec, Values};
use crate::protocols::Table;

/// A type of equipment: what it is made of, and what a building must know to use
/// it. Built-in equipment and your own have the same description.
// Only `load` and `library` make one, so it is always checked.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct EquipmentType {
    /// The version of the equipment format.
    pub format_version: u32,
    #[garde(length(min = 1))]
    pub name: String,
    pub description: Option<String>,
    /// Whether it only works inside a room.
    #[serde(default)]
    pub needs_room: bool,
    /// Whether a person can put it in a room although it also works outside of one, such as a
    /// refrigeration plant. What `needs_room` can always stand in one.
    #[serde(default)]
    pub can_stand_in_room: bool,
    /// Whether a person can take it from the library and place it in a building. It
    /// then has a default for each size and setting.
    #[serde(default)]
    pub placeable: bool,
    /// What it is built for. Each building gives the values.
    pub sizes: Vec<ValueSpec>,
    /// What a person can set on it. Each building gives the values.
    pub settings: Vec<ValueSpec>,
    /// Sizes and settings to begin with when it is taken from the library. A
    /// building says all its values itself, also those that are the same. A setting that a
    /// building does not have gets its default here, because the building can be older than
    /// the setting.
    #[serde(default)]
    pub defaults: Defaults,
    /// Ready-made ones to take from the library, such as one for each length. Without any, the
    /// library has only the one with the `defaults`.
    #[serde(default)]
    pub versions: Vec<Version>,
    /// Where air, water, electricity and so on enter and leave.
    pub connections: Vec<Port>,
    /// The electricity that it needs to work. Without this, it runs as if it always had
    /// power, and the electrical network of the building knows nothing of it.
    #[garde(dive)]
    pub power: Option<PowerUse>,
    /// The physical parts, and how air, water, refrigerant and electricity pass them.
    #[garde(dive)]
    pub body: Vec<Part>,
    /// What it can measure.
    #[garde(dive)]
    pub sensors: Vec<Sensor>,
    /// What it can move.
    #[garde(dive)]
    pub actuators: Vec<Actuator>,
    /// The logic inside it. Equipment without any has no controller.
    #[garde(dive)]
    pub controller: Option<Controller>,
    /// What it normally speaks on the network. A person can choose others, or more, for each
    /// piece of equipment.
    #[serde(default)]
    pub protocol: ProtocolName,
    /// What it speaks besides `protocol` when nobody has chosen. A device list for a BMS has it
    /// over `protocol`.
    #[serde(default)]
    pub also_speaks: BTreeSet<ProtocolName>,
    /// Who answers for it on the network.
    #[serde(default)]
    pub network: Network,
    /// What it offers on the network, in the order of its point list. A sensor or
    /// an actuator that is not here is known only to its own controller. There are none
    /// when its own program answers on the network.
    pub points: Vec<Point>,
    /// Its 3D shape.
    #[garde(dive)]
    pub look: Look,
    /// A short tour through its parts that says how it works. Without any, the app only lists
    /// the parts.
    #[garde(length(max = 50), dive)]
    #[serde(default)]
    pub tour: Vec<EquipmentStop>,
    /// The text of its file, when it is a type of your own. Built-in equipment has none.
    #[serde(skip)]
    pub own_file: Option<String>,
}

impl EquipmentType {
    /// The protocols that equipment of this type speaks when nobody has chosen others.
    pub fn usual_protocols(&self) -> BTreeSet<ProtocolName> {
        let mut usual = self.also_speaks.clone();
        usual.insert(self.protocol);
        usual
    }

    /// Whether equipment of this type can go on as one of `other` without starting anew,
    /// because only its name, its look and other things that do not run are different.
    pub fn works_like(&self, other: &Self) -> bool {
        let working = |it: &Self| Self {
            name: String::new(),
            description: None,
            placeable: false,
            can_stand_in_room: false,
            defaults: Defaults::default(),
            versions: Vec::new(),
            protocol: ProtocolName::default(),
            also_speaks: BTreeSet::new(),
            network: Network::Simulator,
            look: Look {
                size: LookSize {
                    width_m: 1.0,
                    depth_m: 1.0,
                    height_m: 1.0,
                },
                width_from: None,
                above_floor_m: 0.0,
                below_ceiling_m: None,
                shapes: Vec::new(),
            },
            tour: Vec::new(),
            own_file: None,
            ..it.clone()
        };
        working(self) == working(other)
    }

    /// The box around `equipment`, which must be of this type, before it is turned.
    pub fn box_around(&self, equipment: &Equipment) -> LookSize {
        let width = self.look.width_from.as_ref();
        let width = width.and_then(|it| equipment.sizes.get(it));
        match width.map(|it| it.value) {
            Some(Value::Number(width_m)) => LookSize {
                width_m,
                ..self.look.size
            },
            _ => self.look.size,
        }
    }

    /// Your own program, if one is its controller.
    pub fn program(&self) -> Option<&Program> {
        self.controller.as_ref()?.program.as_ref()
    }

    /// Whether it has a status that motors of other equipment can follow: a number
    /// from 0 to 100% with this id.
    pub fn can_move_motors(&self, status: &Id) -> bool {
        self.points.iter().any(|it| match it {
            Point::Status {
                id,
                kind: ValueKind::Number { unit, min, max, .. },
            } => id == status && unit == "%" && *min >= 0.0 && *max <= 100.0,
            _ => false,
        })
    }

    /// The points that a setting decides: a setpoint that starts at it, or a part
    /// that a hand moves.
    pub fn points_set_by(&self, setting: &Id) -> impl Iterator<Item = &Id> {
        let moved = self.actuators.iter().filter(move |it| match &it.by {
            MovedBy::Hand { setting: it } => it == setting,
            MovedBy::Motor(_) => false,
        });
        let asked = self.points.iter().filter(move |it| match it {
            Point::Setpoint { start, .. } => matches!(start, Given::Setting(it) if it == setting),
            _ => false,
        });
        moved.map(|it| &it.id).chain(asked.map(Point::id))
    }
}

/// How equipment uses electricity. While it has none, its motors run down, its valves go to
/// their safe positions, and its controller and its network server are dead. This is so in a
/// building with an electricity supply. In one without, all equipment has power.
///
/// What the parts of its body use is added to `standby_w` by itself.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct PowerUse {
    /// The id of the connection where the electricity comes in, or of a place between two
    /// parts, such as the bar behind the main breaker of a switchboard.
    pub from: Id,
    pub phases: Phases,
    /// What its controller and its other electronics use all the time, in W. It becomes heat
    /// where the equipment stands.
    #[garde(range(min = 0.0, max = 100_000.0))]
    pub standby_w: f64,
    /// The share of the apparent power that is power, from 0.1 to 1.
    #[garde(range(min = 0.1, max = 1.0))]
    pub power_factor: f64,
    /// The seconds from when the power comes back until its controller works and it answers
    /// on the network.
    #[garde(range(min = 0.0, max = 3600.0))]
    #[serde(default)]
    pub start_time_s: f64,
    /// Where the values come from.
    pub source: Option<String>,
}

/// How equipment is connected to the electricity.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Phases {
    /// Between one phase and neutral, 230 V. Which phase follows from the id of the
    /// equipment, so that `room-unit-1`, `room-unit-2` and `room-unit-3` have one each.
    One,
    /// To all three phases, 400 V, with the same load on each.
    Three,
}

/// One of the three phases.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum PhaseName {
    L1,
    L2,
    L3,
}

/// Values for some or all sizes and settings of a type.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    #[serde(default)]
    pub sizes: Values,
    #[serde(default)]
    pub settings: Values,
}

/// Equipment of a type as a person can take it from the library.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub id: Id,
    /// What the library says of it under the name of the type, for example `Open, 2.5 m`.
    pub name: String,
    /// Those that are not here are as in the `defaults` of the type.
    #[serde(default)]
    pub sizes: Values,
    #[serde(default)]
    pub settings: Values,
}

/// A physical part, with the equations of its type.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub id: Id,
    #[serde(rename = "type")]
    pub part_type: PartType,
    /// The ways that air, water, refrigerant and electricity take through the part. Its type
    /// decides which it has.
    pub paths: BTreeMap<Id, Path>,
    /// What the part is built for. Its type decides which sizes it has.
    pub sizes: BTreeMap<Id, Given>,
    /// What its circuit is filled with. Only a receiver has this.
    pub refrigerant: Option<RefrigerantName>,
}

/// The place where air comes from the room that the equipment stands in, or goes back to it,
/// without any duct.
pub const IN_ROOM: &str = "room";

/// From one place to another. A place is a connection of the equipment, or any
/// name for a place between two parts. Parts that share a place are joined there. For air,
/// the place `room` is the room that the equipment stands in.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Path {
    /// Where the air, water, refrigerant or electricity normally enters.
    pub from: Id,
    /// Where it normally leaves.
    pub to: Id,
}

/// A value that is the same in every building, or that each building gives.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(try_from = "GivenFields")]
pub enum Given {
    Fixed(Quantity),
    /// The size of the equipment with this id.
    Size(Id),
    /// So many times that size. It follows when the size is changed.
    Times {
        size: Id,
        times: f64,
        /// Of the result.
        unit: String,
    },
    /// The setting of the equipment with this id.
    Setting(Id),
}

/// A value with its unit, or the id of a size or of a setting of the equipment.
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "Given")]
#[serde(deny_unknown_fields)]
struct GivenFields {
    /// The id of a size of the equipment. Each building gives the value.
    size: Option<Id>,
    /// The id of a setting of the equipment. Each building gives the value.
    setting: Option<Id>,
    /// The value is so many times `size`, for example 240 l/s for each metre of a length.
    times: Option<f64>,
    /// The same value in every building.
    value: Option<Value>,
    /// The unit of `value`, if it is a number, or of the result with `times`.
    unit: Option<String>,
    /// Where `value` or `times` comes from.
    source: Option<String>,
}

impl TryFrom<GivenFields> for Given {
    type Error = &'static str;

    fn try_from(fields: GivenFields) -> Result<Self, Self::Error> {
        match fields {
            GivenFields {
                size: None,
                setting: None,
                times: None,
                value: Some(value),
                unit,
                source,
            } => Ok(Self::Fixed(Quantity {
                value,
                unit,
                source,
            })),
            GivenFields {
                size: Some(size),
                setting: None,
                times: None,
                value: None,
                unit: None,
                source: None,
            } => Ok(Self::Size(size)),
            GivenFields {
                size: Some(size),
                setting: None,
                times: Some(times),
                value: None,
                unit: Some(unit),
                source: _,
            } => Ok(Self::Times { size, times, unit }),
            GivenFields {
                size: None,
                setting: Some(setting),
                times: None,
                value: None,
                unit: None,
                source: None,
            } => Ok(Self::Setting(setting)),
            _ => Err(
                "must have a value with its unit, or only a size, or a size with times and a \
                 unit, or only a setting",
            ),
        }
    }
}

impl Given {
    /// What it is for `equipment`, which must be of the type that says this.
    pub fn value(&self, equipment: &Equipment) -> Value {
        match self {
            Self::Fixed(quantity) => quantity.value,
            Self::Size(id) => equipment.sizes[id].value,
            Self::Times { size, times, .. } => match equipment.sizes[size].value {
                Value::Number(number) => Value::Number(number * times),
                Value::Switch(_) => unreachable!("the type is checked"),
            },
            Self::Setting(id) => equipment.settings[id].value,
        }
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Sensor {
    /// Also the id of its point.
    pub id: Id,
    pub measures: Measures,
    pub range: Range,
    #[garde(dive)]
    pub accuracy: Accuracy,
    /// The id of a setting that is a switch. While it is on, the wire of the sensor is broken,
    /// and it shows the smallest value of its range.
    #[serde(default)]
    pub broken_when: Option<Id>,
}

/// What a sensor feels.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Measures {
    /// Of the air, water or refrigerant at a place, in °C.
    Temperature { place: Id },
    /// Along a path of a part, in l/s.
    AirFlow { part: Id, path: Id },
    /// Along a path of a part, in l/s.
    WaterFlow { part: Id, path: Id },
    /// Of the water at a place, in kPa above the air outside the pipe. It is counted at the
    /// height of the street.
    WaterPressure { place: Id },
    /// The air pressure lost along a path of a part, in Pa.
    PressureDrop { part: Id, path: Id },
    /// Of the air at a place, in Pa above the outdoors. Below zero, the air is sucked there.
    AirPressure { place: Id },
    /// Of the air in the room that the equipment stands in, in °C.
    RoomTemperature,
    /// Of the air in the room that the equipment stands in, in ppm.
    RoomCo2,
    /// The relative humidity of the air in the room that the equipment stands in, in %.
    RoomHumidity,
    /// Of the surface of the chilled beams in the room that the equipment stands in, where it is
    /// coldest, in °C. In a room without any, the sensor hangs in the air.
    ChilledSurfaceTemperature,
    /// Of the goods in the room that the equipment stands in, in °C. In a room without any,
    /// the sensor hangs in the air.
    GoodsTemperature,
    /// Of the goods in a display case where they are warmest, in °C.
    CaseGoodsTemperature { part: Id },
    /// How many doors of a display case are open. There are none in an open one.
    CaseDoors { part: Id },
    /// How many doors of the room that the equipment stands in are open.
    RoomDoors,
    /// How far the doors of an entrance are open, in %: 0 or 100.
    EntranceDoors { part: Id },
    /// Of the refrigerant at a place, in bar above the air outside the pipe.
    RefrigerantPressure { place: Id },
    /// The electricity that a fan, an electric heater, a compressor or a custom part uses, or that
    /// passes an electricity meter, in kW, or in W where that is the unit of the range. A register
    /// of Modbus holds whole steps, so W is for what uses less than some kW.
    Power { part: Id },
    /// Between a phase and neutral at a place, in V.
    Voltage { place: Id, phase: PhaseName },
    /// Of one phase through a breaker or an electricity meter, in A.
    Current { part: Id, phase: PhaseName },
    /// What an electricity meter has counted, in kWh. It starts again from zero at the
    /// largest value of the range.
    Energy { part: Id },
    /// Of the metal of a radiator or a ceiling panel, on average, or of a chilled beam, or an
    /// evaporator or a condenser in air, where it is coldest, in °C.
    SurfaceTemperature { part: Id },
    /// What a radiator, a ceiling panel or a chilled beam gives to its room, by radiation and to
    /// the air, in kW. Below zero, the room warms it.
    HeatToRoom { part: Id },
    /// Of the water in a tank with layers, in °C. `height_percent` says how far up: 0 is the
    /// bottom and 100 the top.
    TankTemperature { part: Id, height_percent: f64 },
    /// Of the rock at the walls of boreholes, as their mean, in °C. It is what the water in them
    /// gets as warm as when it stands still.
    RockTemperature { part: Id },
    /// Of the air outdoors, in °C, wherever the equipment is.
    OutdoorTemperature,
    /// The relative humidity of the air outdoors, in %.
    OutdoorHumidity,
    /// Outdoors, in m/s.
    WindSpeed,
    /// All sun on level ground, straight and from the rest of the sky, in W/m².
    Sun,
    /// What the setting with this id says, in its unit. It is for what the simulator does not
    /// calculate, such as the oil in a compressor: a person sets how much there is, and the
    /// equipment finds out as a real one would.
    Setting { id: Id },
}

/// The other unit that a power can have.
pub const WATT: &str = "W";

impl Measures {
    /// `None` when it is that of a setting.
    pub fn unit(&self) -> Option<&'static str> {
        Some(match self {
            Self::Temperature { .. }
            | Self::SurfaceTemperature { .. }
            | Self::TankTemperature { .. }
            | Self::RockTemperature { .. }
            | Self::RoomTemperature
            | Self::ChilledSurfaceTemperature
            | Self::GoodsTemperature
            | Self::CaseGoodsTemperature { .. }
            | Self::OutdoorTemperature => "°C",
            Self::CaseDoors { .. } | Self::RoomDoors => "doors",
            Self::RoomCo2 => "ppm",
            Self::AirFlow { .. } | Self::WaterFlow { .. } => "l/s",
            Self::WaterPressure { .. } => "kPa",
            Self::PressureDrop { .. } | Self::AirPressure { .. } => "Pa",
            Self::RefrigerantPressure { .. } => "bar",
            Self::Power { .. } | Self::HeatToRoom { .. } => "kW",
            Self::Voltage { .. } => "V",
            Self::Current { .. } => "A",
            Self::Energy { .. } => "kWh",
            Self::RoomHumidity | Self::OutdoorHumidity | Self::EntranceDoors { .. } => "%",
            Self::WindSpeed => "m/s",
            Self::Sun => "W/m²",
            Self::Setting { .. } => return None,
        })
    }
}

/// The smallest and largest value that a sensor can show.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub unit: String,
    pub min: f64,
    pub max: f64,
}

impl Range {
    pub fn kind(&self) -> ValueKind {
        ValueKind::number(&self.unit, self.min, self.max)
    }
}

/// How a sensor differs from the truth.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Accuracy {
    /// The seconds until it has followed 63% of a sudden change.
    #[garde(range(min = 0.0, max = 86400.0))]
    pub delay_s: f64,
    /// The standard deviation of what it adds at random in each step.
    #[garde(range(min = 0.0, max = 1e6))]
    pub noise: f64,
    /// What it always adds.
    #[garde(range(min = -1e6, max = 1e6))]
    pub offset: f64,
    /// The smallest difference it can show. 0 for no rounding.
    #[garde(range(min = 0.0, max = 1e6))]
    pub rounding: f64,
    /// Where the values come from.
    pub source: Option<String>,
}

/// Something that moves parts of the body.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Actuator {
    /// Also the id of its point.
    pub id: Id,
    /// The parts that it moves, all in the same way: the speed of a fan, a pump,
    /// a compressor or a wheel, the position of a damper or a valve, the power of a
    /// heater, or whether a breaker is on. Only a hand can switch a breaker on.
    #[garde(length(min = 1))]
    pub moves: Vec<Id>,
    // Validated in `check`, because garde leaves the kind out of the path.
    pub by: MovedBy,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum MovedBy {
    /// A motor that follows a command from 0 to 100%. It starts at 0%.
    Motor(Motor),
    /// Only a hand in the building. The network cannot see it.
    Hand {
        /// The setting that says where it stands: a switch for open or shut, or a
        /// number in %.
        setting: Id,
    },
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Motor {
    /// The seconds from 0 to 100%.
    #[garde(range(min = 0.0, max = 86400.0))]
    pub travel_time_s: f64,
    /// Where it goes without power or with a dead controller.
    pub safe_position: SafePosition,
    /// Measures where it really is, in %.
    #[garde(dive)]
    pub position_sensor: Option<Accuracy>,
    /// The id of a status in % that this motor is wired to, in place of a controller
    /// of its own. It is that of the first equipment in the same room that has such a
    /// status, for example a room unit. In a room without any, the motor is asked for
    /// 0%.
    pub follows_room: Option<Id>,
    /// Where the values come from.
    pub source: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum SafePosition {
    /// It stays where it is.
    Stay,
    /// A spring takes it to this position, in %.
    At(f64),
}

/// The logic inside the equipment: built-in functions that work side by side, or
/// your own program in their place. It sees only what is measured, and moves only
/// what has a motor.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Controller {
    /// The simulated seconds from one round to the next, in whole steps of 0.5.
    #[garde(range(min = 0.5, max = 3600.0))]
    pub interval_s: f64,
    #[serde(default)]
    pub functions: Vec<Function>,
    /// Your own program, in place of functions.
    pub program: Option<Program>,
}

impl Controller {
    /// The number of steps from one round to the next.
    pub fn interval_steps(&self) -> u64 {
        (self.interval_s / STEP.as_secs_f64()) as u64
    }
}

/// Software of your own that runs as its own program. It talks to the simulator
/// over the equipment link, which `docs/equipment-link.md` describes.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Program {
    /// How the simulator starts it: the program, and then each of its arguments. A
    /// program that lies in the equipment folder is taken from there, and any other
    /// is found as in a terminal. It runs in the equipment folder. Without a
    /// command, the building waits for a program that you start yourself, for
    /// example from a debugger.
    pub command: Option<Vec<String>>,
    /// Whether the building waits for its answer in each round.
    #[serde(default)]
    pub timing: Timing,
    /// The real seconds that it may take for an answer. After that it counts as
    /// dead until it answers. Without this, the building waits for a program in
    /// step for ever, so that you can stop at a breakpoint, and one that runs
    /// freely has 5 seconds.
    pub time_limit_s: Option<f64>,
    /// The equipment folder. Built-in equipment has none.
    #[serde(skip)]
    pub folder: Option<PathBuf>,
}

impl Program {
    /// The file in the equipment folder that a person writes to change what the program
    /// does: `heater.py` when `python heater.py` starts it. When none of the command is
    /// there, for example because it is not built yet, it is what the command starts.
    /// `None` without a command.
    pub fn file(&self) -> Option<&str> {
        let command = self.command.as_deref()?;
        let is_there = |name: &str| {
            let folder = self.folder.as_deref();
            folder.is_some_and(|it| {
                it.join(name).is_file() || it.join(format!("{name}{EXE_SUFFIX}")).is_file()
            })
        };
        let own = command.iter().find(|it| is_there(it));
        own.or(command.first()).map(String::as_str)
    }
}

/// How a program and the building go together in time.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Timing {
    /// The building stands still in each round until the program has answered. The
    /// same program then gives the same run.
    #[default]
    InStep,
    /// The building waits for nothing, as real hardware does. It uses the newest
    /// answer. This is for a building that runs in real time.
    FreeRunning,
}

/// One thing that the controller does.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Function {
    pub id: Id,
    #[serde(rename = "type")]
    pub function_type: FunctionType,
    /// What it looks at: the id of a sensor, actuator, setpoint or status for
    /// each thing that its type needs to know. Of an actuator, it sees the
    /// measured position.
    pub reads: BTreeMap<Id, Id>,
    /// What it decides: the id of an actuator, setpoint or status for each result
    /// that its type has.
    pub writes: BTreeMap<Id, Id>,
    /// How it is tuned.
    #[serde(default)]
    pub values: BTreeMap<Id, Tuning>,
}

/// What a function is tuned with: the same in every building, or a share of what the
/// equipment is built for.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(try_from = "TuningFields")]
pub enum Tuning {
    Fixed(Quantity),
    /// So much of the size of the equipment with this id. It follows when the size is
    /// changed.
    Share {
        size: Id,
        percent: f64,
        /// Where `percent` comes from.
        source: Option<String>,
    },
}

/// A value with its unit, or a share of a size of the equipment.
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "Tuning")]
#[serde(deny_unknown_fields)]
struct TuningFields {
    /// The same value in every building.
    value: Option<Value>,
    /// The unit of `value`, if it is a number.
    unit: Option<String>,
    /// The id of a size of the equipment, in the unit that is needed here. Each building
    /// gives the size, and `percent` says how much of it this is.
    size: Option<Id>,
    /// The share of `size`, in %. More than 0, and it can be more than 100.
    percent: Option<f64>,
    /// Where `value` or `percent` comes from.
    source: Option<String>,
}

impl TryFrom<TuningFields> for Tuning {
    type Error = &'static str;

    fn try_from(fields: TuningFields) -> Result<Self, Self::Error> {
        match fields {
            TuningFields {
                value: Some(value),
                unit,
                size: None,
                percent: None,
                source,
            } => Ok(Self::Fixed(Quantity {
                value,
                unit,
                source,
            })),
            TuningFields {
                value: None,
                unit: None,
                size: Some(size),
                percent: Some(percent),
                source,
            } => Ok(Self::Share {
                size,
                percent,
                source,
            }),
            _ => Err("must have a value with its unit, or a size with a percent of it"),
        }
    }
}

impl Tuning {
    /// What it is for `equipment`, which must be of the type that says this.
    pub fn value(&self, equipment: &Equipment) -> Value {
        match self {
            Self::Fixed(quantity) => quantity.value,
            Self::Share { size, percent, .. } => match equipment.sizes[size].value {
                Value::Number(whole) => Value::Number(share(whole, *percent)),
                Value::Switch(_) => unreachable!("the type is checked"),
            },
        }
    }
}

/// So many percent of `whole`.
pub(super) fn share(whole: f64, percent: f64) -> f64 {
    whole * percent / 100.0
}

/// A protocol that equipment can speak on the network.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Deserialize,
    Eq,
    JsonSchema,
    Ord,
    PartialEq,
    PartialOrd,
    Serialize,
    ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum ProtocolName {
    #[default]
    ModbusTcp,
    BacnetIp,
    OpcUa,
}

impl fmt::Display for ProtocolName {
    /// As in files and in the local API.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ModbusTcp => "modbus-tcp",
            Self::BacnetIp => "bacnet-ip",
            Self::OpcUa => "opc-ua",
        })
    }
}

/// Who answers for the equipment on the network.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Network {
    /// The simulator offers its `points`.
    #[default]
    Simulator,
    /// Its own program has a server of its own, as the real product will. The simulator
    /// opens no port for it, and only tells others where it is.
    Own(OwnServer),
    /// It passes on Modbus requests to other devices, and has no `points` itself. Each
    /// building lists them in the `devices` of the equipment, with a unit number each.
    ModbusGateway(ModbusGateway),
}

impl Network {
    /// The server of its own program, if that answers.
    pub fn own(&self) -> Option<&OwnServer> {
        match self {
            Self::Own(server) => Some(server),
            Self::Simulator | Self::ModbusGateway(_) => None,
        }
    }

    pub fn gateway(&self) -> Option<&ModbusGateway> {
        match self {
            Self::ModbusGateway(gateway) => Some(gateway),
            Self::Simulator | Self::Own(_) => None,
        }
    }
}

/// One port on the network, with a serial line to many small devices behind it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ModbusGateway {
    /// How long the serial line is busy with one request and its answer, in ms. The next
    /// request waits until then.
    pub request_time: Given,
}

/// How to reach the server of a program of your own, by the protocol that it speaks.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum OwnServer {
    ModbusTcp(ModbusServer),
}

/// A Modbus TCP server in a program of your own.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ModbusServer {
    /// Where the program listens, for example `127.0.0.1:5101`. It must be on this
    /// computer. The simulator does not tell the program, so it must know this itself.
    pub address: SocketAddrV4,
    /// What it offers there.
    pub points: Vec<ModbusPoint>,
}

/// A register of 16 bits with a sign.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ModbusPoint {
    pub id: Id,
    pub table: Table,
    /// The number that is sent, from 0 in each table.
    pub address: u16,
    pub kind: ValueKind,
    /// The value is what the register holds times this.
    #[serde(default = "one")]
    pub scale: f64,
    /// Whether the network may write it. Only a holding register can be written.
    #[serde(default)]
    pub writable: bool,
}

fn one() -> f64 {
    1.0
}

/// Something the equipment offers on the network.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Point {
    /// What a sensor measures. It can only be read.
    Sensor { id: Id },
    /// What an actuator is asked for, and where it is.
    Actuator {
        id: Id,
        /// Whether the network may command it directly.
        #[serde(default)]
        writable: bool,
    },
    /// Asked for by the network and read by the controller.
    Setpoint {
        id: Id,
        kind: ValueKind,
        /// Its value before anyone has written to it.
        start: Given,
    },
    /// Reported by the controller, for example an alarm. Until it reports, a
    /// switch is off and a number is at its smallest.
    Status { id: Id, kind: ValueKind },
}

impl Point {
    pub fn id(&self) -> &Id {
        match self {
            Self::Sensor { id }
            | Self::Actuator { id, .. }
            | Self::Setpoint { id, .. }
            | Self::Status { id, .. } => id,
        }
    }
}

/// The 3D shape, inside and outside. The simulation does not use it, but equipment can only
/// be placed where its box fits in the room.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// The box around it, before it is turned.
    #[garde(dive)]
    pub size: LookSize,
    /// The id of a size in m that says how wide it is, for equipment that comes in several
    /// lengths. It takes the place of the width in `size`.
    #[serde(default)]
    pub width_from: Option<Id>,
    /// How high above the floor it hangs when it is taken from the library, for example to
    /// leave room for pipes from below. 0 stands on the floor.
    #[garde(range(min = 0.0, max = 100.0))]
    #[serde(default)]
    pub above_floor_m: f64,
    /// How far the top of its box is below the ceiling when it is taken from the library, for
    /// equipment that hangs from there in a room of any height. Its pipes then join it from
    /// above. `above_floor_m` is not used.
    #[garde(inner(range(min = 0.0, max = 100.0)))]
    #[serde(default)]
    pub below_ceiling_m: Option<f64>,
    /// What it is drawn with. Without any, it is a plain box.
    #[garde(dive)]
    pub shapes: Vec<Shape>,
}

impl Look {
    /// How high above the floor the underside of its box is when it is placed in a room of
    /// this height, in m.
    pub fn height_in(&self, room: f64) -> f64 {
        let hangs = |below: f64| room - below - self.size.height_m;
        self.below_ceiling_m.map_or(self.above_floor_m, hangs)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[serde(deny_unknown_fields)]
pub struct LookSize {
    /// From west to east.
    #[garde(range(min = 0.01, max = 100.0))]
    pub width_m: f64,
    /// From south to north.
    #[garde(range(min = 0.01, max = 100.0))]
    pub depth_m: f64,
    #[garde(range(min = 0.01, max = 100.0))]
    pub height_m: f64,
}

/// The 3D parts that the app has. They are in `app/src/renderer/equipment/parts/`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ShapeName {
    /// A box with doors around an air handling unit.
    Casing,
    Damper,
    /// A round piece of duct with one blade in it, and a box with its motor and its electronics
    /// on the side.
    DuctDamper,
    Filter,
    Wheel,
    Fan,
    Coil,
    Valve,
    Gauge,
    Pump,
    ControllerBox,
    /// A round tank that stands.
    Tank,
    /// A floor plate with an open rack behind it, for equipment without a casing.
    Frame,
    PlateHeatExchanger,
    /// A valve that lets water through one way only.
    CheckValve,
    ExpansionVessel,
    HeatMeter,
    /// A water meter with a wheel that turns as fast as the water flows.
    WaterMeter,
    /// Two steel panels with folded plates between them.
    Radiator,
    /// The valve at a radiator, with a small motor on it.
    RadiatorValve,
    /// A white plate that hangs from the ceiling, with pipes on top.
    CeilingPanel,
    /// Racks side by side, full of servers.
    ServerRack,
    /// A flat box on a wall, with a screen.
    WallUnit,
    /// A pole with a foot, for what measures the weather.
    Mast,
    /// The white plates around a thermometer outdoors.
    WeatherScreen,
    /// Three cups that the wind turns.
    Anemometer,
    /// A glass dome that measures the sun.
    SunSensor,
    /// A closed steel shell with the compressor and its motor in it. It lies when it is wider
    /// than high.
    Compressor,
    /// A compressor that is bolted together, with two heads in front and its motor behind them. A
    /// bar on it shows how fast it runs.
    PistonCompressor,
    /// A steel bottle that takes the oil out of the hot gas.
    OilSeparator,
    /// A cabinet on the floor with the controller of a large machine, and its screen.
    ControlCabinet,
    /// A small green lamp that is lit while its part runs.
    Lamp,
    /// A small brass valve that drops the pressure of a refrigerant, with a motor on top.
    ExpansionValve,
    /// A steel tank that lies, where liquid refrigerant waits.
    Receiver,
    /// Tubes with fins that refrigerant boils in, with the frost that settles on them.
    Evaporator,
    /// A flat fan behind a guard, which blows to the front.
    AxialFan,
    /// Rods that glow while they melt the frost of an evaporator.
    HeatingRods,
    /// A white box under the ceiling with slots for the cold air, and its pipes on top.
    ChilledBeam,
}

/// One 3D shape.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub shape: ShapeName,
    /// The part of the body that it shows. The shape moves as this part does.
    pub part: Option<Id>,
    /// Its middle, counted from the middle of the underside of the equipment.
    #[garde(dive)]
    pub position: Position,
}
