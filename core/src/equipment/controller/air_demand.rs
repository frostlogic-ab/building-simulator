use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Decides how much air a room needs.
///
/// While the room is in use, that is at least so much for each person that it is made for and
/// for each m² of its floor. More CO₂ or a warmer room asks for more, in a straight line up to
/// the largest flow. The one that asks for most decides. A room that is not in use gets none:
/// its unit may stand still then.
pub struct AirDemand {
    in_use: Option<Id>,
    co2: Id,
    co2_setpoint: Id,
    temperature: Id,
    cooling_setpoint: Id,
    supply_air: Id,
    flow_setpoint: Id,
    /// Flows in l/s.
    smallest: f64,
    largest: f64,
    /// How far above its setpoint each one asks for the largest flow, in ppm and in K.
    co2_band: f64,
    temperature_band: f64,
}

impl AirDemand {
    pub fn new(function: &Function) -> Self {
        let for_people = function.value("people") * function.value("flow-per-person");
        let for_the_floor = function.value("floor-area") * function.value("flow-per-area");
        let largest = function.value("largest-flow");
        Self {
            in_use: function.read_if_any("in-use"),
            co2: function.read("co2"),
            co2_setpoint: function.read("co2-setpoint"),
            temperature: function.read("temperature"),
            cooling_setpoint: function.read("cooling-setpoint"),
            supply_air: function.read("supply-air"),
            flow_setpoint: function.write("flow-setpoint"),
            smallest: (for_people + for_the_floor).min(largest),
            largest,
            co2_band: function.value("co2-band"),
            temperature_band: function.value("temperature-band"),
        }
    }
}

// It follows from what is measured now.
keep!(AirDemand:);

impl Logic for AirDemand {
    fn restart(&mut self) {}

    fn run(&mut self, unit: &mut Unit) {
        if self.in_use.as_ref().is_some_and(|it| !unit.is_on(it)) {
            unit.report_number(&self.flow_setpoint, 0.0);
            return;
        }
        let by_co2 = (unit.number(&self.co2) - unit.number(&self.co2_setpoint)) / self.co2_band;
        let temperature = unit.number(&self.temperature);
        // Air that is warmer than the room does not cool it.
        let by_temperature = if unit.number(&self.supply_air) < temperature {
            (temperature - unit.number(&self.cooling_setpoint)) / self.temperature_band
        } else {
            0.0
        };
        let share = by_co2.max(by_temperature).clamp(0.0, 1.0);
        let flow = self.smallest + share * (self.largest - self.smallest);
        unit.report_number(&self.flow_setpoint, flow);
    }
}
