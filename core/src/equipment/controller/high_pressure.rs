use std::sync::Arc;

use super::steering::{Steering, Tuned};
use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::equipment::refrigeration::gauge;
use crate::model::Id;
use crate::model::moment::keep;
use crate::physics::refrigerant::Refrigerant;

/// Holds the pressure behind the compressors of a plant that can go above the critical point,
/// with the valve behind its outdoor cooler.
///
/// Below the critical point, the best pressure is where the refrigerant condenses a little
/// warmer than the outdoor air. Above it, nothing condenses, and pressure and temperature do
/// not follow each other any more. A higher pressure then costs more work but gives far more
/// cooling, and the best one rises in a straight line with the temperature. The higher of the
/// two rules decides, so there is no jump where they meet.
///
/// A cooler with too much to do lets gas through before all of it has condensed. That gas would
/// go round through the receiver and the compressors for nothing, and give the cooler even more
/// to do. What leaves the cooler therefore also counts: the pressure is always so high that it
/// is a little colder than where it condenses.
pub struct HighPressure {
    measured: Id,
    outdoor: Id,
    leaving: Id,
    least_setpoint: Id,
    only_when: Option<Id>,
    valve: Id,
    wanted: Id,
    refrigerant: Arc<Refrigerant>,
    /// In K.
    warmer_by: f64,
    colder_by: f64,
    /// In bar/K and in bar.
    slope: f64,
    at_zero: f64,
    /// In bar.
    highest: f64,
    /// In %.
    least_opening: f64,
    tuned: Tuned,
    /// `None` while the valve is shut.
    steering: Option<Steering>,
}

impl HighPressure {
    /// `refrigerant` is that of the plant.
    pub fn new(function: &Function, refrigerant: Arc<Refrigerant>) -> Self {
        Self {
            measured: function.read("measured"),
            outdoor: function.read("outdoor"),
            leaving: function.read("leaving"),
            least_setpoint: function.read("least-setpoint"),
            only_when: function.read_if_any("only-when"),
            valve: function.write("valve"),
            wanted: function.write("wanted"),
            refrigerant,
            warmer_by: function.value("warmer-by"),
            colder_by: function.value("colder-by"),
            slope: function.value("slope"),
            at_zero: function.value("at-zero"),
            highest: function.value("highest"),
            least_opening: function.value("least-opening"),
            tuned: Tuned {
                gain: function.value("gain"),
                integral_time: function.value("integral-time"),
            },
            steering: None,
        }
    }

    /// The best pressure for this temperature in °C, in bar.
    fn best(&self, temperature: f64) -> f64 {
        let above = self.slope * temperature + self.at_zero;
        // Too warm to condense, there is only the other rule.
        let condenses = self.refrigerant.boiling_pressure(temperature);
        condenses.map_or(above, |it| gauge(it).max(above))
    }
}

keep!(HighPressure: steering);

impl Logic for HighPressure {
    fn restart(&mut self) {
        self.steering = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let outdoor = unit.number(&self.outdoor) + self.warmer_by;
        let best = self.best(outdoor.max(unit.number(&self.leaving) + self.colder_by));
        let least = unit.number(&self.least_setpoint);
        let wanted = best.max(least).min(self.highest);
        unit.report_number(&self.wanted, wanted);
        let is_active = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        self.steering = is_active.then(|| {
            let error = unit.number(&self.measured) - wanted;
            let last = self.steering;
            let last = last.unwrap_or_else(|| Steering::from(self.least_opening, error));
            last.next(
                error,
                unit.interval,
                self.tuned,
                (self.least_opening, 100.0),
            )
        });
        unit.command(&self.valve, self.steering.map_or(0.0, |it| it.output));
    }
}
