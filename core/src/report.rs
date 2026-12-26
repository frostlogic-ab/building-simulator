//! What a run was like, for a test of a whole building: whether the heat adds up, and how
//! warm each room was in each hour.
//!
//! It looks at every step, so it does not depend on the speed of the computer.

use chrono::{NaiveDateTime, TimeDelta};
use serde::Serialize;

use crate::clock::{Moment, STEP};
use crate::model::Id;
use crate::physics::balance::{Balance, TOLERANCE};
use crate::simulation::Simulation;

const J_PER_KWH: f64 = 3.6e6;

/// A report about a run that goes on.
pub struct Reporter {
    first: Moment,
    now: Moment,
    balance: Balance,
    /// In J. `None` in a building without an electricity supply.
    electricity: Option<f64>,
    rooms: Vec<Room>,
}

/// A report about a run that is over.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    /// The simulated date and time of the start and the end.
    pub from: NaiveDateTime,
    pub to: NaiveDateTime,
    pub steps: u64,
    /// The real time that the steps took, in seconds. With a BMS, also what it did.
    pub took_s: f64,
    pub energy: Energy,
    pub rooms: Vec<Room>,
}

/// The heat that crossed the boundary of the building, in kWh.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Energy {
    pub in_kwh: f64,
    pub out_kwh: f64,
    /// How much more is stored at the end than at the start.
    pub stored_kwh: f64,
    /// How much of the heat that came in was electricity from the supply of the building.
    /// `None` when that has none, so that nobody measures it.
    pub electricity_kwh: Option<f64>,
    /// What went missing. Below zero, it came from nowhere.
    pub missing_kwh: f64,
    /// The same, as a share of the heat that passed.
    pub missing_percent: f64,
    /// How much may be missing.
    pub allowed_percent: f64,
    /// A sentence for each part, and for the whole building, where too much is missing.
    pub wrong: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Room {
    pub id: Id,
    pub name: String,
    /// The oldest first. The last one can be shorter.
    pub hours: Vec<Hour>,
}

/// An hour from the start of the run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hour {
    pub from: NaiveDateTime,
    /// The true temperature of the air, on average, in °C.
    pub mean_c: f64,
    #[serde(skip)]
    steps: u32,
}

impl Reporter {
    /// About a run that begins now.
    pub fn new(now: Moment, simulation: &Simulation) -> Self {
        let mut balance = Balance::default();
        balance.record(simulation);
        let rooms = simulation.building().rooms().iter().map(|it| Room {
            id: it.id.clone(),
            name: it.name.clone(),
            hours: Vec::new(),
        });
        Self {
            first: now,
            now,
            balance,
            electricity: simulation.electricity_supplied().map(|_| 0.0),
            rooms: rooms.collect(),
        }
    }

    /// Adds the step that was just taken, which has ended `now`.
    pub fn record(&mut self, now: Moment, simulation: &Simulation) {
        self.balance.record(simulation);
        if let (Some(sum), Some(power)) = (&mut self.electricity, simulation.electricity_supplied())
        {
            *sum += power * STEP.as_secs_f64();
        }
        let begun = self.now.date_time() - self.first.date_time();
        let hour = self.first.date_time() + TimeDelta::hours(begun.num_hours());
        for state in simulation.rooms() {
            let mut rooms = self.rooms.iter_mut();
            if let Some(room) = rooms.find(|it| it.id == *state.id) {
                room.add(hour, state.temperature);
            }
        }
        self.now = now;
    }

    /// `took_s` is the real time that it all took.
    pub fn finish(self, took_s: f64) -> Report {
        let building = self.balance.of_building();
        let wrong = self.balance.check(TOLERANCE).err().unwrap_or_default();
        let passed = building.passed();
        let share = if passed == 0.0 {
            0.0
        } else {
            building.missing() / passed
        };
        Report {
            from: self.first.date_time(),
            to: self.now.date_time(),
            steps: self.now.step() - self.first.step(),
            took_s,
            energy: Energy {
                in_kwh: building.heat_in / J_PER_KWH,
                out_kwh: building.heat_out / J_PER_KWH,
                stored_kwh: building.stored / J_PER_KWH,
                electricity_kwh: self.electricity.map(|it| it / J_PER_KWH),
                missing_kwh: building.missing() / J_PER_KWH,
                missing_percent: share * 100.0,
                allowed_percent: TOLERANCE * 100.0,
                wrong: wrong.iter().map(ToString::to_string).collect(),
            },
            rooms: self.rooms,
        }
    }
}

impl Room {
    fn add(&mut self, from: NaiveDateTime, temperature: f64) {
        match self.hours.last_mut() {
            Some(hour) if hour.from == from => {
                hour.steps += 1;
                hour.mean_c += (temperature - hour.mean_c) / f64::from(hour.steps);
            }
            _ => self.hours.push(Hour {
                from,
                mean_c: temperature,
                steps: 1,
            }),
        }
    }
}
