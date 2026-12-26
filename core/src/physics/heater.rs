//! An electric heater in a room.
//!
//! All its electricity becomes heat in the room in the same step. The heat that its
//! own metal holds is left out: it is far less than what the air and the walls hold.
//! How the heat is shared between the air and the surfaces is up to the room.

use super::balance::{HeatReport, Side};
use super::powered::PoweredBy;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElectricHeater {
    /// What it gives when it is fully on, in W.
    full_power: f64,
    /// The share of that which it gives now.
    level: f64,
    powered_by: PoweredBy,
}

impl ElectricHeater {
    /// A heater of `full_power` W that is off.
    pub fn new(full_power: f64) -> Self {
        Self {
            full_power,
            level: 0.0,
            powered_by: PoweredBy::default(),
        }
    }

    /// Sets the share of its full power that it gives, from 0 to 1.
    pub fn set_level(&mut self, level: f64) {
        self.level = level.clamp(0.0, 1.0);
    }

    /// Without power it gives no heat, whatever its level is.
    pub fn set_powered_by(&mut self, powered_by: PoweredBy) {
        self.powered_by = powered_by;
    }

    /// The electricity that it uses, which is also the heat that it gives, in W.
    pub fn power(&self) -> f64 {
        if self.powered_by.is_on() {
            self.full_power * self.level
        } else {
            0.0
        }
    }

    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, 0.0)
            .electricity_in(self.powered_by.side(), self.power())
            .heat_out(Side::Part, self.power())
    }
}
