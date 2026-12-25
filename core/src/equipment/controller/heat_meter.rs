use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;
use crate::physics::media::{WATER_DENSITY, WATER_HEAT_CAPACITY};

/// The heat that a litre of water gives for each degree it cools, in kJ/K.
const HEAT_OF_A_LITRE: f64 = WATER_DENSITY / 1000.0 * WATER_HEAT_CAPACITY / 1000.0;

/// The kJ in a MWh.
const MEGAWATT_HOUR: f64 = 3.6e6;

/// Measures heat as a real meter does: from a flow and two temperatures. What it
/// shows is as wrong as its sensors are.
pub struct HeatMeter {
    flow: Id,
    supply: Id,
    returned: Id,
    heat: Id,
    energy: Id,
    least_flow: f64,
    /// Counted so far, in MWh.
    counted: f64,
}

impl HeatMeter {
    pub fn new(function: &Function) -> Self {
        Self {
            flow: function.read("flow"),
            supply: function.read("supply"),
            returned: function.read("return"),
            heat: function.write("heat"),
            energy: function.write("energy"),
            least_flow: function.value("least-flow"),
            counted: 0.0,
        }
    }
}

keep!(HeatMeter: counted);

impl Logic for HeatMeter {
    fn restart(&mut self) {
        // What it has counted is stored.
    }

    fn run(&mut self, unit: &mut Unit) {
        let flow = unit.number(&self.flow);
        let difference = unit.number(&self.supply) - unit.number(&self.returned);
        // It counts only heat that comes in.
        let heat = if flow >= self.least_flow && difference > 0.0 {
            flow * HEAT_OF_A_LITRE * difference
        } else {
            0.0
        };
        self.counted += heat * unit.interval / MEGAWATT_HOUR;
        // Like any counter, it starts again when it is full.
        self.counted %= unit.largest(&self.energy);
        unit.report_number(&self.heat, heat);
        unit.report_number(&self.energy, self.counted);
    }
}
