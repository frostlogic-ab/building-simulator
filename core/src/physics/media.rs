//! Air and water, and the heat they carry.
//!
//! Every part of the building must use the same numbers, or heat goes missing
//! where air or water passes from one part to the next.

use crate::model::moment::stored;

/// kg/m³, the same at all temperatures. 150 l/s is then 0.18 kg/s.
pub const AIR_DENSITY: f64 = 1.2;
/// J/(kg·K).
pub const AIR_HEAT_CAPACITY: f64 = 1006.0;
/// kg/m³, the same at all temperatures.
pub const WATER_DENSITY: f64 = 995.6;
/// J/(kg·K).
pub const WATER_HEAT_CAPACITY: f64 = 4184.0;

/// How much more room water takes at `temperature` than at 20 °C, as a share. The
/// rest of the program leaves this out: only an expansion vessel feels it.
///
/// With the density of water from McCutcheon, Martin and Barnwell (1993), for 0 to
/// 100 °C.
pub fn water_expansion(temperature: f64) -> f64 {
    let density =
        |t: f64| 1.0 - (t + 288.9414) * (t - 3.9863).powi(2) / (508_929.2 * (t + 68.12963));
    density(20.0) / density(temperature.clamp(0.0, 150.0)) - 1.0
}

/// Air on its way from one part to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Air {
    /// kg/s, never below zero.
    pub flow: f64,
    /// °C.
    pub temperature: f64,
}

/// Water on its way from one part to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Water {
    /// kg/s, never below zero.
    pub flow: f64,
    /// °C.
    pub temperature: f64,
}

impl Air {
    /// The heat that it takes to warm this flow by one degree, in W/K.
    pub fn capacity_flow(self) -> f64 {
        self.flow * AIR_HEAT_CAPACITY
    }

    /// The heat that it carries, counted from 0 °C, in W.
    pub fn heat(self) -> f64 {
        self.capacity_flow() * self.temperature
    }
}

stored!(Water: flow, temperature);

impl Water {
    /// The heat that it takes to warm this flow by one degree, in W/K.
    pub fn capacity_flow(self) -> f64 {
        self.flow * WATER_HEAT_CAPACITY
    }

    /// The heat that it carries, counted from 0 °C, in W.
    pub fn heat(self) -> f64 {
        self.capacity_flow() * self.temperature
    }
}
