//! Sets the heating water by the outdoor temperature.
//!
//! The curve says how warm the water to the radiators has to be at some outdoor
//! temperatures, with straight lines between them. A person can shift the whole curve
//! when the building stays too cold or gets too warm.
//!
//! The outdoor temperature comes from a weather station on the network. While that is
//! silent, the last value counts, because the weather changes slowly and a building
//! without heating water does not. The alarm list says that the station is silent.

use std::time::{Duration, SystemTime};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{decide, number};
use crate::config::HeatingCurveSettings;
use crate::points::{Points, Value};

/// How warm the water has to be at one outdoor temperature.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CurvePoint {
    pub outdoor_c: f64,
    pub supply_c: f64,
}

/// The temperature of the heating water for each outdoor temperature.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    /// At least one, from the coldest outdoor temperature to the mildest. Beyond the
    /// first and the last, the water stays as warm as there.
    pub points: Vec<CurvePoint>,
    /// How much warmer the water is than the points say, in K.
    pub shift: f64,
    /// The coldest and the warmest water, in °C, whatever the shift.
    pub min: f64,
    pub max: f64,
}

/// Follows the curve.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeatingCurve {
    /// Where on the curve the BMS is. `None` until the weather station has answered.
    place: Option<CurvePoint>,
    /// When it was last adjusted, and to which curve.
    adjusted: Option<(SystemTime, Curve)>,
}

impl Curve {
    /// How warm the water has to be, in °C.
    pub fn supply_at(&self, outdoor: f64) -> f64 {
        let after = self.points.partition_point(|it| it.outdoor_c < outdoor);
        let supply = match (after.checked_sub(1), self.points.get(after)) {
            (Some(before), Some(after)) => {
                let before = self.points[before];
                let share = (outdoor - before.outdoor_c) / (after.outdoor_c - before.outdoor_c);
                before.supply_c + share * (after.supply_c - before.supply_c)
            }
            (None, Some(first)) => first.supply_c,
            (Some(last), None) => self.points[last].supply_c,
            (None, None) => self.min,
        };
        (supply + self.shift).clamp(self.min, self.max)
    }

    /// The corners of the curve as it counts, with its shift and within its limits.
    pub fn line(&self) -> Vec<CurvePoint> {
        let mut outdoors: Vec<_> = self.points.iter().map(|it| it.outdoor_c).collect();
        for pair in self.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            for limit in [self.min, self.max] {
                let share = (limit - self.shift - a.supply_c) / (b.supply_c - a.supply_c);
                // It is no number when the water is as warm at both.
                if share > 0.0 && share < 1.0 {
                    outdoors.push(a.outdoor_c + share * (b.outdoor_c - a.outdoor_c));
                }
            }
        }
        outdoors.sort_by(f64::total_cmp);
        let corners = outdoors.into_iter().map(|outdoor_c| CurvePoint {
            outdoor_c,
            supply_c: self.supply_at(outdoor_c),
        });
        corners.collect()
    }
}

impl HeatingCurve {
    /// Where on the curve the BMS is. It stays there while the weather station is
    /// silent.
    pub fn place(&self) -> Option<CurvePoint> {
        self.place
    }

    /// Decides how warm the water has to be: once in each interval, and at once when a
    /// person has changed the curve.
    pub fn run(&mut self, settings: &HeatingCurveSettings, now: SystemTime, points: &mut Points) {
        if !self.is_due(settings, now) {
            return;
        }
        let last = self.place.map(|it| it.outdoor_c);
        let Some(outdoor_c) = number(points, &settings.outdoor_temperature).or(last) else {
            // The substation keeps the setpoint that it has.
            return;
        };
        let supply_c = settings.curve.supply_at(outdoor_c);
        self.place = Some(CurvePoint {
            outdoor_c,
            supply_c,
        });
        self.adjusted = Some((now, settings.curve.clone()));
        decide(points, &settings.supply_setpoint, Value::Number(supply_c));
    }

    fn is_due(&self, settings: &HeatingCurveSettings, now: SystemTime) -> bool {
        let Some((adjusted, curve)) = &self.adjusted else {
            return true;
        };
        // The clock may have been set back.
        let since = now.duration_since(*adjusted).unwrap_or(Duration::MAX);
        since >= settings.interval || *curve != settings.curve
    }
}
