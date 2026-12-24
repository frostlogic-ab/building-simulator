use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, Serializer};

use super::actuator::Actuator;
use super::sensor::Sensor;
use crate::model::Id;
use crate::model::values::ValueSpec;

/// Which point of which device. It reads `ahu-1/heating-valve`.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(try_from = "String")]
pub struct PointId {
    pub device: Id,
    pub point: Id,
}

impl PointId {
    pub fn new(device: Id, point: Id) -> Self {
        Self { device, point }
    }
}

impl fmt::Display for PointId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.device, self.point)
    }
}

impl FromStr for PointId {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let Some((device, point)) = text.split_once('/') else {
            return Err(format!(
                "\"{text}\" is not a point: write the device and the point, \
                 for example ahu-1/supply-air"
            ));
        };
        let id = |text: &str| Id::try_from(text.to_owned());
        Ok(Self::new(id(device)?, id(point)?))
    }
}

impl TryFrom<String> for PointId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl Serialize for PointId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl JsonSchema for PointId {
    fn schema_name() -> Cow<'static, str> {
        "PointId".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Which point of which device, for example \"ahu-1/heating-valve\".",
            "type": "string"
        })
    }
}

/// What a point is.
#[derive(Clone, Debug, PartialEq)]
pub struct PointSpec {
    /// Its id within the device, its unit and its range.
    pub value: ValueSpec,
    pub kind: Kind,
    /// Whether the device offers it on the network. A physical part never is.
    pub on_network: bool,
}

/// Where the values of a point come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Feels a true value and measures it, for example an air temperature.
    Sensor(Sensor),
    /// Follows a command, for example a valve or a fan.
    Actuator(Actuator),
    /// Asked for from outside and read by the controller, for example a
    /// temperature to hold, or Off and Auto for a whole unit.
    Setpoint,
    /// Reported by the device itself, for example an alarm.
    Status,
    /// A part that only a hand in the building can change, for example a hand
    /// valve. It has a true value only, and is not on the network.
    Physical,
}

/// What the network may do with a point.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    Read,
    ReadWrite,
}

impl PointSpec {
    pub fn new(value: ValueSpec, kind: Kind) -> Self {
        Self {
            value,
            kind,
            on_network: true,
        }
    }

    /// The same point, but only the device itself knows it.
    #[must_use]
    pub fn inside_only(self) -> Self {
        Self {
            on_network: false,
            ..self
        }
    }

    /// `None` when the point is not on the network.
    pub fn access(&self) -> Option<Access> {
        if !self.on_network {
            return None;
        }
        match &self.kind {
            Kind::Sensor(_) | Kind::Status => Some(Access::Read),
            Kind::Actuator(actuator) => Some(actuator.access),
            Kind::Setpoint => Some(Access::ReadWrite),
            Kind::Physical => None,
        }
    }
}
