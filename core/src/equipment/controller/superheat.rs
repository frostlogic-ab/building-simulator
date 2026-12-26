use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Holds how much warmer the gas leaves an evaporator than it boils there, with a PI
/// controller over the expansion valve.
pub struct Superheat {
    gas: Id,
    evaporating: Id,
    only_when: Option<Id>,
    valve: Id,
    superheat: f64,
    gain: f64,
    integral_time: f64,
    first_opening: f64,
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
            only_when: function.read_if_any("only-when"),
            valve: function.write("valve"),
            superheat: function.value("superheat"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            first_opening: function.value("first-opening"),
            state: None,
        }
    }

    fn opening(&mut self, unit: &Unit) -> f64 {
        let error = unit.number(&self.gas) - unit.number(&self.evaporating) - self.superheat;
        let state = self.state.get_or_insert(State {
            opening: self.first_opening,
            error,
        });
        let change = error - state.error + error * unit.interval / self.integral_time;
        state.opening = (state.opening + self.gain * change).clamp(0.0, 100.0);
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
        let opening = if self.only_when.as_ref().is_none_or(|it| unit.is_on(it)) {
            self.opening(unit)
        } else {
            self.state = None;
            0.0
        };
        unit.command(&self.valve, opening);
    }
}
