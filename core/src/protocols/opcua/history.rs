//! Which records a client gets that asks for the history of a point.
//!
//! The standard does not say whether a record at the very end of a range belongs to it. Here it
//! does not, so that two hours that follow each other have no record in common. The first
//! moment of a range belongs to it.

use opcua::types::{DataValue, DateTime, ReadRawModifiedDetails, StatusCode};

/// What someone asks for.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    /// Where to begin. It is the later one of the two when the newest record must come first.
    from: DateTime,
    /// Where to end. `None` when only the number of records says so.
    to: Option<DateTime>,
    newest_first: bool,
    /// How many at a time. `None` for all of them.
    count: Option<usize>,
    /// Also those just outside, so that the client knows the value at both ends.
    with_bounds: bool,
}

impl Range {
    /// # Errors
    /// If it is not clear what is asked for, or if that is something that a log does not have.
    pub fn of(details: &ReadRawModifiedDetails) -> Result<Self, StatusCode> {
        if details.is_read_modified {
            // No record is ever changed.
            return Err(StatusCode::BadHistoryOperationUnsupported);
        }
        let given = |it: DateTime| (!it.is_null()).then_some(it);
        let count = usize::try_from(details.num_values_per_node).unwrap_or(usize::MAX);
        let count = (count > 0).then_some(count);
        // Two of the three must be there.
        let (from, to, newest_first) = match (given(details.start_time), given(details.end_time)) {
            (Some(start), Some(end)) => (start, Some(end), end < start),
            (Some(start), None) if count.is_some() => (start, None, false),
            (None, Some(end)) if count.is_some() => (end, None, true),
            _ => return Err(StatusCode::BadInvalidArgument),
        };
        Ok(Self {
            from,
            to,
            newest_first,
            count,
            with_bounds: details.return_bounds,
        })
    }

    /// Those of `records` that belong to it, in the order in which the client wants them. The
    /// oldest record comes first in `records`.
    pub fn choose(&self, mut records: Vec<DataValue>) -> Vec<DataValue> {
        if self.newest_first {
            records.reverse();
        }
        let time = |it: &DataValue| it.source_timestamp.unwrap_or_else(DateTime::null);
        let is_before = |it: DateTime, other: DateTime| {
            if self.newest_first {
                it > other
            } else {
                it < other
            }
        };
        let first = records.partition_point(|it| is_before(time(it), self.from));
        let end = match self.to {
            // One moment.
            Some(to) if to == self.from => {
                first + usize::from(records.get(first).is_some_and(|it| time(it) == to))
            }
            Some(to) => records.partition_point(|it| is_before(time(it), to)),
            None => records.len(),
        };
        let mut chosen = records[first..end].to_vec();
        if self.with_bounds {
            let none_at = |at| DataValue {
                value: None,
                status: Some(StatusCode::BadBoundNotFound),
                source_timestamp: Some(at),
                server_timestamp: Some(at),
                ..DataValue::default()
            };
            let begins = chosen.first().is_some_and(|it| time(it) == self.from);
            if !begins {
                let bound = first.checked_sub(1).map(|it| records[it].clone());
                chosen.insert(0, bound.unwrap_or_else(|| none_at(self.from)));
            }
            if let Some(to) = self.to
                && !(begins && to == self.from)
            {
                let bound = records.get(end).cloned();
                chosen.push(bound.unwrap_or_else(|| none_at(to)));
            }
        }
        if let (None, Some(count)) = (self.to, self.count) {
            chosen.truncate(count);
        }
        chosen
    }

