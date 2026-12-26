//! People, lighting and equipment in a room through the day.
//!
//! A room is in use at the hours of its [`Week`]. The people who work there are then
//! in it, and its lighting and equipment run. The rest of the time nobody is there,
//! and only what is never switched off runs.
//!
//! A room without such hours has no lighting and no equipment, and nobody in it
//! until someone sets a number of people. They are then there all the time.
//!
//! The sizes come from the settings of the room, with the values for offices from
//! Sveby and SBUF (user data for energy calculations in offices, 2010) in the
//! building file.

use chrono::{Datelike, NaiveDateTime, Timelike};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::room::Room;
use super::values::Value;

/// The heat from one person in W, where the room does not say another (Sveby, see
/// above). All of it warms the room: the heat in the moisture is not counted.
const HEAT_PER_PERSON: f64 = 108.0;
/// The CO₂ that a person who sits breathes out, in l/h (The Engineering ToolBox:
/// 0.02 m³/h).
const CO2_PER_PERSON: f64 = 20.0;
/// The moisture from one person in g/h. Assumption: someone who sits in an office at
/// about 21 °C gives off some 35 W with it.
const MOISTURE_PER_PERSON: f64 = 50.0;
/// The part of the lighting and equipment together that is lighting. Assumption:
/// Sveby gives only the sum.
const LIGHTING: f64 = 0.5;

/// The hours at which a room is in use. A day that is left out is closed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Week {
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

/// The hours of one day.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(try_from = "HoursInFile", into = "HoursInFile")]
#[schemars(with = "HoursInFile")]
pub struct Hours {
    start: TimeOfDay,
    end: TimeOfDay,
}

/// The hours of one day. Each time is on a clock on the wall, from `00:00` to `24:00`.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Hours")]
struct HoursInFile {
    /// When people come, for example `07:00`.
    start: TimeOfDay,
    /// When they leave.
    end: TimeOfDay,
}

/// What a clock on the wall shows, from `00:00` to `24:00`.
#[derive(
    Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
struct TimeOfDay(/* In minutes after midnight. */ u32);

impl TryFrom<HoursInFile> for Hours {
    type Error = &'static str;

    fn try_from(HoursInFile { start, end }: HoursInFile) -> Result<Self, Self::Error> {
        if start < end {
            Ok(Self { start, end })
        } else {
            Err("the end must be later than the start")
        }
    }
}

impl Hours {
    /// Whether they begin and end within `other`.
    pub(super) fn are_within(&self, other: &Self) -> bool {
        self.start >= other.start && self.end <= other.end
    }

    /// The start and the end, as in a file.
    pub(super) fn as_texts(&self) -> (String, String) {
        (self.start.into(), self.end.into())
    }
}

impl From<Hours> for HoursInFile {
    fn from(Hours { start, end }: Hours) -> Self {
        Self { start, end }
    }
}

impl TryFrom<String> for TimeOfDay {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let two_digits = |it: &str| {
            let is_right = it.len() == 2 && it.bytes().all(|it| it.is_ascii_digit());
            is_right.then(|| it.parse::<u32>().ok()).flatten()
        };
        let parts = text.split_once(':');
        let parts = parts.and_then(|(hour, minute)| Some((two_digits(hour)?, two_digits(minute)?)));
        match parts {
            Some((hour, minute)) if minute < 60 && hour * 60 + minute <= 24 * 60 => {
                Ok(Self(hour * 60 + minute))
            }
            _ => Err(format!(
                "\"{text}\" is not a time from 00:00 to 24:00, for example 07:00"
            )),
        }
    }
}

