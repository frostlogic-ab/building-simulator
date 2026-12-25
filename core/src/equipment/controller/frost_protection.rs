use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Keeps the water in a coil from freezing.
pub struct FrostProtection {
    measured: Id,
    open: Id,
    /// The dampers and the fans.
    shut: Vec<Id>,
    alarm: Id,
    acknowledge: Id,
    trip_below: f64,
    release_above: f64,
    trip: Option<Trip>,
}

/// It has tripped.
#[derive(Default)]
struct Trip {
    is_acknowledged: bool,
}

impl FrostProtection {
    pub fn new(function: &Function) -> Self {
        let shut = ["close", "stop-supply-fan", "stop-extract-fan"];
        let shut = shut.iter().filter_map(|it| function.write_if_any(it));
        Self {
            measured: function.read("measured"),
            open: function.write("open"),
            shut: shut.collect(),
            alarm: function.write("alarm"),
            acknowledge: function.write("acknowledge"),
            trip_below: function.value("trip-below"),
            release_above: function.value("release-above"),
            trip: None,
        }
    }
}

keep!(FrostProtection: trip);
stored!(Trip: is_acknowledged);

impl Logic for FrostProtection {
    fn restart(&mut self) {
        // The trip is stored: the coil may still be cold, and nobody has looked at it.
    }

    fn run(&mut self, unit: &mut Unit) {
        let water = unit.number(&self.measured);
        let acknowledge = unit.is_on(&self.acknowledge);
        if acknowledge {
            unit.take_back(&self.acknowledge);
        }
        match &mut self.trip {
            // An acknowledge from before the trip does not count.
            None if water < self.trip_below => {
                self.trip = Some(Trip::default());
                unit.protect(&self.open, 100.0);
                for motor in &self.shut {
                    unit.protect(motor, 0.0);
                }
            }
            None => {}
            Some(trip) => {
                // It counts also while the water is still cold.
                trip.is_acknowledged |= acknowledge;
                if trip.is_acknowledged && water > self.release_above {
                    self.trip = None;
                    unit.end_protection(&self.open);
                    for motor in &self.shut {
                        unit.end_protection(motor);
                    }
                }
            }
        }
        unit.report(&self.alarm, self.trip.is_some());
    }
}
