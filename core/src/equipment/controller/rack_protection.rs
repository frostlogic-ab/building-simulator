use super::{COMPRESSORS, Logic, MOST_COMPRESSORS, MOTOR_ALARMS, MOTORS, OIL_ALARMS, OILS, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Keeps several compressors that work side by side from breaking. The pressures stop all of
/// them, and too little oil or a hot motor only the one that has it.
pub struct RackProtection {
    high_pressure: Id,
    low_pressure: Id,
    acknowledge: Id,
    high_alarm: Id,
    low_alarm: Id,
    compressors: Vec<Compressor>,
    /// Pressures in bar.
    high_above: f64,
    high_release_below: f64,
    low_below: f64,
    low_release_above: f64,
    /// Times in s.
    low_delay: f64,
    oil_delay: f64,
    shortest_run: f64,
    shortest_rest: f64,
    /// Of the first one, in %. The others have only one speed.
    lowest_speed: f64,
    /// In %.
    least_oil: f64,
    /// In °C.
    hottest_motor: f64,

    high_trip: Option<Trip>,
    /// The seconds that the low pressure has been too low while a compressor ran.
    too_low: f64,
    has_low_trip: bool,
    /// In the order of `compressors`. The rest is not used.
    states: [State; MOST_COMPRESSORS],
}

struct Compressor {
    motor: Id,
    /// The sensor and the alarm.
    oil: Option<(Id, Id)>,
    heat: Option<(Id, Id)>,
}

/// What it remembers of one compressor.
struct State {
    is_running: bool,
    /// The seconds since it started or stopped.
    since: f64,
    /// The seconds that it has run with too little oil.
    dry: f64,
    oil_trip: Option<Trip>,
    heat_trip: Option<Trip>,
}

/// It stays until someone has acknowledged it and all is well again.
#[derive(Default)]
struct Trip {
    is_acknowledged: bool,
}

impl Trip {
    fn follow(trip: &mut Option<Self>, trips: bool, is_well: bool, acknowledge: bool) {
        match trip {
            // An acknowledge from before the trip does not count.
            None => *trip = trips.then(Self::default),
            Some(it) => {
                // It counts also while the fault is still there.
                it.is_acknowledged |= acknowledge;
                if it.is_acknowledged && is_well {
                    *trip = None;
                }
            }
        }
    }
}

impl RackProtection {
    /// All compressors have rested for long enough.
    pub fn new(function: &Function) -> Self {
        let watched =
            |sensor, alarm| Some((function.read_if_any(sensor)?, function.write_if_any(alarm)?));
        let compressors = COMPRESSORS.iter().enumerate().filter_map(|(index, it)| {
            Some(Compressor {
                motor: function.write_if_any(it)?,
                oil: watched(OILS[index], OIL_ALARMS[index]),
                heat: watched(MOTORS[index], MOTOR_ALARMS[index]),
            })
        });
        let compressors: Vec<_> = compressors.collect();
        let states = std::array::from_fn(|_| State {
            is_running: false,
            since: f64::INFINITY,
            dry: 0.0,
            oil_trip: None,
            heat_trip: None,
        });
        Self {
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
            oil_delay: function.value("oil-delay"),
            shortest_run: function.value("shortest-run"),
            shortest_rest: function.value("shortest-rest"),
            lowest_speed: function.value("lowest-speed"),
            least_oil: function.value("least-oil"),
            hottest_motor: function.value("hottest-motor"),
            high_trip: None,
            too_low: 0.0,
            has_low_trip: false,
            states,
            compressors,
        }
    }

    fn watch_the_pressures(&mut self, unit: &Unit, acknowledge: bool) {
        let high = unit.number(&self.high_pressure);
        let is_well = high < self.high_release_below;
        Trip::follow(
            &mut self.high_trip,
            high > self.high_above,
            is_well,
            acknowledge,
        );

        let low = unit.number(&self.low_pressure);
        let runs = self.states.iter().any(|it| it.is_running);
        if self.has_low_trip {
            self.has_low_trip = low <= self.low_release_above;
        } else if runs && low < self.low_below {
            self.too_low += unit.interval;
            self.has_low_trip = self.too_low > self.low_delay;
        }
        if self.has_low_trip || !runs || low >= self.low_below {
            self.too_low = 0.0;
        }
    }

    fn watch_the_compressors(&mut self, unit: &Unit, acknowledge: bool) {
        for (compressor, state) in self.compressors.iter().zip(&mut self.states) {
            if let Some((sensor, _)) = &compressor.oil {
                let has_oil = unit.number(sensor) >= self.least_oil;
                state.dry = if has_oil || !state.is_running {
                    0.0
                } else {
                    state.dry + unit.interval
                };
                let trips = state.dry > self.oil_delay;
                Trip::follow(&mut state.oil_trip, trips, has_oil, acknowledge);
            }
            if let Some((sensor, _)) = &compressor.heat {
                let is_hot = unit.number(sensor) > self.hottest_motor;
                Trip::follow(&mut state.heat_trip, is_hot, !is_hot, acknowledge);
            }
        }
    }

    fn hold(&mut self, unit: &mut Unit) {
        let have_all_tripped = self.high_trip.is_some() || self.has_low_trip;
        let compressors = self.compressors.iter().zip(&mut self.states);
        for (index, (Compressor { motor, .. }, state)) in compressors.enumerate() {
            state.since += unit.interval;
            let has_tripped =
                have_all_tripped || state.oil_trip.is_some() || state.heat_trip.is_some();
            let is_asked = unit.asked(motor) > 0.0;
            let may_run = if state.is_running {
                is_asked || state.since < self.shortest_run
            } else {
                is_asked && state.since >= self.shortest_rest
            };
            let runs = may_run && !has_tripped;
            if runs != state.is_running {
                state.is_running = runs;
                state.since = 0.0;
            }
            if runs && !is_asked {
                let speed = if index == 0 { self.lowest_speed } else { 100.0 };
                unit.protect(motor, speed);
            } else if !runs && (has_tripped || state.since < self.shortest_rest) {
                unit.protect(motor, 0.0);
            } else {
                // It runs as asked, or may start whenever someone asks for it.
                unit.end_protection(motor);
            }
        }
    }
}

keep!(RackProtection: high_trip, too_low, has_low_trip, states);
stored!(State: is_running, since, dry, oil_trip, heat_trip);
stored!(Trip: is_acknowledged);

impl Logic for RackProtection {
    fn restart(&mut self) {
        // They have stopped, and nobody knows for how long. Their trips are stored.
        self.too_low = 0.0;
        for state in &mut self.states {
            state.is_running = false;
            state.since = 0.0;
            state.dry = 0.0;
        }
    }

    fn run(&mut self, unit: &mut Unit) {
        let acknowledge = unit.is_on(&self.acknowledge);
        if acknowledge {
            unit.take_back(&self.acknowledge);
        }
        self.watch_the_pressures(unit, acknowledge);
        self.watch_the_compressors(unit, acknowledge);
        self.hold(unit);
        unit.report(&self.high_alarm, self.high_trip.is_some());
        unit.report(&self.low_alarm, self.has_low_trip);
        for (compressor, state) in self.compressors.iter().zip(&self.states) {
            if let Some((_, alarm)) = &compressor.oil {
                unit.report(alarm, state.oil_trip.is_some());
            }
            if let Some((_, alarm)) = &compressor.heat {
                unit.report(alarm, state.heat_trip.is_some());
            }
        }
    }
}
