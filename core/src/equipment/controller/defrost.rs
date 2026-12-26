use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Melts the frost on an evaporator now and then, until the coil is warm.
pub struct Defrost {
    coil: Id,
    interval: Id,
    only_when: Option<Id>,
    heater: Id,
    defrosting: Id,
    start: Id,
    end_above: f64,
    longest: f64,
    drip_time: f64,

    /// The seconds since the last defrost began.
    since: f64,
    /// `None` while it cools.
    phase: Option<Phase>,
}

struct Phase {
    /// The heater is off again, and the water runs off.
    is_dripping: bool,
    /// The seconds that this has taken.
    lasted: f64,
}

/// The seconds in an hour.
const HOUR: f64 = 3600.0;

impl Defrost {
    pub fn new(function: &Function) -> Self {
        Self {
            coil: function.read("coil"),
            interval: function.read("interval"),
            only_when: function.read_if_any("only-when"),
            heater: function.write("heater"),
            defrosting: function.write("defrosting"),
            start: function.write("start"),
            end_above: function.value("end-above"),
            longest: function.value("longest"),
            drip_time: function.value("drip-time"),
            since: 0.0,
            phase: None,
        }
    }

    fn follow(&mut self, unit: &Unit, is_asked: bool) {
        self.since += unit.interval;
        let interval = unit.number(&self.interval) * HOUR;
        match &mut self.phase {
            None => {
                let is_time = interval > 0.0 && self.since >= interval;
                if is_time || is_asked {
                    self.since = 0.0;
                    self.phase = Some(Phase {
                        is_dripping: false,
                        lasted: 0.0,
                    });
                }
            }
            Some(phase) => {
                phase.lasted += unit.interval;
                if phase.is_dripping {
                    if phase.lasted >= self.drip_time {
                        self.phase = None;
                    }
                } else if unit.number(&self.coil) > self.end_above || phase.lasted >= self.longest {
                    *phase = Phase {
                        is_dripping: true,
                        lasted: 0.0,
                    };
                }
            }
        }
    }
}

keep!(Defrost: since, phase);
stored!(Phase: is_dripping, lasted);

impl Logic for Defrost {
    fn restart(&mut self) {
        // The frost is still there, so the time since the last defrost is stored.
        self.phase = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_asked = unit.is_on(&self.start);
        if is_asked {
            unit.take_back(&self.start);
        }
        if self.only_when.as_ref().is_none_or(|it| unit.is_on(it)) {
            self.follow(unit, is_asked);
        } else {
            self.phase = None;
        }
        let heats = self.phase.as_ref().is_some_and(|it| !it.is_dripping);
        unit.command(&self.heater, if heats { 100.0 } else { 0.0 });
        unit.report(&self.defrosting, self.phase.is_some());
    }
}
