use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Keeps a compressor from breaking: by its pressures, and by starting too often.
pub struct CompressorProtection {
    compressor: Id,
    high_pressure: Id,
    low_pressure: Id,
    acknowledge: Id,
    high_alarm: Id,
    low_alarm: Id,
    /// Pressures in bar.
    high_above: f64,
    high_release_below: f64,
    low_below: f64,
    low_release_above: f64,
    /// Times in s.
    low_delay: f64,
    shortest_run: f64,
    shortest_rest: f64,
    /// In %.
    lowest_speed: f64,

    is_running: bool,
    /// The seconds since it started or stopped.
    since: f64,
    /// The seconds that the low pressure has been too low while it ran.
    too_low: f64,
    high_trip: Option<HighTrip>,
    has_low_trip: bool,
}

#[derive(Default)]
struct HighTrip {
    is_acknowledged: bool,
}

impl CompressorProtection {
    /// It has rested for long enough.
    pub fn new(function: &Function) -> Self {
        Self {
            compressor: function.write("compressor"),
            high_pressure: function.read("high-pressure"),
            low_pressure: function.read("low-pressure"),
            acknowledge: function.write("acknowledge"),
            high_alarm: function.write("high-alarm"),
            low_alarm: function.write("low-alarm"),
            high_above: function.value("high-above"),
            high_release_below: function.value("high-release-below"),
            low_below: function.value("low-below"),
            low_release_above: function.value("low-release-above"),
            low_delay: function.value("low-delay"),
            shortest_run: function.value("shortest-run"),
            shortest_rest: function.value("shortest-rest"),
            lowest_speed: function.value("lowest-speed"),
            is_running: false,
            since: f64::INFINITY,
            too_low: 0.0,
            high_trip: None,
            has_low_trip: false,
        }
    }

    fn watch_the_pressures(&mut self, unit: &mut Unit) {
        let acknowledge = unit.is_on(&self.acknowledge);
        if acknowledge {
            unit.take_back(&self.acknowledge);
        }
        let high = unit.number(&self.high_pressure);
        match &mut self.high_trip {
            // An acknowledge from before the trip does not count.
            None if high > self.high_above => self.high_trip = Some(HighTrip::default()),
            None => {}
            Some(trip) => {
                // It counts also while the pressure is still high.
                trip.is_acknowledged |= acknowledge;
                if trip.is_acknowledged && high < self.high_release_below {
                    self.high_trip = None;
                }
            }
        }

        let low = unit.number(&self.low_pressure);
        if self.has_low_trip {
            self.has_low_trip = low <= self.low_release_above;
        } else if self.is_running && low < self.low_below {
            self.too_low += unit.interval;
            self.has_low_trip = self.too_low > self.low_delay;
        }
        if self.has_low_trip || !self.is_running || low >= self.low_below {
            self.too_low = 0.0;
        }
    }
}

keep!(CompressorProtection: is_running, since, too_low, high_trip, has_low_trip);
stored!(HighTrip: is_acknowledged);

impl Logic for CompressorProtection {
    fn restart(&mut self) {
        // It has stopped, and nobody knows for how long. Its trips are stored.
        self.is_running = false;
        self.since = 0.0;
        self.too_low = 0.0;
    }

    fn run(&mut self, unit: &mut Unit) {
        self.since += unit.interval;
        self.watch_the_pressures(unit);

        let has_tripped = self.high_trip.is_some() || self.has_low_trip;
        let is_asked = unit.asked(&self.compressor) > 0.0;
        let may_run = if self.is_running {
            is_asked || self.since < self.shortest_run
        } else {
            is_asked && self.since >= self.shortest_rest
        };
        let runs = may_run && !has_tripped;
        if runs != self.is_running {
            self.is_running = runs;
            self.since = 0.0;
        }

        if runs && is_asked {
            unit.end_protection(&self.compressor);
        } else if runs {
            unit.protect(&self.compressor, self.lowest_speed);
        } else if has_tripped || self.since < self.shortest_rest {
            unit.protect(&self.compressor, 0.0);
        } else {
            // It may start whenever someone asks for it.
            unit.end_protection(&self.compressor);
        }
        unit.report(&self.high_alarm, self.high_trip.is_some());
        unit.report(&self.low_alarm, self.has_low_trip);
    }
}
