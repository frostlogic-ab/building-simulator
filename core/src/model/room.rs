//! Rooms: a box with six sides, each with its layers and windows.
//!
//! Coordinates are in metres and shared by the whole building: x to the east,
//! y to the north and z up.

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use super::connection::{Direction, Medium, Port};
use super::values::{ValueSpec, Values};

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Room {
    pub id: Id,
    #[garde(length(min = 1))]
    pub name: String,
    /// The corner furthest to the west, south and down.
    #[garde(dive)]
    pub position: Position,
    /// Inside measurements.
    #[garde(dive)]
    pub size: Size,
    #[garde(dive)]
    pub sides: Sides,
    /// Design values, such as the outdoor air the room needs. A room can leave
    /// out those that do not apply to it.
    #[serde(default)]
    pub settings: Values,
}

impl Room {
    /// The settings a room can have.
    pub fn setting_specs() -> Vec<ValueSpec> {
        vec![
            ValueSpec::number("heat-to", "°C", -40.0, 40.0),
            ValueSpec::number("cool-to", "°C", -40.0, 40.0),
            ValueSpec::number("outdoor-air", "l/s per m²", 0.0, 50.0),
            ValueSpec::number("area-per-person", "m²", 0.1, 1000.0),
            ValueSpec::number("heat-per-person", "W", 0.0, 1000.0),
            ValueSpec::number("lighting-and-equipment-in-use", "W/m²", 0.0, 5000.0),
            ValueSpec::number("lighting-and-equipment-not-in-use", "W/m²", 0.0, 5000.0),
        ]
    }
}

/// A point in the building.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Position {
    #[garde(range(min = -10000.0, max = 10000.0))]
    pub x_m: f64,
    #[garde(range(min = -10000.0, max = 10000.0))]
    pub y_m: f64,
    #[garde(range(min = -10000.0, max = 10000.0))]
    pub z_m: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Size {
    /// From west to east.
    #[garde(range(min = 0.5, max = 500.0))]
    pub width_m: f64,
    /// From south to north.
    #[garde(range(min = 0.5, max = 500.0))]
    pub depth_m: f64,
    #[garde(range(min = 0.5, max = 100.0))]
    pub height_m: f64,
}

/// The six sides that close the room.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Sides {
    #[garde(dive)]
    pub floor: Side,
    #[garde(dive)]
    pub ceiling: Side,
    #[garde(dive)]
    pub north: Side,
    #[garde(dive)]
    pub east: Side,
    #[garde(dive)]
    pub south: Side,
    #[garde(dive)]
    pub west: Side,
}

impl Sides {
    /// Each side with its field name and its length and height in a room of `size`.
    pub(crate) fn with_measures(&self, size: Size) -> [(&'static str, &Side, f64, f64); 6] {
        let Size {
            width_m,
            depth_m,
            height_m,
        } = size;
        [
            ("floor", &self.floor, width_m, depth_m),
            ("ceiling", &self.ceiling, width_m, depth_m),
            ("north", &self.north, width_m, height_m),
            ("east", &self.east, depth_m, height_m),
            ("south", &self.south, width_m, height_m),
            ("west", &self.west, depth_m, height_m),
        ]
    }
}

/// A wall, floor or ceiling as seen from its room.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Side {
    /// The id of a construction.
    pub construction: Id,
    /// What is on the other side.
    pub faces: Faces,
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<Window>,
}

/// What is on the other side of a wall, floor or ceiling.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Faces {
    /// The air outside the building.
    Outdoor,
    /// A space outside the model that always has the same temperature as this room.
    SameTemperature,
    /// Another room, by id.
    Room(Id),
}

/// A window in a side.
///
/// In a wall, `offset_m` runs from its west or south end and `sill_m` is the
/// height above the floor. In a floor or ceiling, `offset_m` runs from the west
/// and `sill_m` from the south.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Window {
    /// The id of a window type.
    pub window_type: Id,
    #[garde(range(min = 0.0, max = 500.0))]
    pub offset_m: f64,
    #[garde(range(min = 0.0, max = 500.0))]
    pub sill_m: f64,
    /// Outer measure of the frame.
    #[garde(range(min = 0.1, max = 100.0))]
    pub width_m: f64,
    /// Outer measure of the frame.
    #[garde(range(min = 0.1, max = 100.0))]
    pub height_m: f64,
}

/// The ports of every room, and of the outdoors.
pub fn air_space_ports() -> Vec<Port> {
    vec![
        Port::new("air", Medium::Air, Direction::Both).optional(),
        Port::new("heat", Medium::Heat, Direction::Both).optional(),
    ]
}
