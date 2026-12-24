//! When the building is in use, and when its air handling unit runs for it.
//!
//! Each day of the week has its own hours, or none. The unit has a start time of
//! its own, because in a building that only the supply air heats, the room has to be
//! warm when people come. The unit starts early instead of running through the night
//! with a lower setpoint: while it runs, the outdoor air costs about twice the heat
//! that is lost through the walls and windows, also with heat recovery. Where radiators
//! heat the rooms, the unit can start when people come, and
//! [`rooms`](crate::control::rooms) decides when the rooms get warm.
//!
//! How early depends on how long the unit has been stopped, so a day after closed
//! days can have an earlier start.

use std::borrow::Cow;
use std::fmt;
use std::time::{Duration, SystemTime};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// 1970-01-01 was a Thursday.
const FIRST_DAY: i64 = 3;

/// The hours of a week. A day that is left out is closed.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Schedule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monday: Option<Hours>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuesday: Option<Hours>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wednesday: Option<Hours>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thursday: Option<Hours>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friday: Option<Hours>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saturday: Option<Hours>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunday: Option<Hours>,
}

/// The hours of one day, in seconds after midnight.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "HoursInFile", into = "HoursInFile")]
pub struct Hours {
    unit_start: i64,
    start: i64,
    end: i64,
}

/// The hours of one day. Each time is on a clock on the wall, from `00:00` to `24:00`.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Hours")]
struct HoursInFile {
    /// When the unit starts, so that the room is ready in time.
    unit_start: TimeOfDay,
    /// When people come.
    start: TimeOfDay,
    /// When people leave, and the unit stops.
    end: TimeOfDay,
}

/// For example `07:00`, as seconds after midnight. The last one is `24:00`.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
struct TimeOfDay(i64);

/// What the building is used for at some time.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Period {
    /// Nobody is there, and the unit is stopped.
    Closed,
    /// Nobody is there yet, but the unit runs.
    WarmUp,
    Open,
}

impl Schedule {
    /// What it is at `time`, as a clock on the wall shows it.
    pub fn at(&self, time: SystemTime) -> Period {
        let (day, now) = day_and_seconds(time);
        let hours = self.hours_of(day);
        match hours {
            Some(it) if (it.start..it.end).contains(&now) => Period::Open,
            Some(it) if (it.unit_start..it.start).contains(&now) => Period::WarmUp,
            _ => Period::Closed,
        }
    }

    /// How long it is from `time`, as a clock on the wall shows it, until people come
    /// the next time. `None` when they never do.
    pub fn until_open(&self, time: SystemTime) -> Option<Duration> {
        let (today, now) = day_and_seconds(time);
        // The same day of the next week can be the first one.
        let mut starts = (0..=7).filter_map(|later| {
            let hours = self.hours_of((today + later) % 7)?;
            u64::try_from(later * DAY + hours.start - now).ok()
        });
        starts.next().map(Duration::from_secs)
    }

    /// `day` is from 0 for Monday.
    fn hours_of(&self, day: i64) -> Option<Hours> {
        match day {
            0 => self.monday,
            1 => self.tuesday,
            2 => self.wednesday,
            3 => self.thursday,
            4 => self.friday,
            5 => self.saturday,
            _ => self.sunday,
        }
    }
}

/// The day of the week, from 0 for Monday, and the seconds since its midnight.
fn day_and_seconds(time: SystemTime) -> (i64, i64) {
    let seconds = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => after.as_secs() as i64,
        Err(before) => -(before.duration().as_secs_f64().ceil() as i64),
    };
    let day = (seconds.div_euclid(DAY) + FIRST_DAY).rem_euclid(7);
    (day, seconds.rem_euclid(DAY))
}

impl TryFrom<HoursInFile> for Hours {
    type Error = String;

    fn try_from(hours: HoursInFile) -> Result<Self, String> {
        let HoursInFile {
            unit_start: TimeOfDay(unit_start),
            start: TimeOfDay(start),
            end: TimeOfDay(end),
        } = hours;
        if unit_start > start {
            return Err("unit_start must not be later than start".to_owned());
        }
        if end <= start {
            return Err("end must be later than start".to_owned());
        }
        Ok(Self {
            unit_start,
            start,
            end,
        })
    }
}

impl From<Hours> for HoursInFile {
    fn from(hours: Hours) -> Self {
        Self {
            unit_start: TimeOfDay(hours.unit_start),
            start: TimeOfDay(hours.start),
            end: TimeOfDay(hours.end),
        }
    }
}

impl JsonSchema for Hours {
    fn schema_name() -> Cow<'static, str> {
        HoursInFile::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        HoursInFile::json_schema(generator)
    }
}

