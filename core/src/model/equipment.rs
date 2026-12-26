//! The equipment in a building.

use std::collections::BTreeSet;

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use super::room::Position;
use super::values::Values;
use crate::equipment::description::ProtocolName;

/// One piece of equipment.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Equipment {
    pub id: Id,
    #[garde(length(min = 1))]
    pub name: String,
    /// The id of an equipment type in the library.
    #[serde(rename = "type")]
    pub type_id: Id,
    /// The id of the room it stands in. Without one it stands outside the
    /// modelled rooms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<Id>,
    /// The middle of its underside.
    #[garde(dive)]
    pub position: Position,
    /// How far it is turned, counter-clockwise from above.
    #[garde(range(min = 0.0, max = 360.0))]
    #[serde(default)]
    pub rotation_deg: f64,
    /// What it is built for.
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    pub sizes: Values,
    /// What a person can set on it.
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    pub settings: Values,
    /// The protocols that it speaks on the network. Without this, they are the usual ones of its
    /// type. It is not on the network when there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocols: Option<BTreeSet<ProtocolName>>,
    /// The devices behind it, when it is a Modbus gateway. They have no port of their own: a
    /// program reaches each of them at the port of the gateway, by its unit number.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<DeviceBehind>,
}

/// A device behind a Modbus gateway.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct DeviceBehind {
    /// The unit number that it answers to, from 1 to 247. No other device behind the same
    /// gateway has it.
    #[garde(range(min = 1, max = 247))]
    #[schemars(range(min = 1, max = 247))]
    pub unit_number: u8,
    /// The id of the device.
    pub device: Id,
}
