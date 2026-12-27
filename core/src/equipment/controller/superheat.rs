use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Holds how much warmer the gas leaves an evaporator than it boils there, with a PI
/// controller over the expansion valve.
pub struct Superheat {
    gas: Id,
    evaporating: Id,
    compressor: Option<Id>,
    only_when: Option<Id>,
    valve: Id,
    opening: Opening,
    stopped_below: f64,
    /// `None` while the valve is shut.
    state: Option<State>,
}

/// How far an expansion valve opens.
pub struct Opening {
    superheat: f64,
    gain: f64,
    integral_time: f64,
    /// In %, as the next one.
    start: f64,
    least: f64,
}

pub struct State {
    /// In %.
    opening: f64,
    /// How much too warm the gas was in the last round, in K.
    error: f64,
}

impl Opening {
    pub fn new(function: &Function) -> Self {
        Self {
            superheat: function.value("superheat"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            start: function.value("start-opening"),
            least: function.value_if_any("least-opening").unwrap_or(0.0),
        }
    }

    /// Where the valve begins, in %.
    pub fn at_start(&self) -> f64 {
        self.start
    }

    /// In %, `interval` seconds after `state`. `superheat` is what there is now, in K.
    pub fn next(&self, state: &mut Option<State>, superheat: f64, interval: f64) -> f64 {
        let error = superheat - self.superheat;
        let state = state.get_or_insert(State {
            opening: self.start,
            error,
        });
        let change = error - state.error + error * interval / self.integral_time;
        let opening = state.opening + self.gain * change;
        state.opening = opening.clamp(self.least, 100.0);
        state.error = error;
        state.opening
    }
}

impl Superheat {
    pub fn new(function: &Function) -> Self {
        Self {
            gas: function.read("gas"),
            evaporating: function.read("evaporating"),
            compressor: function.read_if_any("compressor"),
            only_when: function.read_if_any("only-when"),
            valve: function.write("valve"),
            opening: Opening::new(function),
            stopped_below: function.value_if_any("stopped-below").unwrap_or(0.0),
            state: None,
        }
    }
}

keep!(Superheat: state);
stored!(State: opening, error);

impl Logic for Superheat {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let compressor = self.compressor.as_ref();
        let turns = compressor.is_none_or(|it| unit.number(it) >= self.stopped_below);
        let opening = if is_active && turns {
            let superheat = unit.number(&self.gas) - unit.number(&self.evaporating);
            let interval = unit.interval;
            self.opening.next(&mut self.state, superheat, interval)
        } else {
            self.state = None;
            0.0
        };
        unit.command(&self.valve, opening);
    }
}
