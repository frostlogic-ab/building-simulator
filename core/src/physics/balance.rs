//! Heat in, heat out and heat stored must add up.
//!
//! Every part that holds or moves heat describes each step in a [`HeatReport`].
//! A [`Balance`] adds the reports up over a run and checks two things:
//!
//! - **Each part:** what went in, less what went out, is now stored in it.
//! - **The whole building:** the same, for the heat that crossed its boundary.
//!   This finds heat that leaves one part and never arrives in the next.

use std::collections::BTreeMap;
use std::fmt;

use crate::clock::STEP;

/// How much may be missing, as a share of the heat that passed: 0.5%.
pub const TOLERANCE: f64 = 0.005;

/// Stored heat is a large number that changes little, so its last digits are
/// rounded. This share of it never counts as missing.
const ROUNDING: f64 = 1e-9;

/// Something with parts that hold or move heat.
pub trait Balanced {
    /// One report for each part, about the step that was just taken.
    fn heat_reports(&self) -> Vec<HeatReport>;
}

/// Where heat comes from or goes to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    /// Another part of the building, which must report the same flow.
    Part,
    /// Outside the building, for example the outdoor air, the district heating
    /// or the electricity supply.
    Outside,
}

/// What one part did in one step.
///
/// Air and water carry heat with them. Count it from 0 °C in every part, or the
/// flows between parts do not match.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatReport {
    part: String,
    stored: f64,
    with_parts: Flows,
    with_outside: Flows,
    electricity: f64,
}

impl HeatReport {
    /// `part` is a name that no other part has. `stored` is the heat in it after
    /// the step, in J. It may be counted from any temperature, as long as it is
    /// always the same one.
    pub fn new(part: impl Into<String>, stored: f64) -> Self {
        Self {
            part: part.into(),
            stored,
            with_parts: Flows::default(),
            with_outside: Flows::default(),
            electricity: 0.0,
        }
    }

    /// The name of the part.
    pub fn part(&self) -> &str {
        &self.part
    }

    /// The heat that came from outside the building in this step, less what went
    /// there, in W.
    pub fn from_outside(&self) -> f64 {
        self.with_outside.heat_in - self.with_outside.heat_out
    }

    /// How much of the heat that came in was electricity, in W.
    pub fn electricity(&self) -> f64 {
        self.electricity
    }

    /// Adds electricity that the part uses, in W, all of which becomes heat in it.
    pub fn electricity_in(self, from: Side, watts: f64) -> Self {
        Self {
            electricity: self.electricity + watts,
            ..self.heat_in(from, watts)
        }
    }

    /// Adds a flow into the part, in W on average over the step. A flow below
    /// zero goes out.
    pub fn heat_in(mut self, from: Side, watts: f64) -> Self {
        let flows = match from {
            Side::Part => &mut self.with_parts,
            Side::Outside => &mut self.with_outside,
        };
        if watts < 0.0 {
            flows.heat_out -= watts;
        } else {
            flows.heat_in += watts;
        }
        self
    }

    /// Adds a flow out of the part, in W on average over the step. A flow below
    /// zero goes in.
    pub fn heat_out(self, to: Side, watts: f64) -> Self {
        self.heat_in(to, -watts)
    }
}

/// The heat reports of a run, added up.
#[derive(Clone, Debug, Default)]
pub struct Balance {
    parts: BTreeMap<String, Total>,
}

/// What one part did so far, in J.
#[derive(Clone, Copy, Debug)]
struct Total {
    with_parts: Flows,
    with_outside: Flows,
    stored_first: f64,
    stored_now: f64,
}

impl Balance {
    /// Adds the step that was just taken. Call it once before the first step
    /// too: the first report of a part only tells how much heat it starts with.
    pub fn record(&mut self, balanced: &impl Balanced) {
        for report in balanced.heat_reports() {
            if let Some(total) = self.parts.get_mut(&report.part) {
                let time = STEP.as_secs_f64();
                total.with_parts.add(report.with_parts, time);
                total.with_outside.add(report.with_outside, time);
                total.stored_now = report.stored;
            } else {
                let first = Total {
                    with_parts: Flows::default(),
                    with_outside: Flows::default(),
                    stored_first: report.stored,
                    stored_now: report.stored,
                };
                self.parts.insert(report.part, first);
            }
        }
    }

