//! Finds the least pressure in the ducts that still gives every room its air.
//!
//! The unit holds the pressure with its fans, and each damper takes what its room needs. When
//! no damper is wide open, all of them stand in the way of the air more than they have to, and
//! the fans work for nothing. The BMS then asks for a little less pressure, and again, until
//! one damper is nearly open. When one is wide open, its room may get too little, and the BMS
//! asks for a little more.

use std::time::{Duration, SystemTime};

use crate::config::PointId;

/// Which points the BMS needs for this, and how it moves the pressure.
#[derive(Clone, Debug, PartialEq)]
pub struct DuctPressureSettings {
    /// Of the unit, in Pa.
    pub setpoint: PointId,
    pub dampers: Vec<RoomDamper>,
    pub steps: Steps,
}

/// The damper of a room.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomDamper {
    /// How far open it is, in %.
    pub position: PointId,
    /// Tells it whether people are expected in the room.
    pub in_use: PointId,
}

/// How the pressure is moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    /// The least and the most pressure, in Pa.
    pub min: f64,
    pub max: f64,
    /// From one setpoint to the next, in Pa.
    pub step: f64,
    /// When the damper that is most open is further open than this, there is more pressure.
    pub more_above: f64,
    /// When it is less open than this, there is less.
    pub less_below: f64,
    /// From one step to the next. The dampers must have time to answer.
    pub interval: Duration,
}

/// Finds the setpoint for the pressure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DuctPressure {
    /// When it was last looked at. `None` while the unit is stopped.
    looked: Option<SystemTime>,
}

impl DuctPressure {
    /// The new setpoint, or `None` when it stays as it is. `open` is how far the damper that is
    /// most open is, and `current` the setpoint that the unit has.
    pub fn adjust(
        &mut self,
        now: SystemTime,
        open: f64,
        current: f64,
        steps: &Steps,
    ) -> Option<f64> {
        let Some(looked) = self.looked else {
            // The dampers have only begun to move.
            self.looked = Some(now);
            return None;
        };
        // The clock may have been set back.
        let since = now.duration_since(looked).ok();
        if since.is_some_and(|it| it < steps.interval) {
            return None;
        }
        self.looked = Some(now);
        let wanted = if open > steps.more_above {
            current + steps.step
        } else if open < steps.less_below {
            current - steps.step
        } else {
            current
        };
        let wanted = wanted.clamp(steps.min, steps.max);
        (wanted != current).then_some(wanted)
    }

    /// The unit is stopped, and its dampers with it.
    pub fn stopped(&mut self) {
        self.looked = None;
    }
}
