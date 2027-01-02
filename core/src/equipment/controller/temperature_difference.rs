use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Says when something is enough warmer than what can cool it, so that it is worth to move
/// water between the two.
pub struct TemperatureDifference {
    warm: Id,
    cold: Id,
    only_when: Option<Id>,
    running: Id,
    start_above: f64,
    stop_below: f64,
    shortest_run: f64,
    shortest_rest: f64,
    is_running: bool,
    /// For how long it has done what it does now, in s.
    since: f64,
}

impl TemperatureDifference {
    pub fn new(function: &Function) -> Self {
        Self {
            warm: function.read("warm"),
            cold: function.read("cold"),
            only_when: function.read_if_any("only-when"),
            running: function.write("running"),
            start_above: function.value("start-above"),
            stop_below: function.value("stop-below"),
            shortest_run: function.value("shortest-run"),
            shortest_rest: function.value("shortest-rest"),
            is_running: false,
            since: f64::INFINITY,
        }
    }

    fn turn(&mut self, is_running: bool) {
        if self.is_running != is_running {
            self.is_running = is_running;
            self.since = 0.0;
        }
    }
}

keep!(TemperatureDifference: is_running, since);

impl Logic for TemperatureDifference {
    fn restart(&mut self) {
        self.is_running = false;
        self.since = f64::INFINITY;
    }

    fn run(&mut self, unit: &mut Unit) {
        self.since += unit.interval;
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        let warmer = unit.number(&self.warm) - unit.number(&self.cold);
        if !is_active {
            self.turn(false);
        } else if self.is_running {
            if warmer < self.stop_below && self.since >= self.shortest_run {
                self.turn(false);
            }
        } else if warmer > self.start_above && self.since >= self.shortest_rest {
            self.turn(true);
        }
        unit.report(&self.running, self.is_running);
    }
}