impl From<TimeOfDay> for String {
    fn from(TimeOfDay(time): TimeOfDay) -> Self {
        format!("{:02}:{:02}", time / HOUR, time % HOUR / MINUTE)
    }
}

impl JsonSchema for TimeOfDay {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "TimeOfDay".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string" })
    }
}

impl TryFrom<String> for TimeOfDay {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let number = |text: &str| {
            let is_right = text.len() == 2 && text.bytes().all(|it| it.is_ascii_digit());
            is_right.then(|| text.parse::<i64>().ok()).flatten()
        };
        let time = text.split_once(':').and_then(|(hours, minutes)| {
            let minutes = number(minutes).filter(|it| *it < 60)?;
            Some(number(hours)? * HOUR + minutes * MINUTE)
        });
        let time = time.filter(|it| *it <= DAY);
        time.map(Self)
            .ok_or_else(|| format!("{text:?} is not a time such as \"07:00\""))
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Closed => "closed, the unit is stopped",
            Self::WarmUp => "closed, the unit runs to be ready in time",
            Self::Open => "open",
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::*;

    /// 2026-01-12, a Monday.
    const MONDAY: u64 = 1_768_176_000;

    #[track_caller]
    fn schedule(days: Value) -> Schedule {
        serde_json::from_value(days).expect("a schedule")
    }

    #[track_caller]
    fn assert_periods(schedule: &Schedule, expected: &[(u64, u64, u64, Period)]) {
        for &(day, hour, minute, period) in expected {
            let seconds = MONDAY + ((day * 24 + hour) * 60 + minute) * 60;
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
            assert_eq!(schedule.at(time), period, "day {day} at {hour}:{minute}");
            let moment_before = time - Duration::from_millis(1);
            assert_ne!(schedule.at(moment_before), period, "it began earlier");
        }
    }

    #[test]
    fn every_day_has_its_own_hours_and_start_of_the_unit() {
        let schedule = schedule(json!({
            "monday": { "unit_start": "00:00", "start": "07:00", "end": "19:00" },
            "tuesday": { "unit_start": "03:00", "start": "07:00", "end": "19:00" },
            "saturday": { "unit_start": "10:00", "start": "10:00", "end": "24:00" },
        }));
        assert_periods(
            &schedule,
            &[
                (0, 7, 0, Period::Open),
                (0, 19, 0, Period::Closed),
                (1, 3, 0, Period::WarmUp),
                (1, 7, 0, Period::Open),
                (1, 19, 0, Period::Closed),
                (5, 10, 0, Period::Open),
                (6, 0, 0, Period::Closed),
                // The next week.
                (7, 0, 0, Period::WarmUp),
                (7, 7, 0, Period::Open),
            ],
        );
    }

    #[test]
    fn a_week_without_hours_is_closed() {
        let schedule = Schedule::default();
        for hour in 0..7 * 24 {
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(hour * 3600);
            assert_eq!(schedule.at(time), Period::Closed);
            assert_eq!(schedule.until_open(time), None);
        }
    }

    #[test]
    fn the_next_time_that_people_come_can_be_on_another_day() {
        let hours = json!({ "unit_start": "07:00", "start": "07:00", "end": "19:00" });
        let schedule = schedule(json!({ "monday": hours, "friday": hours }));
        for (day, hour, expected) in [
            (0, 5, 2),
            (0, 7, 0),
            // Now it is open, so the next time is on Friday.
            (0, 8, 4 * 24 - 1),
            (3, 23, 8),
            (4, 20, 2 * 24 + 11),
        ] {
            let time =
                SystemTime::UNIX_EPOCH + Duration::from_secs(MONDAY + (day * 24 + hour) * 3600);
            let until = Duration::from_secs(expected * 3600);
            assert_eq!(schedule.until_open(time), Some(until), "day {day}, {hour}");
        }
    }

    #[test]
    fn hours_with_a_mistake_are_refused() {
        for (unit_start, start, end, expected) in [
            ("03:00", "7:00", "19:00", "is not a time"),
            ("03:00", "07:60", "19:00", "is not a time"),
            ("03:00", "07:00", "24:01", "is not a time"),
            ("03:00", "+7:00", "19:00", "is not a time"),
            ("03:00", "19:00", "07:00", "end must be later"),
            ("03:00", "07:00", "07:00", "end must be later"),
            ("08:00", "07:00", "19:00", "unit_start must not be later"),
        ] {
            let hours = json!({ "unit_start": unit_start, "start": start, "end": end });
            let problem = serde_json::from_value::<Hours>(hours).expect_err(expected);
            assert!(problem.to_string().contains(expected), "{problem}");
        }
    }
}
