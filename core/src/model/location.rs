use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a building stands, for the way of the sun over it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
pub struct Location {
    /// North of the equator. Below zero in the south.
    #[garde(range(min = -90.0, max = 90.0))]
    pub latitude_deg: f64,
    /// East of Greenwich. Below zero in the west.
    #[garde(range(min = -180.0, max = 180.0))]
    pub longitude_deg: f64,
    /// How far the clocks of the building are ahead of UTC, without summer time.
    #[garde(range(min = -12.0, max = 14.0))]
    pub utc_offset_h: f64,
    /// Where the values come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}
