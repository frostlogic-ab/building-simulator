//! What walls, floors, ceilings and windows are made of.

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;

/// The layers of a wall, floor or ceiling.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Construction {
    pub id: Id,
    #[garde(length(min = 1))]
    pub name: String,
    /// From the room outwards, all the way to the other side.
    #[garde(length(min = 1), dive)]
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    #[garde(length(min = 1))]
    pub material: String,
    #[garde(range(min = 0.0005, max = 2.0))]
    pub thickness_m: f64,
    /// Thermal conductivity in W/(m·K).
    #[garde(range(min = 0.005, max = 500.0))]
    pub conductivity_w_mk: f64,
    /// Density in kg/m³.
    #[garde(range(min = 1.0, max = 12000.0))]
    pub density_kg_m3: f64,
    /// Specific heat capacity in J/(kg·K).
    #[garde(range(min = 100.0, max = 5000.0))]
    pub heat_capacity_j_kgk: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A kind of window: panes of glass with a gas gap between each pair, in a frame.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct WindowType {
    pub id: Id,
    #[garde(length(min = 1))]
    pub name: String,
    /// From the outside to the room.
    #[garde(length(min = 1), dive)]
    pub panes: Vec<Pane>,
    /// From the outside to the room, one fewer than the panes.
    #[garde(dive)]
    pub gaps: Vec<Gap>,
    #[garde(dive)]
    pub frame: Frame,
    /// The share of the sun's heat that gets into the room through the glass, when the
    /// sun shines straight at it (EN 410). A building with a location must have this.
    #[garde(inner(range(min = 0.0, max = 1.0)))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub g_value: Option<f64>,
}

/// A pane of glass.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Pane {
    #[garde(range(min = 0.001, max = 0.1))]
    pub thickness_m: f64,
    /// Thermal conductivity in W/(m·K).
    #[garde(range(min = 0.1, max = 5.0))]
    pub conductivity_w_mk: f64,
    /// Share of heat radiation given off by the surface that faces outwards.
    #[garde(range(min = 0.01, max = 1.0))]
    pub emissivity_outside: f64,
    /// Share of heat radiation given off by the surface that faces the room.
    #[garde(range(min = 0.01, max = 1.0))]
    pub emissivity_inside: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The gas between two panes.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Gap {
    #[garde(range(min = 0.002, max = 0.3))]
    pub thickness_m: f64,
    pub gas: Gas,
    /// Share of the gap filled with the gas. The rest is air.
    #[garde(range(min = 0.0, max = 1.0))]
    pub gas_share: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Gas {
    Air,
    Argon,
    Krypton,
}

/// The frame around the glass.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    /// Share of the window area that is frame.
    #[garde(range(min = 0.0, max = 0.9))]
    pub area_share: f64,
    /// Heat transfer from room air to outdoor air in W/(m²·K).
    #[garde(range(min = 0.1, max = 10.0))]
    pub u_value_w_m2k: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}
