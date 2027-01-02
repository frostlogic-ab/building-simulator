//! Rooms: a box with six sides, each with its layers and windows.
//!
//! Coordinates are in metres and shared by the whole building: x to the east,
//! y to the north and z up. The ground outside is at z = 0.

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use super::connection::{Direction, Medium, Port};
use super::occupancy::Week;
use super::values::{ValueSpec, Values};

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Room {
    pub id: Id,
    #[garde(length(min = 1))]
    pub name: String,
    /// What the room is for, such as `office`, `meeting-room`, `quiet-room`, `server-room`
    /// or `plant-room`. The 3D view furnishes the room for it, and leaves a room with a
    /// use that it does not know empty. It has no effect on the physics. A room without
    /// this is an office.
    #[serde(rename = "use", skip_serializing_if = "Option::is_none")]
    pub used_as: Option<Id>,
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
    /// When people are in the room, and its lighting and equipment run. A room without
    /// this is empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_use: Option<Week>,
    /// What lies in the room and takes long to warm.
    #[garde(dive)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goods: Option<Goods>,
    /// Where it is open to another room, as between two parts of one hall. Only one of the two
    /// rooms says that.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Opening>,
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
            // What cooking and washing give off besides the people, while the room is in use.
            ValueSpec::number("moisture-in-use", "g/h", 0.0, 1_000_000.0),
        ]
    }
}

/// A closed core with stairs and a lift, through one floor or more. It can stand in a
/// room. It has no effect on the physics.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Stairs {
    /// The corner furthest to the west, south and down.
    #[garde(dive)]
    pub position: Position,
    /// Outside measurements.
    #[garde(dive)]
    pub size: Size,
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
    /// The side with this field name.
    ///
    /// # Panics
    /// If there is no such side.
    pub(crate) fn side(&self, name: &str) -> &Side {
        match name {
            "floor" => &self.floor,
            "ceiling" => &self.ceiling,
            "north" => &self.north,
            "east" => &self.east,
            "south" => &self.south,
            "west" => &self.west,
            _ => panic!("a room has no side \"{name}\""),
        }
    }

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

/// The side that the next room has towards a side with this field name.
///
/// # Panics
/// If there is no such side.
pub(crate) fn opposite(side: &str) -> &'static str {
    match side {
        "floor" => "ceiling",
        "ceiling" => "floor",
        "north" => "south",
        "south" => "north",
        "east" => "west",
        "west" => "east",
        _ => panic!("a room has no side \"{side}\""),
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
    /// The doors to the next room that let air through. Only one of the two rooms says that
    /// they are there. A wall without any is drawn with a door too, but no air passes that.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doors: Vec<Door>,
}

/// What is on the other side of a wall, floor or ceiling.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Faces {
    /// The air outside the building.
    Outdoor,
    /// A space outside the model that always has the same temperature as this room.
    SameTemperature,
    /// A space outside the model that always has this temperature, in °C. It can be a space
    /// of the building that is described as a room, but does not have the same size. That
    /// room then does not feel the heat.
    SpaceAt(#[schemars(range(min = -50.0, max = 100.0))] f64),
    /// Another room, by id. The opposite side of that room faces this one. It has the
    /// same size and windows, and the same layers in the other order.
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
    /// What keeps the sun out.
    #[garde(dive)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<Shading>,
}

/// What keeps the sun out of a window.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Shading {
    /// How far a roof or a ledge stands out from the wall, right above a window in a
    /// wall. It is much wider than the window.
    #[garde(range(min = 0.0, max = 100.0))]
    #[serde(default)]
    pub overhang_m: f64,
    /// The share of the sun's heat that a blind, a curtain or a film lets through.
    #[garde(range(min = 0.0, max = 1.0))]
    #[serde(default = "everything")]
    pub lets_through: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A door between two rooms. While it is open, the cold air flows out below and as much warm
/// air flows in above, with the moisture that it carries.
///
/// `offset_m` runs from the west or south end of the wall. A door stands on the floor.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Door {
    #[garde(range(min = 0.0, max = 500.0))]
    pub offset_m: f64,
    #[garde(range(min = 0.1, max = 20.0))]
    pub width_m: f64,
    #[garde(range(min = 0.1, max = 20.0))]
    pub height_m: f64,
    /// How often it is opened in each hour in which the room that has the door is in use. It
    /// is shut the rest of the time.
    #[garde(range(min = 0.0, max = 720.0))]
    pub openings_per_h: f64,
    /// The seconds that it stays open each time.
    #[garde(range(min = 0.0, max = 3600.0))]
    pub open_s: f64,
    /// The share of the air that a curtain of plastic strips holds back.
    #[garde(range(min = 0.0, max = 1.0))]
    #[serde(default)]
    pub held_back: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A place without any wall between two rooms, as where one large hall is described as several
/// rooms so that each can have its own temperature. It is always open.
///
/// Air that enters one room and leaves from the other passes here. Besides that, cold air flows
/// out below and as much warm air flows back above it, with the moisture that they carry.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    /// The id of the other room, which touches this one. Their sides there need not have the same
    /// size, and do not have to name each other.
    pub to: Id,
    #[garde(range(min = 0.1, max = 500.0))]
    pub width_m: f64,
    /// How high the two layers of cold and warm air are together. Cold air that comes from
    /// cabinets lies no higher than those, also in a higher hall.
    #[garde(range(min = 0.1, max = 100.0))]
    pub height_m: f64,
    /// The share of the two flows that shelves and other things in the way hold back.
    #[garde(range(min = 0.0, max = 1.0))]
    #[serde(default)]
    pub held_back: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Goods that lie in a room, such as food on the shelves of a cold room.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Goods {
    /// What they are.
    #[garde(length(min = 1))]
    pub name: String,
    #[garde(range(min = 0.1, max = 1e6))]
    pub mass_kg: f64,
    /// The share of the mass that is water, in %. It says how much heat they take, and how
    /// much of them can freeze.
    #[garde(range(min = 0.0, max = 100.0))]
    pub water_percent: f64,
    /// Between the goods and the air, for all of their surface together, in W/K.
    #[garde(range(min = 0.1, max = 1e6))]
    pub conductance_w_k: f64,
    /// The warmest that they may be, in °C. It changes nothing in the simulation. Tests and
    /// people compare the goods with it.
    #[garde(range(min = -50.0, max = 50.0))]
    pub at_most_c: f64,
    /// The same for a short time during a defrost, if they may be warmer then.
    #[garde(inner(range(min = -50.0, max = 50.0)))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_most_in_defrost_c: Option<f64>,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

fn everything() -> f64 {
    1.0
}

/// The ports of every room, and of the outdoors.
pub fn air_space_ports() -> Vec<Port> {
    vec![
        Port::new("air", Medium::Air, Direction::Both).optional(),
        Port::new("heat", Medium::Heat, Direction::Both).optional(),
        // In the floor, or the sewer in the street.
        Port::new("drain", Medium::Drain, Direction::In).optional(),
    ]
}
