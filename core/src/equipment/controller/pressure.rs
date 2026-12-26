use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Holds a pressure with a motor that lowers it, and stops the motor when it is not needed.
pub struct Pressure {
    measured: Id,
    setpoint: Id,
    only_when: Option<Id>,
    motor: Id,
    gain: f64,
    integral_time: f64,
    lowest_speed: f64,
    start_above: f64,
    stop_below: f64,
    /// `None` while the motor stands still.
    state: Option<State>,
}

struct State {
    /// In %.
    speed: f64,
    /// How much too high the pressure was in the last round, in bar.
    error: f64,
}

impl Pressure {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            only_when: function.read_if_any("only-when"),
            motor: function.write("motor"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            lowest_speed: function.value("lowest-speed"),
            start_above: function.value("start-above"),
            stop_below: function.value("stop-below"),
            state: None,
        }
    }

    fn speed(&mut self, unit: &Unit) -> f64 {
        let error = unit.number(&self.measured) - unit.number(&self.setpoint);
        let is_needed = match self.state {
            None => error > self.start_above,
            Some(_) => error > -self.stop_below,
        };
        if !is_needed {
            self.state = None;
            return 0.0;
        }
        let state = self.state.get_or_insert(State {
            speed: self.lowest_speed,
            error,
        });
        let change = error - state.error + error * unit.interval / self.integral_time;
        state.speed = (state.speed + self.gain * change).clamp(self.lowest_speed, 100.0);
        state.error = error;
        state.speed
    }
}

keep!(Pressure: state);
stored!(State: speed, error);

impl Logic for Pressure {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let speed = if self.only_when.as_ref().is_none_or(|it| unit.is_on(it)) {
            self.speed(unit)
        } else {
            self.state = None;
            0.0
        };
        unit.command(&self.motor, speed);
    }
}
