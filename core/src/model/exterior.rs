//! How the building looks from outside, and what is around it. It has no effect on the
//! physics: what the walls are made of there is in the constructions.

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::room::Position;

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
    /// Where lorries bring the goods: a door that rolls up.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goods_door: Option<Entrance>,
    /// Signs that hang from a ceiling, and those on the outside, which give light.
    /// The app has room for the words of these and of the sign pillar.
    #[garde(length(max = 60), dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signs: Vec<Sign>,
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
    /// Glass from the floor up where the rooms have windows, as in a shop, and walls elsewhere.
    ShopWindow,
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
    /// Wooden beams that can be seen in each room that is higher than one floor.
    #[garde(dive)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beams: Option<Beams>,
}

/// Beams of glued wood that carry the roof, from the front to the back.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Beams {
    /// From one beam to the next.
    #[garde(range(min = 1.0, max = 20.0))]
    pub spacing_m: f64,
    /// So much of the roof over them is taken away together with the front, to look down into
    /// the room between the beams.
    #[garde(range(min = 0.0, max = 500.0))]
    #[serde(default)]
    pub open_m: f64,
}

impl Default for Roof {
    fn default() -> Self {
        Self {
            shape: RoofShape::default(),
            cover: RoofCover::default(),
            parapet_m: 0.3,
            beams: None,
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

/// A few words on a board.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Sign {
    #[garde(length(min = 1, max = 30))]
    pub text: String,
    /// Its middle. In a room it hangs from the ceiling.
    #[garde(dive)]
    pub position: Position,
    /// The side that it can be read from.
    pub faces: Facade,
    /// Its height is a quarter of that.
    #[garde(range(min = 0.2, max = 20.0))]
    pub width_m: f64,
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
    /// On the side of the building that it says. The path to the entrance goes across it.
    /// It is not drawn on the side that the app opens to look into the building: the one from
    /// which the most rooms can be seen, and of those the one with the least glass.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub car_park: Option<CarPark>,
    /// Whether a lorry stands at the goods door, in a yard of asphalt. It is not drawn on the
    /// side that the app opens, either.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lorry: bool,
}

/// Places for cars beside the building. What shines there is on when it is dark.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct CarPark {
    pub side: Facade,
    /// From the building outwards.
    #[garde(range(min = 9.0, max = 60.0))]
    pub width_m: f64,
    /// How many cars stand there. No more than there is room for are drawn.
    #[garde(range(max = 200))]
    #[serde(default)]
    pub cars: u32,
    /// A roof with trolleys under it.
    #[serde(default)]
    pub trolley_shelter: bool,
    /// What a high sign at the street says: a name, and below it the hours.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_pillar: Option<SignPillar>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct SignPillar {
    #[garde(length(min = 1, max = 30))]
    pub name: String,
    #[garde(inner(length(min = 1, max = 30)))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<String>,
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
