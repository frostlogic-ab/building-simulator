use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Starts and stops a unit, so that no fan works against closed dampers.
pub struct StartStop {
    on: Id,
    blocked_by: Option<Id>,
    damper_position: Id,
    fans: Vec<Id>,
    dampers: Id,
    running: Id,
    open_above: f64,
    stopped_below: f64,
    is_running: bool,
}

impl StartStop {
    pub fn new(function: &Function) -> Self {
        let extract_fan = function.read_if_any("extract-fan");
        let fans = [function.read("supply-fan")].into_iter().chain(extract_fan);
        Self {
            on: function.read("on"),
            blocked_by: function.read_if_any("blocked-by"),
            damper_position: function.read("damper-position"),
            fans: fans.collect(),
            dampers: function.write("dampers"),
            running: function.write("running"),
            open_above: function.value("open-above"),
            stopped_below: function.value("stopped-below"),
            is_running: false,
        }
    }
}

keep!(StartStop: is_running);

impl Logic for StartStop {
    fn restart(&mut self) {
        self.is_running = false;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_blocked = self.blocked_by.as_ref().is_some_and(|it| unit.is_on(it));
        let may_run = unit.is_on(&self.on) && !is_blocked;
        let are_open = unit.number(&self.damper_position) >= self.open_above;
        self.is_running = may_run && (self.is_running || are_open);
        // Also when a person has set a fan in Hand.
        let mut fans = self.fans.iter();
        let fans_turn = fans.any(|it| unit.number(it) >= self.stopped_below);
        let position = if may_run || fans_turn { 100.0 } else { 0.0 };
        unit.command(&self.dampers, position);
        unit.report(&self.running, self.is_running);
    }
}
