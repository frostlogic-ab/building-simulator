//! Ducts, pipes, cables and other links between ports.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use super::room::Position;
use super::values::{ValueSpec, Values};

/// What flows through a connection.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Medium {
    Air,
    Water,
    Refrigerant,
    Electricity,
    /// Water that runs away by itself, such as melted frost. It has no pressure and no heat that
    /// anything here counts.
    Drain,
    Heat,
    Network,
}

impl Medium {
    /// The sizes a connection with this medium has.
    pub fn size_specs(self) -> Vec<ValueSpec> {
        let length = ValueSpec::number("length", "m", 0.01, 10000.0);
        match self {
            Self::Air => vec![length, ValueSpec::number("diameter", "mm", 50.0, 3000.0)],
            Self::Water | Self::Refrigerant | Self::Drain => {
                vec![length, ValueSpec::number("diameter", "mm", 2.0, 1000.0)]
            }
            Self::Electricity => {
                vec![
                    length,
                    ValueSpec::number("cross-section", "mm²", 0.5, 1000.0),
                ]
            }
            Self::Heat | Self::Network => vec![],
        }
    }
}

impl fmt::Display for Medium {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Air => "air",
            Self::Water => "water",
            Self::Refrigerant => "refrigerant",
            Self::Electricity => "electricity",
            Self::Drain => "a drain",
            Self::Heat => "heat",
            Self::Network => "network",
        })
    }
}

/// A place on equipment, a room or the outdoors where a connection can end.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub id: Id,
    pub medium: Medium,
    pub direction: Direction,
    /// Whether the equipment does nothing until something is connected here.
    #[serde(default = "yes")]
    pub required: bool,
    /// The line of the building that it belongs on, such as `heating-supply` or
    /// `heating-return`. The app offers only ports on the same line to connect to. Without
    /// it, it offers every port for the same medium.
    #[serde(default)]
    pub line: Option<Id>,
}

/// Which way the medium normally goes, as seen from the equipment.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    In,
    Out,
    Both,
}

fn yes() -> bool {
    true
}

impl Port {
    /// A port that must be connected.
    ///
    /// # Panics
    /// If `id` is not a valid id.
    pub fn new(id: &str, medium: Medium, direction: Direction) -> Self {
        Self {
            id: Id::try_from(id.to_owned()).expect("a valid id"),
            medium,
            direction,
            required: true,
            line: None,
        }
    }

    /// The same port, but it may be left open.
    #[must_use]
    pub fn optional(self) -> Self {
        Self {
            required: false,
            ..self
        }
    }
}

/// A duct, pipe, cable or other link. Several can meet in one port, which is how
/// a duct or pipe branches.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub id: Id,
    pub medium: Medium,
    /// Where the medium normally comes from.
    pub from: End,
    /// Where the medium normally goes.
    pub to: End,
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    pub sizes: Values,
    /// The middle of the duct or pipe from `from` to `to`: the port where it starts, each
    /// bend, and the port where it ends. The physics uses the `length`, which is that of the
    /// route when the simulator has laid it. Without a route, the 3D view finds a way itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route: Vec<Position>,
}

/// One end of a connection.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    /// The id of a piece of equipment or a room, or `outdoor`.
    pub id: Id,
    /// The port there. A room and the outdoors have `air`, `heat` and `drain`.
    pub port: Id,
}

impl End {
    /// Where air enters and leaves a room.
    pub(crate) fn air_of(room: &Id) -> Self {
        Self {
            id: room.clone(),
            port: Id::try_from("air".to_owned()).expect("a valid id"),
        }
    }
}
