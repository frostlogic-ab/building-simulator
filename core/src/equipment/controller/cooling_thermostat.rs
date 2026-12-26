use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Turns the cooling of a room on and off to hold a temperature, and runs the fan of its
/// evaporator.
pub struct CoolingThermostat {
    measured: Id,
    setpoint: Id,
    coil: Id,
    only_when: Option<Id>,
    blocked_by: Option<Id>,
    cooling: Id,
    fan: Id,
    band: f64,
    colder_by: f64,
    longest_wait: f64,
    is_cooling: bool,
    /// The seconds that the fan has waited for the coil to get cold. `None` when it need not.
    waits: Option<f64>,
}

impl CoolingThermostat {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            coil: function.read("coil"),
            only_when: function.read_if_any("only-when"),
            blocked_by: function.read_if_any("blocked-by"),
            cooling: function.write("cooling"),
            fan: function.write("fan"),
            band: function.value("band"),
            colder_by: function.value("colder-by"),
            longest_wait: function.value("longest-wait"),
            is_cooling: false,
            waits: None,
        }
    }

    fn follow(&mut self, unit: &Unit) {
        let measured = unit.number(&self.measured);
        let too_warm = measured - unit.number(&self.setpoint);
        // Between the two limits it goes on with what it does.
        self.is_cooling = too_warm > 0.0 && (self.is_cooling || too_warm > self.band);
        if let Some(waited) = &mut self.waits {
            // The room does not feel that the coil is warm, so it must be cooled anyway.
            self.is_cooling = true;
            *waited += unit.interval;
            let is_cold = unit.number(&self.coil) < measured - self.colder_by;
            if is_cold || *waited >= self.longest_wait {
                self.waits = None;
            }
        }
    }
}

keep!(CoolingThermostat: is_cooling, waits);

impl Logic for CoolingThermostat {
    fn restart(&mut self) {
        self.is_cooling = false;
        self.waits = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let is_blocked = self.blocked_by.as_ref().is_some_and(|it| unit.is_on(it));
        if !is_active {
            self.restart();
        } else if is_blocked {
            // After a defrost, the coil is warm and wet.
            self.is_cooling = false;
            self.waits = Some(0.0);
        } else {
            self.follow(unit);
        }
        let blows = is_active && !is_blocked && self.waits.is_none();
        unit.command(&self.fan, if blows { 100.0 } else { 0.0 });
        unit.report(&self.cooling, self.is_cooling);
    }
}