    /// What the whole building did, whether it adds up or not.
    pub fn of_building(&self) -> Imbalance {
        let mut building = Sum::default();
        for total in self.parts.values() {
            building.flows.add(total.with_outside, 1.0);
            building.add_stored(total);
        }
        building.as_imbalance(None)
    }

    /// Fails with every part that does not add up, and last with the whole
    /// building if that does not. `tolerance` is a share of the heat that
    /// passed, normally [`TOLERANCE`].
    pub fn check(&self, tolerance: f64) -> Result<(), Vec<Imbalance>> {
        let mut wrong = Vec::new();
        let mut building = Sum::default();
        for (name, total) in &self.parts {
            let mut part = Sum::default();
            part.flows.add(total.with_parts, 1.0);
            part.flows.add(total.with_outside, 1.0);
            part.add_stored(total);
            wrong.extend(part.imbalance(Some(name), tolerance));

            building.flows.add(total.with_outside, 1.0);
            building.add_stored(total);
        }
        wrong.extend(building.imbalance(None, tolerance));
        if wrong.is_empty() { Ok(()) } else { Err(wrong) }
    }
}

/// Heat in and out, in W in a report and in J in a sum.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Flows {
    heat_in: f64,
    heat_out: f64,
}

impl Flows {
    fn add(&mut self, other: Self, times: f64) {
        self.heat_in += other.heat_in * times;
        self.heat_out += other.heat_out * times;
    }
}

/// What has to add up for one part or for the whole building, in J.
#[derive(Default)]
struct Sum {
    flows: Flows,
    /// How much more is stored now than at the start.
    stored: f64,
    /// The size of the numbers that `stored` is the difference of.
    stored_size: f64,
}

impl Sum {
    fn add_stored(&mut self, total: &Total) {
        self.stored += total.stored_now - total.stored_first;
        self.stored_size += total.stored_now.abs().max(total.stored_first.abs());
    }

    fn as_imbalance(&self, part: Option<&String>) -> Imbalance {
        Imbalance {
            part: part.cloned(),
            heat_in: self.flows.heat_in,
            heat_out: self.flows.heat_out,
            stored: self.stored,
        }
    }

    fn imbalance(&self, part: Option<&String>, tolerance: f64) -> Option<Imbalance> {
        let imbalance = self.as_imbalance(part);
        let allowed = tolerance * imbalance.passed() + ROUNDING * self.stored_size;
        // Written so that a NaN does not fit.
        let fits = imbalance.missing().abs() <= allowed;
        (!fits).then_some(imbalance)
    }
}

/// A part, or the whole building, where the heat does not add up. All in J.
#[derive(Clone, Debug, PartialEq)]
pub struct Imbalance {
    /// `None` for the whole building.
    pub part: Option<String>,
    pub heat_in: f64,
    pub heat_out: f64,
    /// How much more is stored than at the start.
    pub stored: f64,
}

impl Imbalance {
    /// The heat that was lost on the way. Below zero, it came from nowhere.
    pub fn missing(&self) -> f64 {
        self.heat_in - self.heat_out - self.stored
    }

    /// The missing heat, as a share of the heat that passed.
    pub fn share(&self) -> f64 {
        self.missing().abs() / self.passed()
    }

    /// The heat that passed, which the missing heat is compared with.
    pub fn passed(&self) -> f64 {
        self.heat_in.max(self.heat_out).max(self.stored.abs())
    }
}

impl fmt::Display for Imbalance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let missing = self.missing();
        let part = self.part.as_deref().unwrap_or("the whole building");
        let fate = if missing < 0.0 {
            "came from nowhere"
        } else {
            "went missing"
        };
        write!(
            f,
            "{part}: {:.3} kJ in, {:.3} kJ out, {:.3} kJ more stored: {:.3} kJ ({:.2}%) {fate}",
            self.heat_in / 1000.0,
            self.heat_out / 1000.0,
            self.stored / 1000.0,
            missing.abs() / 1000.0,
            self.share() * 100.0,
        )
    }
}

impl std::error::Error for Imbalance {}
