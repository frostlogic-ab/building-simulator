use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Reports a value that stays out of its limits.
pub struct LimitAlarm {
    measured: Id,
    only_when: Option<Id>,
    alarm: Id,
    below: f64,
    above: f64,
    delay: f64,
    is_alarm: bool,
    /// The seconds that the value has said the opposite of `is_alarm`.
    opposed: f64,
}

impl LimitAlarm {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            only_when: function.read_if_any("only-when"),
            alarm: function.write("alarm"),
            below: function.value_if_any("below").unwrap_or(f64::NEG_INFINITY),
            above: function.value_if_any("above").unwrap_or(f64::INFINITY),
            delay: function.value("delay"),
            is_alarm: false,
            opposed: 0.0,
        }
    }
}

keep!(LimitAlarm: is_alarm, opposed);

impl Logic for LimitAlarm {
    fn restart(&mut self) {
        self.is_alarm = false;
        self.opposed = 0.0;
    }

    fn run(&mut self, unit: &mut Unit) {
        let value = unit.number(&self.measured);
        let is_out = value < self.below || value > self.above;
        if self.only_when.as_ref().is_some_and(|it| !unit.is_on(it)) {
            self.is_alarm = false;
            self.opposed = 0.0;
        } else if is_out == self.is_alarm {
            self.opposed = 0.0;
        } else {
            self.opposed += unit.interval;
            if self.opposed >= self.delay {
                self.is_alarm = is_out;
                self.opposed = 0.0;
            }
        }
        unit.report(&self.alarm, self.is_alarm);
    }
}
