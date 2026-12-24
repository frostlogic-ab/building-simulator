use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use chrono::NaiveDateTime;

use super::spec::PointId;
use super::view::Readings;
use crate::clock::{Moment, steps_in};
use crate::model::Id;
use crate::model::values::{Value, ValueKind};

/// The simulated time from one record to the next.
pub const LOG_INTERVAL: Duration = Duration::from_secs(60);

/// How many records a log keeps: those of a day. The oldest makes room for a new one.
pub const LOG_LENGTH: usize = 24 * 60;

/// What each device remembers of its own points. As the network, a device knows only what is
/// commanded and measured.
///
/// The records are taken in the step, so that they are complete at any speed.
#[derive(Clone, Debug, Default)]
pub struct TrendLogs {
    logs: BTreeMap<PointId, TrendLog>,
}

/// The log of one point.
#[derive(Clone, Debug)]
pub struct TrendLog {
    kind: ValueKind,
    records: VecDeque<Record>,
    /// How many there have ever been.
    total: u64,
}

/// What a point showed at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    /// The simulated date and time.
    pub at: NaiveDateTime,
    pub value: Value,
    /// Whether it was an actuator that did not follow the network.
    pub is_overridden: bool,
}

impl TrendLogs {
    /// `None` when nothing of the point has been logged yet.
    pub fn get(&self, point: &PointId) -> Option<&TrendLog> {
        self.logs.get(point)
    }

    /// Makes a record of every point, if it is time for one. A device that `is_silent` does
    /// not work, so its logs have a gap then.
    pub(crate) fn take(
        &mut self,
        now: Moment,
        readings: Readings<'_>,
        is_silent: impl Fn(&Id) -> bool,
    ) {
        if !now.step().is_multiple_of(steps_in(LOG_INTERVAL)) {
            return;
        }
        for (device, reading) in readings.iter() {
            if is_silent(device) {
                continue;
            }
            let Some(value) = reading.shown() else {
                continue;
            };
            let kind = &reading.spec.kind;
            let id = PointId::new(device.clone(), reading.spec.id.clone());
            let log = self.logs.entry(id).or_insert_with(|| TrendLog::new(kind));
            log.add(
                kind,
                Record {
                    at: now.date_time(),
                    value,
                    is_overridden: reading.is_overridden(),
                },
            );
        }
    }
}

impl TrendLog {
    fn new(kind: &ValueKind) -> Self {
        Self {
            kind: kind.clone(),
            records: VecDeque::new(),
            total: 0,
        }
    }

    fn add(&mut self, kind: &ValueKind, record: Record) {
        // Its type can have changed, so that the old values mean something else.
        if self.kind != *kind {
            self.kind = kind.clone();
            self.records.clear();
        }
        if self.records.len() == LOG_LENGTH {
            self.records.pop_front();
        }
        self.records.push_back(record);
        self.total += 1;
    }

    /// How many records there have ever been.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Those that are kept, for someone who has seen the first `seen` of all that there have
    /// ever been. The oldest comes first.
    pub fn since(&self, seen: u64) -> impl Iterator<Item = &Record> {
        let new = self.total.saturating_sub(seen);
        let new = usize::try_from(new).unwrap_or(usize::MAX);
        let known = self.records.len().saturating_sub(new);
        self.records.range(known..)
    }
}
