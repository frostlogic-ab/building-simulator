//! The shots of the film view: how the camera moves, what is highlighted, what the caption
//! says and what happens in the building.
//!
//! They only show the building, and no step depends on them. So they may name something
//! that is not in the building any more. The app then leaves that out.

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use super::room::Position;
use super::values::Value;
use crate::points::PointId;

/// The longest shot, in seconds.
const LONGEST_SHOT: f64 = 600.0;

/// The shots of the film view, in the order in which they are played.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Film {
    #[garde(length(max = 200), dive)]
    pub shots: Vec<Shot>,
}

/// One shot. The building goes back to how it was before each of them.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    /// Short, for the bar of the film view.
    #[garde(length(chars, min = 1, max = 60))]
    pub name: String,
    /// Simulated seconds for each second of the film, from 1 to 600.
    #[garde(range(min = 1.0, max = 600.0))]
    pub speed: f64,
    /// What is highlighted and cut open when the shot begins.
    #[garde(skip)]
    #[serde(default, skip_serializing_if = "ShotView::is_default")]
    pub view: ShotView,
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<Caption>,
    /// Where the camera goes. It moves smoothly through all of them, and stands still at the
    /// first and the last one. Together they take from half a second to ten minutes.
    #[garde(length(min = 1, max = 100), custom(check_length), dive)]
    pub camera: Vec<CameraPoint>,
    /// What happens during the shot. With a recording, only `show` does.
    #[garde(length(max = 100), dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ShotEvent>,
}

/// What the 3D view shows of the building.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShotView {
    /// The system that is highlighted, such as `air`, `heat`, `el`, `net` or `temp`, or
    /// `none` for the building alone. Without it, everything is shown, and so it is with a
    /// system that the app does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<Id>,
    /// The id of the equipment or the room that is opened up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<Id>,
    /// The highest floor in the picture, where 0 is the lowest one. Without it, all of them
    /// are there, with the roof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_floor: Option<u32>,
    /// Whether the side of the building towards the camera has its wall.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub front_closed: bool,
}

impl ShotView {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The text over the picture. In both parts, the id of a point in braces stands for its true
/// value now, for example `{outdoor/temperature}`. `{ahu-1/supply-air-flow:1}` has one
/// decimal. `{time}` is the time of the building, and `{rooms}` the mean temperature of its
/// rooms. What is between two pairs of asterisks is bold: `**{time}**`.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Caption {
    /// The large text.
    #[garde(length(chars, max = 200))]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The smaller text below it.
    #[garde(length(chars, max = 400))]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// A place that the camera passes.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct CameraPoint {
    #[garde(dive)]
    pub position: Position,
    /// What the camera looks at. It is sharp, and what is much closer or further away is not.
    #[garde(dive)]
    pub target: Position,
    /// The seconds until the next point. At the last one, the camera stays for that long.
    #[garde(range(min = 0.0, max = LONGEST_SHOT))]
    pub duration_s: f64,
}

/// Something that happens at a set time in a shot.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct ShotEvent {
    /// The seconds of the film since the shot began.
    #[garde(range(min = 0.0, max = LONGEST_SHOT))]
    pub at_s: f64,
    #[garde(skip)]
    pub action: ShotAction,
}

/// What an event does. All but `show` are the commands of the local API with the same name.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ShotAction {
    /// Highlights and cuts open something else.
    Show { view: ShotView },
    /// Changes something that only a hand can, for example a shut-off valve.
    ChangePhysically { point: PointId, value: Value },
    /// Puts an actuator in Hand.
    SetHand { point: PointId, value: Value },
    /// Puts an actuator back in Auto.
    SetAuto { point: PointId },
    /// Writes to a point as anyone on the network can.
    Write { point: PointId, value: Value },
}

fn check_length(camera: &[CameraPoint], _: &()) -> garde::Result {
    let seconds: f64 = camera.iter().map(|it| it.duration_s).sum();
    if (0.5..=LONGEST_SHOT).contains(&seconds) {
        Ok(())
    } else {
        Err(garde::Error::new(format!(
            "a shot takes from 0.5 to {LONGEST_SHOT} seconds, and this one takes {seconds}"
        )))
    }
}
