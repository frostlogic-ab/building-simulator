//! Adjusts the temperature of the supply air to hold the temperature of a room.
//!
//! The unit has a controller of its own that holds the supply air at its setpoint.
//! This one stands above it, and only moves that setpoint: more when the room is
//! further from what it should be, and on and on while it is not there yet (a PI
//! controller).

use std::time::SystemTime;

use crate::config::Limits;

/// Finds the setpoint for the supply air.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SupplyAir {
    /// The supply air that would hold the room now that it is at its setpoint, in
    /// °C. `None` until it is known.
    level: Option<f64>,
    /// When it was last adjusted. `None` while the unit is stopped or the room is
    /// not known.
    adjusted: Option<SystemTime>,
}

impl SupplyAir {
    /// The new setpoint for the supply air, or `None` when it is too early for one.
    /// `missing` is how much too cold the room is, in K. `current` is the setpoint
    /// that the unit has.
    pub fn adjust(
        &mut self,
        now: SystemTime,
        missing: f64,
        current: f64,
        limits: &Limits,
    ) -> Option<f64> {
        // The clock may have been set back.
        let since = self.adjusted.and_then(|it| now.duration_since(it).ok());
        if since.is_some_and(|it| it < limits.interval) {
            return None;
        }
        self.adjusted = Some(now);

        let share = limits.gain * missing;
        // A BMS that starts while the unit runs goes on from what the unit does.
        let mut level = self.level.unwrap_or(current - share);
        // When the supply air is at a limit already, more would only have to be taken
        // back later, and the room would get too warm or too cold by then.
        let can_more = level + share < limits.max;
        let can_less = level + share > limits.min;
        if (missing > 0.0 && can_more) || (missing < 0.0 && can_less) {
            let since = since.unwrap_or_default().as_secs_f64();
            level += share * since / limits.integral_time.as_secs_f64();
        }
        let level = level.clamp(limits.min, limits.max);
        self.level = Some(level);
        Some((level + share).clamp(limits.min, limits.max))
    }

    /// The unit is stopped. It starts again from what held the room before that, or
    /// from `current`, the setpoint that it has.
    pub fn stopped(&mut self, current: Option<f64>) {
        self.level = self.level.or(current);
        self.adjusted = None;
    }

    /// Nobody knows how warm the room is. The time until that is known again does
    /// not count.
    pub fn blind(&mut self) {
        self.adjusted = None;
    }
}
