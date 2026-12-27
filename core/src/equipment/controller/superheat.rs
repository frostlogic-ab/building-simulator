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
    superheat: f64,
    gain: f64,
    integral_time: f64,
    start_opening: f64,
    least_opening: f64,
    stopped_below: f64,
    /// `None` while the valve is shut.
    state: Option<State>,
}

struct State {
    /// In %.
    opening: f64,
    /// How much too warm the gas was in the last round, in K.
    error: f64,
}

impl Superheat {
    pub fn new(function: &Function) -> Self {
        Self {
            gas: function.read("gas"),
            evaporating: function.read("evaporating"),
            compressor: function.read_if_any("compressor"),
            only_when: function.read_if_any("only-when"),
            valve: function.write("valve"),
            superheat: function.value("superheat"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            start_opening: function.value("start-opening"),
            least_opening: function.value_if_any("least-opening").unwrap_or(0.0),
            stopped_below: function.value_if_any("stopped-below").unwrap_or(0.0),
            state: None,
        }
    }

    fn opening(&mut self, unit: &Unit) -> f64 {
        let error = unit.number(&self.gas) - unit.number(&self.evaporating) - self.superheat;
        let state = self.state.get_or_insert(State {
            opening: self.start_opening,
            error,
        });
        let change = error - state.error + error * unit.interval / self.integral_time;
        let opening = state.opening + self.gain * change;
        state.opening = opening.clamp(self.least_opening, 100.0);
        state.error = error;
        state.opening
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
            self.opening(unit)
        } else {
            self.state = None;
            0.0
        };
        unit.command(&self.valve, opening);
    }
}
