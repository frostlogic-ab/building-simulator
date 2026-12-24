use std::time::Duration;

use chrono::{Datelike, NaiveDateTime, TimeDelta, Weekday};

use crate::model::moment::stored;

/// The simulated time that passes in one step.
pub const STEP: Duration = Duration::from_millis(500);

/// The number of whole steps in `time`.
pub fn steps_in(time: Duration) -> u64 {
    u64::try_from(time.as_nanos() / STEP.as_nanos()).unwrap_or(u64::MAX)
}

/// A point in simulated time, between two steps.
///
/// It counts steps, so no rounding can build up in a long run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Moment {
    start: NaiveDateTime,
    step: u64,
}

stored!(Moment: start, step);

impl Moment {
    /// `step` steps after the start.
    pub(crate) fn at(start: NaiveDateTime, step: u64) -> Self {
        Self { start, step }
    }

    pub(super) fn next(self) -> Self {
        Self {
            step: self.step + 1,
            ..self
        }
    }

    /// The simulated date and time at which the run started.
    pub fn start(self) -> NaiveDateTime {
        self.start
    }

    /// The number of steps taken since the start.
    pub fn step(self) -> u64 {
        self.step
    }

    /// The simulated seconds since the start.
    pub fn seconds(self) -> f64 {
        self.step as f64 * STEP.as_secs_f64()
    }

    /// The simulated date and time. Every day has 24 hours: there is no summer time.
    ///
    /// # Panics
    /// If the run has lasted for more than 200,000 years.
    pub fn date_time(self) -> NaiveDateTime {
        let step = STEP.as_millis() as i64;
        self.start + TimeDelta::milliseconds(self.step as i64 * step)
    }

    /// The simulated date and time for another program: the milliseconds since
    /// 1970-01-01 00:00, both on the clocks of the building.
    pub(crate) fn milliseconds(self) -> i64 {
        self.date_time().and_utc().timestamp_millis()
    }

    pub fn weekday(self) -> Weekday {
        self.date_time().weekday()
    }
}
