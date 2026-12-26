use super::steering::{Steering, Tuned};
use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Open, in %.
const OPEN: f64 = 100.0;

/// Holds the flow through a damper with a PI controller, and tells others where it stands.
pub struct FlowControl {
    measured: Id,
    setpoint: Id,
    position: Id,
    damper: Id,
    signal: Option<Id>,
    largest: f64,
    tuned: Tuned,
    /// `None` while no air is asked for.
    state: Option<Steering>,
}

impl FlowControl {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            position: function.read("position"),
            damper: function.write("damper"),
            signal: function.write_if_any("signal"),
            largest: function.value("largest-flow"),
            tuned: Tuned {
                gain: function.value("gain"),
                integral_time: function.value("integral-time"),
            },
            state: None,
        }
    }
}

keep!(FlowControl: state);

impl Logic for FlowControl {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let setpoint = unit.number(&self.setpoint);
        let position = unit.number(&self.position);
        self.state = (setpoint > 0.0).then(|| {
            // In % of the largest flow, so that a small damper is tuned as a large one.
            let missing = (setpoint - unit.number(&self.measured)) / self.largest * 100.0;
            // It begins where the damper stands.
            let last = self.state;
            let last = last.unwrap_or_else(|| Steering::from(position, missing));
            last.next(missing, unit.interval, self.tuned, (0.0, OPEN))
        });
        unit.command(&self.damper, self.state.map_or(0.0, |it| it.output));
        if let Some(signal) = &self.signal {
            unit.report_number(signal, position);
        }
    }
}
