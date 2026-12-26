use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Holds the temperature of cold water or cold air with the speed of a compressor.
///
/// A compressor cannot turn slower than its lowest speed. When that cools too much, it stops
/// the compressor, and starts it when it has become too warm. In between it is a PI
/// controller that begins at the lowest speed.
pub struct CoolingCompressor {
    measured: Id,
    setpoint: Id,
    speed: Id,
    only_when: Option<Id>,
    compressor: Id,
    cooling: Id,
    start_above: f64,
    stop_below: f64,
    lowest_speed: f64,
    gain: f64,
    integral_time: f64,
    /// Whether it wants the compressor to turn.
    is_wanted: bool,
    /// `None` until the compressor turns.
    state: Option<State>,
}

struct State {
    /// The speed that it asks for, in %.
    output: f64,
    /// How much too warm it was in the last round, in K.
    error: f64,
}

impl CoolingCompressor {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            speed: function.read("speed"),
            only_when: function.read_if_any("only-when"),
            compressor: function.write("compressor"),
            cooling: function.write("cooling"),
            start_above: function.value("start-above"),
            stop_below: function.value("stop-below"),
            lowest_speed: function.value("lowest-speed"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            is_wanted: false,
            state: None,
        }
    }
}

keep!(CoolingCompressor: is_wanted, state);
stored!(State: output, error);

impl Logic for CoolingCompressor {
    fn restart(&mut self) {
        self.is_wanted = false;
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let error = unit.number(&self.measured) - unit.number(&self.setpoint);
        // One that can still turn slower need not stop.
        let can_slow = (self.state.as_ref()).is_some_and(|it| it.output > self.lowest_speed);
        let is_wanted = if self.is_wanted {
            can_slow || error > -self.stop_below
        } else {
            error > self.start_above
        };
        self.is_wanted = is_active && is_wanted;
        let speed = unit.number(&self.speed);
        // A protection may hold the compressor, or it is still on its way up. What is
        // missing then says nothing about the speed that is needed.
        let turns = speed >= self.lowest_speed - 1.0;
        self.state = (self.is_wanted && turns).then(|| {
            let last = self.state.as_ref();
            let (output, before) =
                last.map_or((self.lowest_speed, error), |last| (last.output, last.error));
            let change = error - before + error * unit.interval / self.integral_time;
            let output = (output + self.gain * change).clamp(self.lowest_speed, 100.0);
            State { output, error }
        });
        let output = match &self.state {
            Some(state) => state.output,
            None if self.is_wanted => self.lowest_speed,
            None => 0.0,
        };
        unit.command(&self.compressor, output);
        unit.report(&self.cooling, self.is_wanted || speed > 0.0);
    }
}
