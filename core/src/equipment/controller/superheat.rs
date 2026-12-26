use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Lets as much refrigerant into an evaporator as can boil there, with a PI controller over
/// the expansion valve.
///
/// It compares the gas that leaves with the temperature at which the refrigerant boils. It
/// adds up changes and stops at the ends, so nothing is left to unwind when the valve has
/// given all it can.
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
    stopped_below: f64,
    /// `None` while the valve is shut.
    state: Option<State>,
}

struct State {
    /// What it asks of the valve, in %.
    output: f64,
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
            stopped_below: function.value_if_any("stopped-below").unwrap_or(0.0),
            state: None,
        }
    }
}

keep!(Superheat: state);
stored!(State: output, error);

impl Logic for Superheat {
    fn restart(&mut self) {
        self.state = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let compressor = self.compressor.as_ref();
        let turns = compressor.is_none_or(|it| unit.number(it) >= self.stopped_below);
        self.state = (is_active && turns).then(|| {
            let superheat = unit.number(&self.gas) - unit.number(&self.evaporating);
            let error = superheat - self.superheat;
            let output = self.state.as_ref().map_or(self.start_opening, |last| {
                let change = error - last.error + error * unit.interval / self.integral_time;
                (last.output + self.gain * change).clamp(0.0, 100.0)
            });
            State { output, error }
        });
        let output = self.state.as_ref().map_or(0.0, |it| it.output);
        unit.command(&self.valve, output);
    }
}
