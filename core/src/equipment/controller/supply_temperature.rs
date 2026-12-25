use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Holds the temperature of heating water with a PI controller over one valve.
///
/// It adds up changes and stops at the ends, so nothing is left to unwind when the
/// valve has given all it can.
pub struct SupplyTemperature {
    measured: Id,
    setpoint: Id,
    pump: Id,
    valve: Id,
    gain: f64,
    integral_time: f64,
    stopped_below: f64,
    /// `None` while the pump stands still.
    state: Option<State>,
}

#[derive(Clone, Copy)]
struct State {
    /// What it asks of the valve, in %.
    output: f64,
    /// How much too cold it was in the last round, in K.
    error: f64,
}

impl SupplyTemperature {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            pump: function.read("pump"),
            valve: function.write("valve"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            stopped_below: function.value("stopped-below"),
            state: None,
        }
    }
}

keep!(SupplyTemperature: state);
stored!(State: output, error);

impl Logic for SupplyTemperature {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let turns = unit.number(&self.pump) >= self.stopped_below;
        self.state = turns.then(|| {
            let error = unit.number(&self.setpoint) - unit.number(&self.measured);
            // It opens a shut valve from the bottom, not with a jump.
            let last = self.state.unwrap_or(State { output: 0.0, error });
            let change = error - last.error + error * unit.interval / self.integral_time;
            let output = (last.output + self.gain * change).clamp(0.0, 100.0);
            State { output, error }
        });
        let output = self.state.map_or(0.0, |it| it.output);
        unit.command(&self.valve, output);
    }
}
