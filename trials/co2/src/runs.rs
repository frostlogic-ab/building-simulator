//! Runs of the plant, and what comes out of them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bsim_core::clock::STEP;
use bsim_core::physics::balance::Balance;
use bsim_core::physics::refrigerant::Refrigerant;

use crate::plant::{Flows, Plant};
use crate::store::Demand;

const HOUR: f64 = 3600.0;

/// The steps in `hours`.
pub fn steps_in(hours: f64) -> u64 {
    (hours * HOUR / STEP.as_secs_f64()).round() as u64
}

/// What a run found.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub steps: u64,
    /// On average, in W.
    pub flows: Flows,
    /// What the store asked for on average, in W.
    pub wanted_heat: f64,
    pub wanted_boreholes: f64,
    /// Pa, at the compressors.
    pub highest_pressure: f64,
    /// The share of the time with the high pressure above the critical one.
    pub above_critical: f64,
    /// The largest share by which the refrigerant was off from filling a part of the circuit.
    pub largest_error: f64,
    pub small_steps: u64,
    pub refused: u64,
    pub most_small_steps: u32,
    pub time: Duration,
    /// The energy that is missing, as a share of what came in.
    pub imbalance: f64,
    /// Why it stopped, if it did.
    pub problem: Option<String>,
}

impl Outcome {
    /// Averages count with `share`, and everything else adds up.
    pub fn add(&mut self, other: &Self, share: f64) {
        self.steps += other.steps;
        self.flows.add(&other.flows, share);
        self.wanted_heat += other.wanted_heat * share;
        self.wanted_boreholes += other.wanted_boreholes * share;
        self.highest_pressure = self.highest_pressure.max(other.highest_pressure);
        self.above_critical += other.above_critical * share;
        self.largest_error = self.largest_error.max(other.largest_error);
        self.small_steps += other.small_steps;
        self.refused += other.refused;
        self.most_small_steps = self.most_small_steps.max(other.most_small_steps);
        self.time += other.time;
        self.imbalance = self.imbalance.max(other.imbalance);
    }
}

/// A few numbers of the plant that must change smoothly, and how much each changed at most in
/// one step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Smoothness {
    last: Option<[f64; 6]>,
    pub largest: [f64; 6],
}

impl Smoothness {
    pub const NAMES: [&str; 6] = [
        "high pressure, bar",
        "receiver pressure, bar",
        "gas from the compressors, K",
        "after the outdoor cooler, K",
        "liquid before the high pressure valve, K",
        "electricity, kW",
    ];

    pub fn look(&mut self, plant: &Plant) {
        let now = [
            plant.state("discharge").pressure / 1e5,
            plant.receiver().pressure / 1e5,
            plant.state("discharge").temperature,
            plant.state("cooled").temperature,
            plant.state("subcooled").temperature,
            (plant.flows.chilled_power + plant.flows.frozen_power) / 1e3,
        ];
        if let Some(last) = self.last {
            for ((largest, now), last) in self.largest.iter_mut().zip(now).zip(last) {
                *largest = largest.max((now - last).abs());
            }
        }
        self.last = Some(now);
    }
}

/// The outdoor temperature `hour` hours after the start of a sweep from 10 to 35 °C and back, at
/// `speed` K/h.
pub fn swept(hour: f64, speed: f64) -> f64 {
    let way = hour * speed;
    if way <= 25.0 { 10.0 + way } else { 60.0 - way }
}

/// Lets a new plant settle for `settling` hours, then runs it from `from` to `to`, all in hours.
/// `look` sees the plant after each step.
pub fn run(
    refrigerant: &Arc<Refrigerant>,
    heating_return: f64,
    demand: impl Fn(f64) -> Demand,
    settling: f64,
    (from, to): (f64, f64),
    mut look: impl FnMut(f64, &Plant),
) -> Outcome {
    let mut plant = Plant::new(refrigerant, demand(from), heating_return);
    for _ in 0..steps_in(settling) {
        plant.step(demand(from));
    }
    let mut balance = Balance::default();
    balance.record(&plant);
    let steps = steps_in(to - from);
    let share = 1.0 / steps as f64;
    let critical = refrigerant.critical().pressure;
    let mut outcome = Outcome::default();
    for step in 0..steps {
        let hour = from + (step as f64 + 0.5) * STEP.as_secs_f64() / HOUR;
        let wanted = demand(hour);
        let start = Instant::now();
        plant.step(wanted);
        outcome.time += start.elapsed();

        balance.record(&plant);
        let pressure = plant.state("discharge").pressure;
        outcome.steps += 1;
        outcome.flows.add(&plant.flows, share);
        outcome.wanted_heat += wanted.heat * share;
        outcome.wanted_boreholes += wanted.boreholes * share;
        outcome.highest_pressure = outcome.highest_pressure.max(pressure);
        if pressure > critical {
            outcome.above_critical += share;
        }
        outcome.largest_error = outcome.largest_error.max(plant.circuit.error());
        let small = plant.circuit.small_steps();
        outcome.small_steps += u64::from(small.taken);
        outcome.refused += u64::from(small.refused);
        outcome.most_small_steps = outcome.most_small_steps.max(small.taken + small.refused);
        if let Some(problem) = plant.problem() {
            outcome.problem = Some(format!("at hour {hour:.3}: {problem}"));
            return outcome;
        }
        look(hour, &plant);
    }
    // Without a tolerance it reports even the smallest difference.
    let all = balance.check(0.0).err().unwrap_or_default();
    if let Some(all) = all.iter().find(|it| it.part.is_none()) {
        outcome.imbalance = (all.missing() / all.heat_in).abs();
    }
    if let Err(wrong) = balance.check(ALLOWED_IMBALANCE) {
        let wrong: Vec<_> = wrong.iter().map(ToString::to_string).collect();
        outcome.problem = Some(format!("the heat does not add up: {}", wrong.join("; ")));
    }
    outcome
}

/// As a share of the heat that passed. The card asks for 0.005.
const ALLOWED_IMBALANCE: f64 = 0.001;
