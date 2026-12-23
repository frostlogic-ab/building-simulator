//! Heating water from outside the building, at a fixed temperature and with a
//! fixed pressure difference between supply and return.

use super::balance::{HeatReport, Side};
use super::media::Water;
use super::valve::FlowCoefficient;

/// District heating, for example.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatSource {
    /// °C.
    pub supply_temperature: f64,
    /// Between supply and return, in Pa.
    pub pressure: f64,
    /// What it sent out and got back in the last step.
    sent: Water,
    returned: Water,
}

impl HeatSource {
    pub fn new(supply_temperature: f64, pressure: f64) -> Self {
        Self {
            supply_temperature,
            pressure,
            sent: Water::default(),
            returned: Water::default(),
        }
    }

    /// The water that it sends through `path`: everything from supply to return.
    pub fn send(&mut self, path: FlowCoefficient) -> Water {
        self.sent = Water {
            flow: path.flow(self.pressure),
            temperature: self.supply_temperature,
        };
        self.sent
    }

    /// Takes the same water back, later in the same step.
    pub fn take_back(&mut self, returned: Water) {
        self.returned = returned;
    }

    /// The heat that it gave in the last step, in W.
    pub fn power(&self) -> f64 {
        self.sent.heat() - self.returned.heat()
    }

    /// It holds no heat itself. What it gives comes from outside the building.
    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, 0.0)
            .heat_in(Side::Outside, self.power())
            .heat_out(Side::Part, self.sent.heat())
            .heat_in(Side::Part, self.returned.heat())
    }
}
