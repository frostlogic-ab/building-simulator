use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Turns a power that is asked for into the share of the full power of what gives it.
pub struct PowerDemand {
    setpoint: Id,
    only_when: Option<Id>,
    motor: Id,
    full_power: f64,
}

impl PowerDemand {
    pub fn new(function: &Function) -> Self {
        Self {
            setpoint: function.read("setpoint"),
            only_when: function.read_if_any("only-when"),
            motor: function.write("motor"),
            full_power: function.value("full-power"),
        }
    }
}

// It follows from what is asked for now.
keep!(PowerDemand:);

impl Logic for PowerDemand {
    fn restart(&mut self) {}

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let asked = if is_active {
            unit.number(&self.setpoint) / self.full_power
        } else {
            0.0
        };
        unit.command(&self.motor, (100.0 * asked).clamp(0.0, 100.0));
    }
}
