use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Holds the temperature of hot tap water with a PI controller over one valve.
///
/// People open and shut taps suddenly, and the water in the exchanger is cold within
/// seconds. So the valve also moves at once with the flow that they take, before the
/// temperature has changed.
pub struct HotWaterTemperature {
    measured: Id,
    setpoint: Id,
    pump: Id,
    draw: Id,
    valve: Id,
    gain: f64,
    draw_gain: f64,
    integral_time: f64,
    stopped_below: f64,
    least_draw: f64,
    /// `None` while the water stands still.
    state: Option<State>,
}

#[derive(Clone, Copy)]
struct State {
    /// What it asks of the valve, in %.
    output: f64,
    /// How much too cold it was in the last round, in K.
    error: f64,
    /// What people took in the last round, in l/s.
    draw: f64,
}

impl HotWaterTemperature {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            pump: function.read("pump"),
            draw: function.read("draw"),
            valve: function.write("valve"),
            gain: function.value("gain"),
            draw_gain: function.value("draw-gain"),
            integral_time: function.value("integral-time"),
            stopped_below: function.value("stopped-below"),
            least_draw: function.value("least-draw"),
            state: None,
        }
    }
}

keep!(HotWaterTemperature: state);
stored!(State: output, error, draw);

impl Logic for HotWaterTemperature {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let measured = unit.number(&self.draw);
        let draw = if measured >= self.least_draw {
            measured
        } else {
            0.0
        };
        let flows = draw > 0.0 || unit.number(&self.pump) >= self.stopped_below;
        self.state = flows.then(|| {
            let error = unit.number(&self.setpoint) - unit.number(&self.measured);
            let last = self.state.unwrap_or(State {
                output: 0.0,
                error,
                draw: 0.0,
            });
            let change = error - last.error + error * unit.interval / self.integral_time;
            let ahead = self.draw_gain * (draw - last.draw);
            let output = (last.output + self.gain * change + ahead).clamp(0.0, 100.0);
            State {
                output,
                error,
                draw,
            }
        });
        let output = self.state.map_or(0.0, |it| it.output);
        unit.command(&self.valve, output);
    }
}
