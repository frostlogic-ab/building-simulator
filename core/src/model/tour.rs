//! Guided tours: the camera goes from stop to stop, and a text says what is there.
//!
//! A type of equipment has one in its `equipment.json`, which shows its parts. A building has
//! them in `tours.json`: one of the building, and one of its BMS. Like the shots of the film
//! view, they only show the building, and no step depends on them. So a tour of a building may
//! name something that is not there any more. The app then leaves that out.

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use super::film::{ShotEvent, ShotView};
use super::room::Position;

/// The tours of a building.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Tours {
    /// Shows how the systems of the building depend on each other.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub building: Option<Tour>,
    /// Shows what the BMS does.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bms: Option<Tour>,
}

/// A tour of the whole building.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Tour {
    #[garde(length(chars, min = 1, max = 60))]
    pub name: String,
    #[garde(length(min = 1, max = 50), dive)]
    pub stops: Vec<TourStop>,
}

/// One stop of a tour of a building. The building goes back to how it was before each of
/// them, and when the tour ends.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct TourStop {
    #[garde(length(chars, min = 1, max = 60))]
    pub title: String,
    /// What there is to see, in plain words. As in a caption of the film view, the id of a
    /// point in braces stands for its true value now, for example `{outdoor/temperature}`.
    #[garde(length(chars, min = 1, max = 500))]
    pub text: String,
    /// The seconds until the tour goes on by itself.
    #[garde(range(min = 1.0, max = 600.0))]
    pub duration_s: f64,
    /// Simulated seconds for each second, from 1 to 600. It is 1 without this.
    #[garde(inner(range(min = 1.0, max = 600.0)))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f64>,
    /// What is highlighted and cut open.
    #[garde(skip)]
    #[serde(default, skip_serializing_if = "ShotView::is_default")]
    pub view: ShotView,
    /// Where the camera goes. Without it, all of what `view` opens up is in the picture, or
    /// else the whole building.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraPlace>,
    /// What happens at the stop, as in a shot of the film view.
    #[garde(length(max = 100), dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ShotEvent>,
}

/// A place for the camera.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct CameraPlace {
    #[garde(dive)]
    pub position: Position,
    /// What the camera looks at.
    #[garde(dive)]
    pub target: Position,
}

/// One step of the tour of a type of equipment: some of its parts, and what they do.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[serde(deny_unknown_fields)]
pub struct EquipmentStop {
    #[garde(length(chars, min = 1, max = 60))]
    pub title: String,
    /// What the parts do, in plain words. The id of a point of this equipment in braces stands
    /// for its true value now, for example `{supply-air}`. `{supply-air:0}` has no decimals.
    #[garde(length(chars, min = 1, max = 500))]
    pub text: String,
    /// The seconds until the tour goes on by itself.
    #[garde(range(min = 1.0, max = 600.0))]
    pub duration_s: f64,
    /// The parts of the body that the camera goes to. All of them are in the picture, however
    /// large the equipment is.
    #[garde(length(min = 1))]
    pub parts: Vec<Id>,
    /// From which side the camera looks at them.
    #[garde(dive)]
    pub from: Side,
    /// How much of what is around the parts is in the picture too, in m.
    #[garde(range(min = 0.0, max = 10.0))]
    #[serde(default)]
    pub around_m: f64,
}

/// A direction, as seen by someone who stands in front of the equipment. Only how large the
/// three are beside each other counts.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Side {
    #[garde(range(min = -100.0, max = 100.0))]
    pub right: f64,
    #[garde(range(min = -100.0, max = 100.0))]
    pub up: f64,
    /// Towards whoever stands there. More than 0, because the camera never goes behind it.
    #[garde(range(min = 0.01, max = 100.0))]
    pub front: f64,
}

/// The names in braces in a text, without the number of decimals behind a colon. `None` when a
/// brace has no other one that belongs to it.
pub fn names_in(text: &str) -> Option<Vec<&str>> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let (name, after) = rest[at..].strip_prefix('{')?.split_once('}')?;
        if name.contains('{') {
            return None;
        }
        names.push(name.split_once(':').map_or(name, |(name, _)| name));
        rest = after;
    }
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::names_in;

    #[test]
    fn finds_the_names_in_a_text() {
        assert_eq!(names_in("nothing"), Some(vec![]));
        assert_eq!(names_in("{a/b} and {c:1}."), Some(vec!["a/b", "c"]));
        assert_eq!(names_in("{a"), None);
        assert_eq!(names_in("a}"), None);
        assert_eq!(names_in("{a{b}"), None);
    }
}
