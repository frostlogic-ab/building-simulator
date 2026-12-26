use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// The seconds in a minute, for a flow in l/min.
const MINUTE: f64 = 60.0;

/// The litres in a m³.
const CUBIC_METRE: f64 = 1000.0;

/// Counts the water that passes, from a flow that a sensor measures. What it shows is as
/// wrong as that sensor is.
pub struct WaterMeter {
    measured: Id,
    flow: Id,
    volume: Id,
    least_flow: f64,
    /// Counted so far, in m³.
    counted: f64,
}

impl WaterMeter {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            flow: function.write("flow"),
            volume: function.write("volume"),
            least_flow: function.value("least-flow"),
            counted: 0.0,
        }
    }
}

keep!(WaterMeter: counted);

impl Logic for WaterMeter {
    fn restart(&mut self) {
        // What it has counted is stored.
    }

    fn run(&mut self, unit: &mut Unit) {
        let measured = unit.number(&self.measured);
        let flow = if measured >= self.least_flow {
            measured
        } else {
            0.0
        };
        self.counted += flow * unit.interval / CUBIC_METRE;
        // Like any counter, it starts again when it is full.
        self.counted %= unit.largest(&self.volume);
        unit.report_number(&self.flow, flow * MINUTE);
        unit.report_number(&self.volume, self.counted);
    }
}
