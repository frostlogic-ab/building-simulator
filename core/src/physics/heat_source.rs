//! Heating water from outside the building, with a fixed pressure difference between
//! supply and return. Its temperature is fixed, or follows the weather.

use std::fmt;

use super::balance::{HeatReport, Side};
use super::media::Water;
use super::network::Loss;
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
    /// How much less pressure it gives for each kg/s, in Pa. It is next to nothing,
    /// but a network needs a curve that falls.
    const SLOPE: f64 = 1.0;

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
        self.send_flow(path.flow(self.pressure))
    }

    /// Sends this much water, in kg/s.
    pub(super) fn send_flow(&mut self, flow: f64) -> Water {
        self.sent = Water {
            flow,
            temperature: self.supply_temperature,
        };
        self.sent
    }

    /// As a branch from the return to the supply.
    pub(super) fn loss(&self, flow: f64) -> Loss {
        Loss {
            pressure: Self::SLOPE * flow - self.pressure,
            slope: Self::SLOPE,
        }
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

/// How warm the supply of a district heating network is in each weather, all in °C.
///
/// It is hottest when it is coldest outdoors, and falls in a straight line until the
/// break point. In milder weather it stays the same, because hot tap water needs it.
///
/// Not included: the hours that the water takes from the plant to the building. The
/// supply follows the outdoor temperature at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupplyCurve {
    pub highest: f64,
    /// The supply is at its highest here, and when it is colder.
    pub coldest_outdoor: f64,
    pub lowest: f64,
    /// The break point. The supply is at its lowest here, and when it is milder.
    pub mildest_outdoor: f64,
}

/// The curve does not fall from cold to mild weather.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleCurve;

impl fmt::Display for ImpossibleCurve {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the supply must be hottest in the coldest weather")
    }
}

impl std::error::Error for ImpossibleCurve {}

impl SupplyCurve {
    /// # Errors
    /// If the supply would not fall when it gets milder.
    pub fn check(&self) -> Result<(), ImpossibleCurve> {
        let falls = self.coldest_outdoor < self.mildest_outdoor && self.lowest <= self.highest;
        falls.then_some(()).ok_or(ImpossibleCurve)
    }

    /// The supply when it is `outdoor` °C outdoors.
    pub fn at(&self, outdoor: f64) -> f64 {
        let way = self.mildest_outdoor - self.coldest_outdoor;
        let share = ((outdoor - self.coldest_outdoor) / way).clamp(0.0, 1.0);
        self.highest + share * (self.lowest - self.highest)
    }
}
