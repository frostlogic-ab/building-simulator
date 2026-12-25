use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Where the second motor starts, in % of the first and then the second.
const FIRST_FULL: f64 = 100.0;
const BOTH_FULL: f64 = 200.0;

/// Holds a temperature with a PI controller over two motors in sequence.
///
/// It adds up changes and stops at the ends, so nothing is left to unwind when the
/// motors have given all they can.
pub struct Sequence {
    measured: Id,
    setpoint: Id,
    only_when: Option<Id>,
    first: Id,
    second: Id,
    first_gain: f64,
    second_gain: f64,
    integral_time: f64,
    /// `None` while it is not in use.
    state: Option<State>,
}

struct State {
    /// From 0 to [`FIRST_FULL`] for the first motor, and on to [`BOTH_FULL`] for the
    /// second.
    output: f64,
    /// How much too cold it was in the last round, in K.
    error: f64,
}

impl Sequence {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            only_when: function.read_if_any("only-when"),
            first: function.write("first"),
            second: function.write("second"),
            first_gain: function.value("first-gain"),
            second_gain: function.value("second-gain"),
            integral_time: function.value("integral-time"),
            state: None,
        }
    }

    fn output(&mut self, unit: &Unit) -> f64 {
        let error = unit.number(&self.setpoint) - unit.number(&self.measured);
        let Some(state) = &mut self.state else {
            // All of the first motor. In an air handling unit that is the wheel, and
            // the air that comes in may be ice cold.
            let output = FIRST_FULL;
            self.state = Some(State { output, error });
            return output;
        };
        let change = error - state.error + error * unit.interval / self.integral_time;
        let is_second = state.output > FIRST_FULL || (state.output == FIRST_FULL && change > 0.0);
        let gain = if is_second {
            self.second_gain
        } else {
            self.first_gain
        };
        state.output = (state.output + gain * change).clamp(0.0, BOTH_FULL);
        state.error = error;
        state.output
    }
}

keep!(Sequence: state);
stored!(State: output, error);

impl Logic for Sequence {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let output = if self.only_when.as_ref().is_none_or(|it| unit.is_on(it)) {
            self.output(unit)
        } else {
            self.state = None;
            0.0
        };
        unit.command(&self.first, output.min(FIRST_FULL));
        unit.command(&self.second, (output - FIRST_FULL).max(0.0));
    }
}
