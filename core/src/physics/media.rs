//! Air and water, and the heat they carry.
//!
//! Every part of the building must use the same numbers, or heat goes missing
//! where air or water passes from one part to the next.

/// kg/m³, the same at all temperatures. 150 l/s is then 0.18 kg/s.
pub const AIR_DENSITY: f64 = 1.2;
/// J/(kg·K).
pub const AIR_HEAT_CAPACITY: f64 = 1006.0;
/// kg/m³, the same at all temperatures.
pub const WATER_DENSITY: f64 = 995.6;
/// J/(kg·K).
pub const WATER_HEAT_CAPACITY: f64 = 4184.0;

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
