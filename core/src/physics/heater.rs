//! An electric heater in a room.
//!
//! All its electricity becomes heat in the room in the same step. The heat that its
//! own metal holds is left out: it is far less than what the air and the walls hold.
//! How the heat is shared between the air and the surfaces is up to the room.

use super::balance::{HeatReport, Side};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElectricHeater {
    /// What it gives when it is fully on, in W.
    full_power: f64,
    /// The share of that which it gives now.
    level: f64,
}

impl ElectricHeater {
    /// A heater of `full_power` W that is off.
    pub fn new(full_power: f64) -> Self {
        Self {
            full_power,
            level: 0.0,
        }
    }

    /// Sets the share of its full power that it gives, from 0 to 1.
    pub fn set_level(&mut self, level: f64) {
        self.level = level.clamp(0.0, 1.0);
    }

    /// The electricity that it uses, which is also the heat that it gives, in W.
    pub fn power(&self) -> f64 {
        self.full_power * self.level
    }

    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, 0.0)
            .heat_in(Side::Outside, self.power())
            .heat_out(Side::Part, self.power())
    }
}
