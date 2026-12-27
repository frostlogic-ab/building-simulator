//! Sets how cold the water for the cooling is.
//!
//! It is as cold as the settings say, unless the air in the rooms is so damp that water would
//! settle on the chilled beams. The water is then warmer than the highest dew point of the
//! rooms. The beams cool less with it, but without it they would have to shut their valves.

use crate::config::ColdWaterSettings;

/// The water gets warmer or colder in steps of this, in K, so that the chiller has some rest.
const STEP: f64 = 0.5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColdWater {
    /// What it decided last, in °C.
    decided: Option<f64>,
}

impl ColdWater {
    /// How cold the water has to be with these dew points, in °C. One that nobody knows is not
    /// among them. Without any, it stays as it was.
    pub fn adjust(
        &mut self,
        dew_points: impl Iterator<Item = f64>,
        settings: &ColdWaterSettings,
    ) -> f64 {
        let ColdWaterSettings { cold, warmest, .. } = *settings;
        let highest = dew_points.max_by(f64::total_cmp);
        let Some(highest) = highest else {
            let last = self.decided.unwrap_or(cold);
            return last.clamp(cold, warmest);
        };
        let least = highest + settings.above_dew_point;
        let wanted = cold + (((least - cold) / STEP).ceil() * STEP).max(0.0);
        // It gets warmer at once, and colder only when it would stay so.
        let decided = match self.decided {
            Some(last) if wanted < last && least > last - 1.5 * STEP => last,
            _ => wanted,
        };
        let decided = decided.clamp(cold, warmest);
        self.decided = Some(decided);
        decided
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PointId;

    fn settings() -> ColdWaterSettings {
        ColdWaterSettings {
            setpoint: PointId {
                device: "chiller".to_owned(),
                point: "setpoint".to_owned(),
            },
            cold: 14.5,
            dew_points: vec![],
            above_dew_point: 1.0,
            warmest: 18.0,
            tell: vec![],
        }
    }

    #[test]
    fn damp_air_makes_the_water_warmer() {
        let settings = settings();
        let mut water = ColdWater::default();
        let mut at = |dew_points: &[f64]| water.adjust(dew_points.iter().copied(), &settings);
        assert_eq!(at(&[9.0, 12.0]), 14.5);
        assert_eq!(at(&[9.0, 14.2]), 15.5);
        // A little drier is not yet a reason to make it colder.
        assert_eq!(at(&[13.9]), 15.5);
        assert_eq!(at(&[13.7]), 15.0);
        // Nobody knows how damp the rooms are.
        assert_eq!(at(&[]), 15.0);
        assert_eq!(at(&[21.0]), 18.0);
        assert_eq!(at(&[9.0]), 14.5);
    }
}
