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
    /// How often the run has gone back to an earlier moment.
    returns: u64,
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

    /// Puts back the records that there were in `earlier`, because the run has gone back to
    /// that moment. The numbers of the records go on, so that whoever has read the others
    /// does not miss those that come now.
    pub(crate) fn go_back_to(&mut self, earlier: &Self) {
        let mut logs = earlier.logs.clone();
        for (point, log) in &mut logs {
            if let Some(it) = self.logs.get(point) {
                log.total = log.total.max(it.total);
                log.returns = it.returns + 1;
            }
        }
        self.logs = logs;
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
            returns: 0,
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

    /// How often the run has gone back to an earlier moment. When that is another number,
    /// some of the records that were seen are not there any more.
    pub fn returns(&self) -> u64 {
        self.returns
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{Clock, Mode, Simulated};
    use crate::model::values::ValueSpec;
    use crate::points::{Kind, PointSpec, Points};
    use crate::random::Random;

    /// Nothing but the logs. The device is silent during the second minute.
    struct Logged {
        points: Points,
        logs: TrendLogs,
    }

    impl Simulated for Logged {
        type Command = Points;

        fn apply(&mut self, _: Moment, _: u64, points: Points) {
            self.points = points;
        }

        fn step(&mut self, now: Moment, _: &mut Random) {
            let is_silent = (60.0..120.0).contains(&now.seconds());
            self.logs.take(now, self.points.readings(), |_| is_silent);
        }
    }

    fn unit_with(mode: ValueSpec, first: Value) -> Points {
        let mut points = Points::default();
        let unit = Id::try_from("unit-1".to_owned()).expect("an id");
        points.add(unit, PointSpec::new(mode, Kind::Setpoint), first);
        points
    }

    fn minutes_and_values(log: &TrendLog, seen: u64) -> Vec<(f64, Value)> {
        let start = NaiveDateTime::default();
        let records = log.since(seen);
        let read = records.map(|it| ((it.at - start).as_seconds_f64() / 60.0, it.value));
        read.collect()
    }

    #[test]
    fn a_log_that_goes_back_loses_its_last_records_but_not_their_numbers() {
        let point: PointId = "unit-1/mode".parse().expect("a point");
        let on = Value::Switch(true);
        let points = unit_with(ValueSpec::switch("mode"), on);
        let mut logs = TrendLogs::default();
        let take = |logs: &mut TrendLogs, minute: u64| {
            let now = Moment::at(NaiveDateTime::default(), minute * steps_in(LOG_INTERVAL));
            logs.take(now, points.readings(), |_| false);
        };
        take(&mut logs, 0);
        let earlier = logs.clone();
        take(&mut logs, 1);
        take(&mut logs, 2);
        logs.go_back_to(&earlier);
        let log = logs.get(&point).expect("a log");
        assert_eq!(minutes_and_values(log, 0), [(0.0, on)]);
        assert_eq!((log.total(), log.returns()), (3, 1));

        // Whoever has read three gets the next one.
        take(&mut logs, 1);
        let log = logs.get(&point).expect("a log");
        assert_eq!(minutes_and_values(log, 3), [(1.0, on)]);
        logs.go_back_to(&earlier);
        assert_eq!(logs.get(&point).map(TrendLog::returns), Some(2));
    }

    #[test]
    fn a_log_has_a_gap_and_starts_over_when_the_point_is_another_one() {
        let point: PointId = "unit-1/mode".parse().expect("a point");
        let on = Value::Switch(true);
        let logged = Logged {
            points: unit_with(ValueSpec::switch("mode"), on),
            logs: TrendLogs::default(),
        };
        let mut clock = Clock::new(logged, NaiveDateTime::default(), 1);
        clock.control().set_mode(Mode::Batch);
        let minutes = |count: u32| steps_in(count * LOG_INTERVAL);
        clock.run_until(minutes(4));
        let log = clock.simulated().logs.get(&point).expect("a log");
        assert_eq!(
            minutes_and_values(log, 0),
            [(0.0, on), (2.0, on), (3.0, on)]
        );
        assert_eq!(minutes_and_values(log, 2), [(3.0, on)]);
        assert_eq!(minutes_and_values(log, 3), []);

        let number = ValueSpec::number("mode", "%", 0.0, 100.0);
        clock.control().send(unit_with(number, Value::Number(5.0)));
        clock.run_until(minutes(5));
        let log = clock.simulated().logs.get(&point).expect("a log");
        // The numbers of the records go on, for whoever has read the others.
        assert_eq!(
            (minutes_and_values(log, 0), log.total()),
            (vec![(4.0, Value::Number(5.0))], 4)
        );
    }
}
