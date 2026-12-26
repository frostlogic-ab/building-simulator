//! Where water comes into the building from the street, and where it leaves through taps.
//!
//! Each of them has one end in the open air, where the pressure is always zero. The water
//! network counts all pressures from there, as if everything stood at the height of the
//! street: a tap ten metres up has about 1 bar less than this in reality.

use super::super::network::Loss;
use super::super::network::losses::{WATER, above_zero};
use crate::physics::balance::{HeatReport, Side};
use crate::physics::media::{WATER_HEAT_CAPACITY, Water};

/// The water main in the street. It always has the same pressure and temperature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterMain {
    /// °C.
    pub(super) temperature: f64,
    /// In Pa above the air.
    pressure: f64,
    /// What came in during the last step, in W counted from 0 °C.
    brought: f64,
}

impl WaterMain {
    /// How much less pressure it gives for each kg/s, in Pa. It is next to nothing, but a
    /// network needs a curve that falls. The pipe from the street takes the rest.
    const SLOPE: f64 = 1.0;

    /// `temperature` is in °C, and `pressure` in Pa above the air.
    pub fn new(temperature: f64, pressure: f64) -> Self {
        Self {
            temperature,
            pressure,
            brought: 0.0,
        }
    }

    /// As a branch from the open air to the building.
    pub(super) fn loss(&self, flow: f64) -> Loss {
        Loss {
            pressure: Self::SLOPE * flow - self.pressure,
            slope: Self::SLOPE,
        }
    }

    /// Lets `flow` pass for one step, in kg/s into the building.
    pub(super) fn pass(&mut self, flow: f64, temperature: f64) {
        self.brought = flow * WATER_HEAT_CAPACITY * temperature;
    }

    pub fn heat_report(&self, name: impl Into<String>) -> HeatReport {
        HeatReport::new(name, 0.0)
            .heat_in(Side::Outside, self.brought)
            .heat_out(Side::Part, self.brought)
    }
}

/// Where water runs out of the building: one side, cold or hot, of a number of taps that
/// are the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outlet {
    /// Through one of them, in Pa for each (kg/s)².
    resistance: f64,
    /// How many of them run now.
    running: f64,
    /// What ran out in the last step.
    poured: Water,
}

impl Outlet {
    /// Shut taps, through each of which `flow` in kg/s runs at `pressure` in Pa when it is
    /// open.
    ///
    /// # Panics
    /// If one of them is not above zero.
    pub fn new(flow: f64, pressure: f64) -> Self {
        Self {
            resistance: above_zero(pressure) / above_zero(flow).powi(2),
            running: 0.0,
            poured: Water::default(),
        }
    }

    /// Opens this many of the taps, and shuts the others.
    pub fn set_running(&mut self, running: usize) {
        self.running = running as f64;
    }

    /// What ran out in the last step.
    pub fn poured(&self) -> Water {
        self.poured
    }

    pub(super) fn is_shut(&self) -> bool {
        self.running == 0.0
    }

    /// As a branch from the pipe to the open air.
    pub(super) fn loss(&self, flow: f64) -> Loss {
        WATER.square_loss(self.resistance / self.running.powi(2), flow)
    }

    /// Lets `flow` run out for one step, in kg/s.
    pub(super) fn pour(&mut self, flow: f64, temperature: f64) {
        self.poured = Water { flow, temperature };
    }

    pub fn heat_report(&self, name: impl Into<String>) -> HeatReport {
        let heat = self.poured.flow * WATER_HEAT_CAPACITY * self.poured.temperature;
        HeatReport::new(name, 0.0)
            .heat_in(Side::Part, heat)
            .heat_out(Side::Outside, heat)
    }
}