impl From<TimeOfDay> for String {
    fn from(TimeOfDay(minutes): TimeOfDay) -> Self {
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

impl Week {
    /// Whether the room is in use at this time, as a clock on the wall shows it.
    pub fn is_in_use(&self, time: NaiveDateTime) -> bool {
        let days = [
            self.monday,
            self.tuesday,
            self.wednesday,
            self.thursday,
            self.friday,
            self.saturday,
            self.sunday,
        ];
        let minute = time.hour() * 60 + time.minute();
        days[time.weekday().num_days_from_monday() as usize]
            .is_some_and(|it| (it.start.0..it.end.0).contains(&minute))
    }
}

/// How a room is used.
#[derive(Clone, Debug, PartialEq)]
pub struct Occupancy {
    in_use: Option<Week>,
    /// W
    heat_per_person: f64,
    /// Lighting and equipment, in W.
    running: f64,
    /// The same when the room is not in use.
    left_on: f64,
    /// From cooking and washing while the room is in use, in kg/s.
    moisture: f64,
}

/// What is in a room at one time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InRoom {
    /// How many people are there.
    pub people: f64,
    /// The heat from all of them, in W.
    pub heat_from_people: f64,
    /// The CO₂ from all of them, in m³/s.
    pub co2: f64,
    /// The moisture from all of them, and from cooking and washing, in kg/s.
    pub moisture: f64,
    /// W
    pub lighting: f64,
    /// Office equipment, in W.
    pub equipment: f64,
}

impl Occupancy {
    pub fn of(room: &Room) -> Self {
        let area = room.floor_area();
        let watts = |id| match room.in_use {
            Some(_) => setting(room, id).unwrap_or(0.0) * area,
            None => 0.0,
        };
        Self {
            in_use: room.in_use,
            heat_per_person: setting(room, "heat-per-person").unwrap_or(HEAT_PER_PERSON),
            running: watts("lighting-and-equipment-in-use"),
            left_on: watts("lighting-and-equipment-not-in-use"),
            moisture: match room.in_use {
                Some(_) => setting(room, "moisture-in-use").unwrap_or(0.0) / 1000.0 / 3600.0,
                None => 0.0,
            },
        }
    }

    /// What is there at `time`, when `people` work in the room.
    pub fn at(&self, time: NaiveDateTime, people: f64) -> InRoom {
        let is_in_use = self.in_use.is_none_or(|it| it.is_in_use(time));
        let people = if is_in_use { people } else { 0.0 };
        let electricity = if is_in_use {
            self.running
        } else {
            self.left_on
        };
        InRoom {
            people,
            heat_from_people: people * self.heat_per_person,
            co2: people * CO2_PER_PERSON / 1000.0 / 3600.0,
            moisture: people * MOISTURE_PER_PERSON / 1000.0 / 3600.0
                + if is_in_use { self.moisture } else { 0.0 },
            lighting: electricity * LIGHTING,
            equipment: electricity * (1.0 - LIGHTING),
        }
    }
}

impl Room {
    /// In m².
    pub fn floor_area(&self) -> f64 {
        self.size.width_m * self.size.depth_m
    }

    /// How many people the room is planned for. A room without hours of use has
    /// none.
    pub fn planned_people(&self) -> f64 {
        match (self.in_use, setting(self, "area-per-person")) {
            (Some(_), Some(area)) => (self.floor_area() / area).round().min(self.most_people()),
            _ => 0.0,
        }
    }

    /// How many people it can be set to: one for each m².
    pub fn most_people(&self) -> f64 {
        self.floor_area().ceil()
    }
}

fn setting(room: &Room, id: &str) -> Option<f64> {
    match room.settings.get(id)?.value {
        Value::Number(number) => Some(number),
        Value::Switch(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        let day = NaiveDate::from_ymd_opt(2026, 1, day).expect("a date");
        day.and_hms_opt(hour, minute, 0).expect("a time")
    }

    fn week(json: &str) -> Result<Week, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }

    #[test]
    fn a_room_is_in_use_from_the_start_until_just_before_the_end() {
        let week = week(r#"{ "monday": { "start": "07:00", "end": "19:00" } }"#).expect("a week");
        // 2026-01-12 is a Monday.
        for (time, expected) in [
            (at(12, 6, 59), false),
            (at(12, 7, 0), true),
            (at(12, 18, 59), true),
            (at(12, 19, 0), false),
            (at(13, 12, 0), false),
        ] {
            assert_eq!(week.is_in_use(time), expected, "{time}");
        }
    }

    #[test]
    fn hours_are_read_and_written_the_same_way() {
        let text = r#"{"sunday":{"start":"00:00","end":"24:00"}}"#;
        let week = week(text).expect("a week");
        assert_eq!(serde_json::to_string(&week).expect("text"), text);
        assert!(week.is_in_use(at(11, 23, 59)));
    }

    #[test]
    fn impossible_hours_are_refused() {
        for (start, end) in [
            ("7:00", "19:00"),
            ("07:60", "19:00"),
            ("07:00", "24:01"),
            ("+7:00", "19:00"),
            ("19:00", "07:00"),
        ] {
            let json = format!(r#"{{ "friday": {{ "start": "{start}", "end": "{end}" }} }}"#);
            assert!(week(&json).is_err(), "{json}");
        }
    }
}
