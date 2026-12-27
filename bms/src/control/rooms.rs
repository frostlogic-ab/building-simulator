//! Gives every room its setpoint: the usual one by day, and a lower one at night. A room with
//! cooling has one for that too, which is the same day and night.
//!
//! The room units hold their rooms at the setpoint with the radiators and the chilled beams. The BMS only
//! tells them what it is, and again early enough before people come that the rooms are
//! warm by then.

use std::fmt;
use std::time::{Duration, SystemTime};

use schemars::JsonSchema;
use serde::Serialize;

use super::decide;
use crate::config::PointId;
use crate::points::{Points, Value};
use crate::schedule::{Period, Schedule};

/// The rooms, and what is the same for all of them.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomsSettings {
    pub rooms: Vec<Room>,
    /// How much warmer every room should be than its own setpoint says, in K.
    pub shift: f64,
    /// How much colder a room may be while nobody is there, in K.
    pub night_setback: f64,
    /// How long before people come the rooms get their setpoint of the day.
    pub warm_up: Duration,
}

/// A room with a room unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    /// What a person calls it.
    pub name: String,
    pub temperature: PointId,
    /// Where the room unit takes the setpoint.
    pub setpoint: PointId,
    /// How warm it should be by day, in °C, before the shift.
    pub warm: f64,
    /// `None` when the BMS leaves the cooling of the room as it is, or when it has none.
    pub cooling: Option<CoolingSetpoint>,
    /// If people work there. A room without them, such as a plant room, has the same
    /// setpoint day and night, and the supply air does not follow it.
    pub is_occupied: bool,
}

/// How warm a room may get before it is cooled.
#[derive(Clone, Debug, PartialEq)]
pub struct CoolingSetpoint {
    /// Where the room unit takes it.
    pub setpoint: PointId,
    /// °C.
    pub cool: f64,
}

/// Which setpoints the rooms have now.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "RoomsMode")]
pub enum Mode {
    /// Nobody is there, and the rooms may be colder.
    Night,
    /// Nobody is there yet, but the rooms have the setpoints of the day.
    WarmUp,
    Day,
}

impl RoomsSettings {
    /// What it is at `time`, as a clock on the wall shows it.
    pub fn mode_at(&self, schedule: &Schedule, time: SystemTime) -> Mode {
        if schedule.at(time) == Period::Open {
            Mode::Day
        } else if schedule
            .until_open(time)
            .is_some_and(|it| it <= self.warm_up)
        {
            Mode::WarmUp
        } else {
            Mode::Night
        }
    }

    /// How warm `room` should be, in °C.
    pub fn setpoint(&self, room: &Room, mode: Mode) -> f64 {
        let is_lower = mode == Mode::Night && room.is_occupied;
        let setback = if is_lower { self.night_setback } else { 0.0 };
        room.warm + self.shift - setback
    }
}

/// Tells every room unit its setpoint, if that has changed.
pub fn run(settings: &RoomsSettings, mode: Mode, points: &mut Points) {
    for room in &settings.rooms {
        let setpoint = settings.setpoint(room, mode);
        decide(points, &room.setpoint, Value::Number(setpoint));
        if let Some(it) = &room.cooling {
            decide(points, &it.setpoint, Value::Number(it.cool));
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Night => "lower setpoints for the night",
            Self::WarmUp => "setpoints of the day, to be warm in time",
            Self::Day => "setpoints of the day",
        })
    }
}
