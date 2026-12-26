use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Sends a setpoint on to motors.
pub struct Follow {
    setpoint: Id,
    only_when: Option<Id>,
    motors: Vec<Id>,
}

impl Follow {
    pub fn new(function: &Function) -> Self {
        let second = function.write_if_any("second");
        Self {
            setpoint: function.read("setpoint"),
            only_when: function.read_if_any("only-when"),
            motors: [function.write("first")]
                .into_iter()
                .chain(second)
                .collect(),
        }
    }
}

// It has nothing to remember.
keep!(Follow:);

impl Logic for Follow {
    fn restart(&mut self) {}

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let percent = if is_active {
            unit.number(&self.setpoint)
        } else {
            0.0
        };
        for motor in &self.motors {
            unit.command(motor, percent);
        }
    }
}
