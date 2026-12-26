use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Holds a temperature with a PI controller over one motor that cools, such as a fan.
///
/// It adds up changes and stops at the ends, so nothing is left to unwind when the motor has
/// given all it can.
pub struct Cooling {
    measured: Id,
    setpoint: Id,
    flow: Option<Id>,
    only_when: Option<Id>,
    motor: Id,
    gain: f64,
    integral_time: f64,
    least_flow: f64,
    /// `None` while it is not in use.
    state: Option<State>,
}

struct State {
    /// What it asks of the motor, in %.
    output: f64,
    /// How much too warm it was in the last round, in K.
    error: f64,
}

impl Cooling {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            flow: function.read_if_any("flow"),
            only_when: function.read_if_any("only-when"),
            motor: function.write("motor"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            least_flow: function.value_if_any("least-flow").unwrap_or(0.0),
            state: None,
        }
    }
}

keep!(Cooling: state);
stored!(State: output, error);

impl Logic for Cooling {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        // What stands still says nothing about how warm the rest is.
        let flow = self.flow.as_ref();
        let flows = flow.is_none_or(|it| unit.number(it) >= self.least_flow);
        self.state = (is_active && flows).then(|| {
            let error = unit.number(&self.measured) - unit.number(&self.setpoint);
            let (output, before) = self
                .state
                .as_ref()
                .map_or((0.0, error), |last| (last.output, last.error));
            let change = error - before + error * unit.interval / self.integral_time;
            let output = (output + self.gain * change).clamp(0.0, 100.0);
            State { output, error }
        });
        let output = self.state.as_ref().map_or(0.0, |it| it.output);
        unit.command(&self.motor, output);
    }
}