    /// Takes what fits in one answer from the start of `chosen`, and leaves the rest.
    pub fn next_page(&self, chosen: &mut Vec<DataValue>) -> Vec<DataValue> {
        let size = self.count.unwrap_or(usize::MAX).min(chosen.len());
        let rest = chosen.split_off(size);
        std::mem::replace(chosen, rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `None` when it is not given.
    fn at(minute: Option<u16>) -> DateTime {
        minute.map_or_else(DateTime::null, |it| {
            DateTime::ymd_hms(2026, 1, 12, 8, it, 0)
        })
    }

    fn details(start: Option<u16>, end: Option<u16>, count: u32) -> ReadRawModifiedDetails {
        ReadRawModifiedDetails {
            is_read_modified: false,
            start_time: at(start),
            end_time: at(end),
            num_values_per_node: count,
            return_bounds: false,
        }
    }

    /// The minutes of what is chosen from records at 10, 20, 30 and 40 minutes past eight. One
    /// without a value is negative.
    fn chosen(details: &ReadRawModifiedDetails) -> Vec<i32> {
        let records = [10, 20, 30, 40].map(|minute| DataValue::new_at(1.0, at(Some(minute))));
        let range = Range::of(details).expect("a range");
        let chosen = range.choose(records.to_vec()).into_iter();
        let minutes = chosen.map(|it| {
            let time = it.source_timestamp.expect("a time");
            let minute = ((time.ticks() - at(Some(0)).ticks()) / 600_000_000) as i32;
            if it.value.is_some() { minute } else { -minute }
        });
        minutes.collect()
    }

    #[test]
    fn a_range_has_its_first_moment_and_not_its_last() {
        assert_eq!(chosen(&details(Some(10), Some(30), 0)), [10, 20]);
        assert_eq!(chosen(&details(Some(30), Some(10), 0)), [30, 20]);
        assert_eq!(chosen(&details(Some(20), Some(20), 0)), [20]);
        assert_eq!(chosen(&details(Some(21), Some(29), 0)), [0; 0]);
        assert_eq!(chosen(&details(Some(0), Some(59), 0)), [10, 20, 30, 40]);
    }

    #[test]
    fn a_number_of_records_goes_on_from_the_only_moment() {
        assert_eq!(chosen(&details(Some(15), None, 2)), [20, 30]);
        assert_eq!(chosen(&details(None, Some(30), 2)), [30, 20]);
        for unclear in [
            details(Some(15), None, 0),
            details(None, Some(15), 0),
            details(None, None, 5),
        ] {
            let refused = Range::of(&unclear).map(|_| ());
            assert_eq!(refused, Err(StatusCode::BadInvalidArgument));
        }
    }

    #[test]
    fn bounds_are_the_records_just_outside() {
        let bounded = |start, end, count| {
            chosen(&ReadRawModifiedDetails {
                return_bounds: true,
                ..details(start, end, count)
            })
        };
        assert_eq!(bounded(Some(15), Some(25), 0), [10, 20, 30]);
        assert_eq!(bounded(Some(25), Some(15), 0), [30, 20, 10]);
        assert_eq!(bounded(Some(10), Some(20), 0), [10, 20]);
        assert_eq!(bounded(Some(20), Some(20), 0), [20]);
        // There is nothing before the first one, and nothing after the last.
        assert_eq!(bounded(Some(5), Some(45), 0), [-5, 10, 20, 30, 40, -45]);
        assert_eq!(bounded(Some(15), None, 2), [10, 20]);
    }

    #[test]
    fn a_long_answer_comes_in_pages() {
        let range = Range::of(&details(Some(0), Some(59), 3)).expect("a range");
        let records = [10, 20, 30, 40].map(|minute| DataValue::new_at(1.0, at(Some(minute))));
        let mut rest = range.choose(records.to_vec());
        assert_eq!(range.next_page(&mut rest).len(), 3);
        assert_eq!(range.next_page(&mut rest).len(), 1);
        assert!(rest.is_empty());
    }

    #[test]
    fn nobody_can_ask_for_changed_records() {
        let changed = ReadRawModifiedDetails {
            is_read_modified: true,
            ..details(Some(0), Some(59), 0)
        };
        let refused = Range::of(&changed).map(|_| ());
        assert_eq!(refused, Err(StatusCode::BadHistoryOperationUnsupported));
    }
}
