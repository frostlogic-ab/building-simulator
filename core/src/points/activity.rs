use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;

use schemars::JsonSchema;
use serde::Serialize;

use super::commands::Priority;
use super::spec::PointId;
use crate::clock::Moment;
use crate::model::commands::BuildingChange;
use crate::model::values::Value;

/// One accepted change of a point or of the building.
///
/// A controller that steers its own actuators in Auto is not listed: it does so
/// all the time.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub at: Moment,
    pub who: Sender,
    pub what: What,
    /// The priority of a write or a release. `None` for the lowest, which is that of everyone
    /// who did not choose one, and for other changes.
    pub priority: Option<Priority>,
    /// Whether it took back an earlier change.
    pub is_undo: bool,
}

/// What was changed.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(untagged)]
pub enum What {
    Point {
        point: PointId,
        change: Change,
        old: Value,
        new: Value,
    },
    Building(BuildingChange),
}

/// Who made a change.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Sender {
    /// The person who uses the app.
    You,
    Bms,
    /// The device that the point belongs to.
    Device,
    /// Another program on the network.
    Address(SocketAddr),
    /// One that has said who uses it, with a password.
    User {
        name: Arc<str>,
        address: SocketAddr,
    },
}

impl Sender {
    /// Whether it is a program that reaches a device over the network.
    pub fn is_on_network(&self) -> bool {
        matches!(self, Self::Address(_) | Self::User { .. })
    }
}

impl From<SocketAddr> for Sender {
    fn from(address: SocketAddr) -> Self {
        Self::Address(address)
    }
}

impl fmt::Display for Sender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::You => f.write_str("You"),
            Self::Bms => f.write_str("BMS"),
            Self::Device => f.write_str("The device itself"),
            Self::Address(address) => address.fmt(f),
            Self::User { name, address } => write!(f, "{name} ({address})"),
        }
    }
}

/// What kind of change it was.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Change {
    /// A write. An actuator in Hand or under protection does not follow it yet, and nothing
    /// does while there is one with a stronger priority.
    Write,
    /// What was written at one priority was taken back there. The new value is what weaker ones
    /// ask for.
    Release,
    /// A physical part was changed.
    Physical,
    /// An actuator was put in Hand, or got another value there. Or the outdoor
    /// temperature was set by hand, in place of the real weather.
    Hand,
    /// An actuator was put back in Auto. Or the outdoor temperature follows the real
    /// weather again.
    Auto,
    /// The protection took over an actuator, or gave it another value.
    Protection,
    /// The protection let go of an actuator.
    ProtectionEnded,
}

/// A change that was made to a point.
#[derive(Debug)]
pub struct Changed {
    pub change: Change,
    pub old: Value,
    pub new: Value,
}

impl Changed {
    pub fn new(change: Change, old: Value, new: Value) -> Self {
        Self { change, old, new }
    }
}

impl Activity {
    pub(super) fn new(at: Moment, who: Sender, point: PointId, changed: Changed) -> Self {
        let Changed { change, old, new } = changed;
        Self {
            at,
            who,
            what: What::Point {
                point,
                change,
                old,
                new,
            },
            priority: None,
            is_undo: false,
        }
    }
}
