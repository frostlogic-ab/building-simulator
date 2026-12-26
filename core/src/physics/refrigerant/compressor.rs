//! A compressor that is driven by an electric motor.
//!
//! In each turn, a little compressed gas stays behind in the cylinder. It expands again
//! before new gas can enter, so the compressor draws less the more it has to raise the
//! pressure. The electricity is that of an ideal compression divided by the efficiency,
//! and all of it goes into the refrigerant, as in a hermetic compressor.
//!
//! Gas cannot flow back through it. Not included: gas that flows through a compressor
//! that stands still while its inlet has the higher pressure, and an efficiency that
//! changes with the speed and the pressures.

use super::table::{Refrigerant, State};
use crate::physics::powered::PoweredBy;

/// What a compressor is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompressorSize {
    /// The volume that its pistons move at full speed, in m³/s.
    pub displacement: f64,
    /// The share of that which stays behind, from 0 to 1.
    pub clearance: f64,
    /// From electricity to an ideal compression without heat, from 0 to 1.
    pub efficiency: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compressor {
    size: CompressorSize,
    /// The share of full speed.
    speed: f64,
    powered_by: PoweredBy,
}

/// What it does with the refrigerant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pumped {
    /// kg/s.
    pub flow: f64,
    /// The electricity for each kg, in J/kg.
    pub work: f64,
}

/// A real compressor stops by itself, breaks or lets gas out through a safety valve long
/// before the end of the table. Here it draws less and less near the end, so that no
/// building can take the refrigerant out of the table. These say how near: as a share of
/// the pressure there, and in J/kg.
const NEAR_LOWEST_PRESSURE: f64 = 0.5;
const NEAR_HIGHEST_PRESSURE: f64 = 0.05;
const NEAR_HOTTEST: f64 = 30_000.0;

impl Compressor {
    /// It stands still.
    pub fn new(size: CompressorSize) -> Self {
        Self {
            size,
            speed: 0.0,
            powered_by: PoweredBy::default(),
        }
    }

    /// Sets the share of full speed, from 0 to 1.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.0, 1.0);
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Without power it stands still at once, whatever its speed is: the gas that it
    /// compresses brakes it within a turn or two.
    pub fn set_powered_by(&mut self, powered_by: PoweredBy) {
        self.powered_by = powered_by;
    }

    pub fn powered_by(&self) -> PoweredBy {
        self.powered_by
    }

    /// What it does with gas of the state `inlet`, when it has to raise the pressure to
    /// `outlet` in Pa.
    pub fn pump(&self, refrigerant: &Refrigerant, inlet: &State, outlet: f64) -> Pumped {
        if self.speed == 0.0 || !self.powered_by.is_on() {
            return Pumped::default();
        }
        let ideal = refrigerant.compressed(inlet, outlet.max(inlet.pressure));
        let work = (ideal.enthalpy - inlet.enthalpy).max(0.0) / self.size.efficiency;
        let expands = inlet.volume / ideal.volume;
        let filled = 1.0 - self.size.clearance * (expands - 1.0);

        let (lowest, highest) = refrigerant.pressures();
        let (_, hottest) = refrigerant.enthalpies(outlet);
        let is_possible = [
            (inlet.pressure / lowest - 1.0) / NEAR_LOWEST_PRESSURE,
            (1.0 - outlet / highest) / NEAR_HIGHEST_PRESSURE - 1.0,
            (hottest - inlet.enthalpy - work) / NEAR_HOTTEST,
        ];
        let is_possible = is_possible.into_iter().fold(1.0, f64::min);
        let volume = self.size.displacement * self.speed * filled.max(0.0) * is_possible.max(0.0);
        Pumped {
            flow: volume / inlet.volume,
            work,
        }
    }
}
