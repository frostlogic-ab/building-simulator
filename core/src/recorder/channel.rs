use std::fmt;
use std::str::FromStr;

use crate::model::values::Value;
use crate::points::{PointId, Values};

/// One value to record. It reads `ahu-1/heating-valve:measured`, or without a
/// version `ahu-1/heating-valve`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Channel {
    pub point: PointId,
    /// `None` for the truest version that the point has: true, else measured,
    /// else commanded.
    pub version: Option<Version>,
}

/// One of the versions of a value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Version {
    Commanded,
    True,
    Measured,
}

impl Version {
    /// `None` when the point has no such version.
    pub(super) fn of(self, values: &Values) -> Option<Value> {
        match self {
            Self::Commanded => values.commanded,
            Self::True => values.true_value,
            Self::Measured => values.measured,
        }
    }

    pub(super) fn truest(values: &Values) -> Self {
        if values.true_value.is_some() {
            Self::True
        } else if values.measured.is_some() {
            Self::Measured
        } else {
            Self::Commanded
        }
    }
}

impl From<PointId> for Channel {
    fn from(point: PointId) -> Self {
        Self {
            point,
            version: None,
        }
    }
}

impl FromStr for Channel {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let Some((point, version)) = text.split_once(':') else {
            return Ok(text.parse::<PointId>()?.into());
        };
        let version = match version {
            "commanded" => Version::Commanded,
            "true" => Version::True,
            "measured" => Version::Measured,
            _ => {
                return Err(format!(
                    "\"{version}\" is not a version of a value: use commanded, true or measured"
                ));
            }
        };
        Ok(Self {
            point: point.parse()?,
            version: Some(version),
        })
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.point.fmt(f)?;
        match self.version {
            Some(version) => write!(f, ":{version}"),
            None => Ok(()),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Commanded => "commanded",
            Self::True => "true",
            Self::Measured => "measured",
        })
    }
}
