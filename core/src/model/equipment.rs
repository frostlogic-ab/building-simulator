//! The equipment in a building, and what the model must know about its type.

use std::collections::BTreeMap;

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use super::connection::Port;
use super::room::Position;
use super::values::{ValueSpec, Values};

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
}

/// What the model must know about a type of equipment to check a building.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentType {
    /// Whether it only works inside a room.
    pub needs_room: bool,
    pub ports: Vec<Port>,
    pub sizes: Vec<ValueSpec>,
    pub settings: Vec<ValueSpec>,
}

/// The equipment types a building can use, by id.
pub type Library = BTreeMap<Id, EquipmentType>;
