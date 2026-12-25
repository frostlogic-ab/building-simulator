use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Turns a heater on and off to hold a temperature.
pub struct Thermostat {
    measured: Id,
    setpoint: Id,
    only_when: Option<Id>,
    heater: Id,
    band: f64,
    is_heating: bool,
}

impl Thermostat {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            only_when: function.read_if_any("only-when"),
            heater: function.write("heater"),
            band: function.value("band"),
            is_heating: false,
        }
    }
}

keep!(Thermostat: is_heating);

impl Logic for Thermostat {
    fn restart(&mut self) {
        self.is_heating = false;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let missing = unit.number(&self.setpoint) - unit.number(&self.measured);
        // Between the two limits it goes on with what it does.
        self.is_heating = is_active && missing > 0.0 && (self.is_heating || missing > self.band);
        let percent = if self.is_heating { 100.0 } else { 0.0 };
        unit.command(&self.heater, percent);
    }
}
