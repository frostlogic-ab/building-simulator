use super::steering::{Steering, Tuned};
use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Cools with outdoor air as far as that is worth it, with the speed of the fans.
///
/// It holds its setpoint. On a warm day the air cannot cool that far, and full speed would only
/// cost electricity. It then holds a little more than the outdoor temperature.
pub struct OutdoorCooler {
    measured: Id,
    outdoor: Id,
    setpoint: Id,
    motor: Id,
    /// In K.
    warmer_by: f64,
    tuned: Tuned,
    /// `None` before its first round.
    steering: Option<Steering>,
}

impl OutdoorCooler {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            outdoor: function.read("outdoor"),
            setpoint: function.read("setpoint"),
            motor: function.write("motor"),
            warmer_by: function.value("warmer-by"),
            tuned: Tuned {
                gain: function.value("gain"),
                integral_time: function.value("integral-time"),
            },
            steering: None,
        }
    }
}

keep!(OutdoorCooler: steering);

impl Logic for OutdoorCooler {
    fn restart(&mut self) {
        self.steering = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let possible = unit.number(&self.outdoor) + self.warmer_by;
        let wanted = unit.number(&self.setpoint).max(possible);
        let error = unit.number(&self.measured) - wanted;
        let last = self.steering;
        let last = last.unwrap_or_else(|| Steering::from(0.0, error));
        let next = last.next(error, unit.interval, self.tuned, (0.0, 100.0));
        self.steering = Some(next);
        unit.command(&self.motor, next.output);
    }
}
