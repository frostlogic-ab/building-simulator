use super::steering::{Steering, Tuned};
use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Full speed, in %.
const FULL: f64 = 100.0;

/// Runs the two fans of a unit, at a fixed speed or by the pressure in the ducts.
///
/// By pressure, each fan has a PI controller. The supply air duct is held so much above the
/// air outdoors, and the extract air duct as much below it. The rooms between them then have
/// the pressure of the outdoors, when the same stands in the way of the air on both sides.
pub struct FanControl {
    only_when: Option<Id>,
    speed_setpoint: Id,
    by_pressure: Id,
    pressure_setpoint: Id,
    supply_pressure: Id,
    extract_pressure: Id,
    supply_fan: Id,
    extract_fan: Id,
    tuned: Tuned,
    lowest_speed: f64,
    /// `None` while the pressure does not decide.
    supply: Option<Steering>,
    extract: Option<Steering>,
}

impl FanControl {
    pub fn new(function: &Function) -> Self {
        Self {
            only_when: function.read_if_any("only-when"),
            speed_setpoint: function.read("speed-setpoint"),
            by_pressure: function.read("by-pressure"),
            pressure_setpoint: function.read("pressure-setpoint"),
            supply_pressure: function.read("supply-pressure"),
            extract_pressure: function.read("extract-pressure"),
            supply_fan: function.write("supply-fan"),
            extract_fan: function.write("extract-fan"),
            tuned: Tuned {
                gain: function.value("gain"),
                integral_time: function.value("integral-time"),
            },
            lowest_speed: function.value("lowest-speed"),
            supply: None,
            extract: None,
        }
    }

    /// The next round of a fan that misses so many Pa. It goes on from the speed that it has,
    /// also when it had a fixed one until now.
    fn hold(&self, last: Option<Steering>, fan: &Id, missing: f64, unit: &mut Unit) -> Steering {
        let last = last.unwrap_or_else(|| Steering::from(unit.asked(fan), missing));
        let ends = (self.lowest_speed, FULL);
        let next = last.next(missing, unit.interval, self.tuned, ends);
        unit.command(fan, next.output);
        next
    }
}

keep!(FanControl: supply, extract);

impl Logic for FanControl {
    fn restart(&mut self) {
        self.supply = None;
        self.extract = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        if is_active && unit.is_on(&self.by_pressure) {
            let setpoint = unit.number(&self.pressure_setpoint);
            let supply = setpoint - unit.number(&self.supply_pressure);
            let extract = setpoint + unit.number(&self.extract_pressure);
            self.supply = Some(self.hold(self.supply, &self.supply_fan, supply, unit));
            self.extract = Some(self.hold(self.extract, &self.extract_fan, extract, unit));
            return;
        }
        self.restart();
        let percent = if is_active {
            unit.number(&self.speed_setpoint)
        } else {
            0.0
        };
        for fan in [&self.supply_fan, &self.extract_fan] {
            unit.command(fan, percent);
        }
    }
}
