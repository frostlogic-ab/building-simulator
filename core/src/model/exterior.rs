//! How the building looks from outside, and what is around it. It has no effect on the
//! physics: what the walls are made of there is in the constructions.

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The outside of the building.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    /// What covers the outside walls. Without it, they look like the outermost layer of
    /// their construction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<WallCover>,
    #[serde(default)]
    pub front: Front,
    #[garde(dive)]
    #[serde(default)]
    pub roof: Roof,
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrance: Option<Entrance>,
}

impl Shell {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WallCover {
    Brick,
    Concrete,
    Plank,
    Plaster,
    SheetMetal,
}

/// The side that is taken away to look into the building.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Front {
    /// Like the other sides.
    #[default]
    Walls,
    /// Glass from floor to ceiling, with wood panels between.
    Glazed,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(default, deny_unknown_fields)]
pub struct Roof {
    /// It is always flat when there is equipment on it.
    pub shape: RoofShape,
    pub cover: RoofCover,
    /// How high the wall goes on above the roof. Only for a flat one.
    #[garde(range(min = 0.0, max = 3.0))]
    pub parapet_m: f64,
}

impl Default for Roof {
    fn default() -> Self {
        Self {
            shape: RoofShape::default(),
            cover: RoofCover::default(),
            parapet_m: 0.3,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RoofShape {
    #[default]
    Flat,
    /// Highest along its middle, from west to east.
    Gable,
    /// Highest in the north, and lower towards the south.
    Shed,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RoofCover {
    #[default]
    Gravel,
    Sedum,
    SheetMetal,
}

/// Glass doors on the ground floor, below a canopy. A path leads to them.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Entrance {
    pub side: Facade,
    /// From the west or south end of the side.
    #[garde(range(min = 0.0, max = 500.0))]
    pub offset_m: f64,
    #[garde(range(min = 1.0, max = 50.0))]
    pub width_m: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Facade {
    North,
    East,
    South,
    West,
}

/// What is around the building.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Surroundings {
    #[serde(default)]
    pub trees: Trees,
    /// Along the path to the entrance. They are on when it is dark.
    #[serde(default)]
    pub street_lamps: bool,
    #[serde(default)]
    pub backdrop: Backdrop,
    /// What comes into the building through the ground.
    #[serde(default)]
    pub services: Vec<Service>,
}

impl Surroundings {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trees {
    /// Spruces and birches.
    #[default]
    Mixed,
    Spruce,
    Birch,
    None,
}

/// What is far behind the building.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backdrop {
    /// Nothing but the sky.
    #[default]
    Open,
    City,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Service {
    /// A pipe there and a pipe back.
    DistrictHeating,
    Electricity,
    Water,
}
