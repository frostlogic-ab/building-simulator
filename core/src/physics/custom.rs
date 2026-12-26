//! A part whose physics is calculated by a program of your own.
//!
//! The program says how much electricity the part uses and how much heat it gives.
//! This file makes sure that the building stays honest about it:
//!
//! - **Its limits.** Air and water leave no colder and no warmer than the part can
//!   make them. Without any flow, they take no heat at all.
//! - **The energy balance.** What the part takes in and does not give is stored in
//!   it. The store is kept here, not in the program, and holds only as much as the part
//!   is built for. Heat that is given from an empty store came from nowhere, and heat
//!   that is put in a full one went missing. The [`HeatReport`] of the part then does
//!   not add up, and [`CustomPart::missing`] tells the program and its owner.

use serde_json::{Value as Json, json};

use super::balance::{HeatReport, Side, TOLERANCE};
use super::powered::PoweredBy;
use crate::clock::STEP;
use crate::model::moment::{Keep, Stored, field};

/// Over how long what is missing is looked at, in s. What happened long before counts
/// less and less, so a mistake that is corrected is forgotten.
const WINDOW: f64 = 3600.0;

/// So much may be missing for as long as that, in W, for what a program rounds.
const ROUNDING: f64 = 1.0;

/// A flow below this takes no heat, in W/K. It is about 1 ml/s of air.
const STILL: f64 = 1e-3;

/// What a part is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomSize {
    /// The most electricity that it can use, in W.
    pub power: f64,
    /// The most heat that it can give to each of air, water and room, or take from them,
    /// in W.
    pub heat: f64,
    /// Air and water leave no colder than this, in °C.
    pub coldest: f64,
    /// Nor warmer than this, in °C.
    pub warmest: f64,
    /// The most heat that it can hold, in J.
    pub storage: f64,
    /// What it holds when it is new, in J.
    pub stored: f64,
}

/// Air or water that passes the part.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stream {
    /// The heat that it takes to warm it by one degree, in W/K.
    pub capacity_flow: f64,
    /// °C.
    pub temperature: f64,
}

/// What the program asks for, in W. Heat below zero is taken instead of given.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    /// The electricity that the part uses.
    pub power: f64,
    pub to_air: f64,
    pub to_water: f64,
    pub to_room: f64,
}

#[derive(Clone, Debug)]
pub struct CustomPart {
    size: CustomSize,
    asked: Asked,
    powered_by: PoweredBy,
    /// J.
    stored: f64,
    /// The heat that came with another size since the last step, in J.
    brought: f64,
    /// Given in the step that is being taken, in W.
    given: Given,
    last: Flows,
    /// In the last [`WINDOW`], in J. Below zero, it came from nowhere.
    missing: f64,
    /// In the same time, in J.
    passed: f64,
}

impl Keep for CustomPart {
    fn save(&self) -> Json {
        json!({
            "stored": self.stored.store(),
            "missing": self.missing.store(),
            "passed": self.passed.store(),
        })
    }

    /// A smaller part than the one that was saved holds as much as it can.
    fn restore(&mut self, saved: &Json) -> Option<()> {
        let stored: f64 = field(saved, "stored")?;
        let (missing, passed) = (field(saved, "missing")?, field(saved, "passed")?);
        self.stored = stored.clamp(0.0, self.size.storage);
        (self.missing, self.passed) = (missing, passed);
        Some(())
    }
}

/// Heat that air and water carried in and out, in W.
#[derive(Clone, Copy, Debug, Default)]
struct Given {
    air: Carried,
    water: Carried,
}

#[derive(Clone, Copy, Debug, Default)]
struct Carried {
    heat_in: f64,
    heat_out: f64,
}

impl Carried {
    fn given(self) -> f64 {
        self.heat_out - self.heat_in
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    power: f64,
    to_room: f64,
    given: Given,
    brought: f64,
}

/// Why the size makes no sense.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleCustomPart(&'static str);

impl std::fmt::Display for ImpossibleCustomPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ImpossibleCustomPart {}

impl CustomPart {
    /// A part that does nothing yet.
    ///
    /// # Errors
    /// If there can be no part of this size.
    pub fn new(size: CustomSize) -> Result<Self, ImpossibleCustomPart> {
        if size.warmest <= size.coldest {
            let message = "\"warmest\" must be more than \"coldest\"";
            return Err(ImpossibleCustomPart(message));
        }
        if size.stored > size.storage {
            let message = "\"stored\" can be no more than \"storage\"";
            return Err(ImpossibleCustomPart(message));
        }
        Ok(Self {
            size,
            asked: Asked::default(),
            powered_by: PoweredBy::default(),
            stored: size.stored,
            brought: 0.0,
            given: Given::default(),
            last: Flows::default(),
            missing: 0.0,
            passed: 0.0,
        })
    }

    /// Takes the place of `old`, and continues with what is stored in it, as far as that
    /// fits.
    pub fn replace(&mut self, old: &Self) {
        self.stored = old.stored.min(self.size.storage);
        self.brought = old.brought + (self.stored - old.stored);
        self.asked = old.asked;
        self.powered_by = old.powered_by;
        self.last = old.last;
        self.missing = old.missing;
        self.passed = old.passed;
    }

    /// What it does from now on, as far as it can. Without a program that works, that is
    /// nothing.
    pub fn ask(&mut self, asked: Asked) {
        let CustomSize { power, heat, .. } = self.size;
        self.asked = Asked {
            power: asked.power.clamp(0.0, power),
            to_air: asked.to_air.clamp(-heat, heat),
            to_water: asked.to_water.clamp(-heat, heat),
            to_room: asked.to_room.clamp(-heat, heat),
        };
    }

    /// This only says where the electricity comes from. Without power its program does not
    /// work, and then nobody asks it for anything.
    pub fn set_powered_by(&mut self, powered_by: PoweredBy) {
        self.powered_by = powered_by;
    }

    /// The electricity that it uses, in W.
    pub fn power(&self) -> f64 {
        self.asked.power
    }

    /// The heat that it holds, in J.
    pub fn stored(&self) -> f64 {
        self.stored
    }

    /// The most heat that it can hold, in J.
    pub fn storage(&self) -> f64 {
        self.size.storage
    }

    /// The heat that it gives to its room, in W.
    pub fn heat_to_room(&self) -> f64 {
        self.asked.to_room
    }

    /// Gives heat to the air in this step. Returns the temperature at which that leaves.
    pub fn pass_air(&mut self, air: Stream) -> f64 {
        let (leaving, carried) = self.pass(air, self.asked.to_air);
        self.given.air = carried;
        leaving
    }

    /// The same for the water.
    pub fn pass_water(&mut self, water: Stream) -> f64 {
        let (leaving, carried) = self.pass(water, self.asked.to_water);
        self.given.water = carried;
        leaving
    }

    fn pass(&self, stream: Stream, heat: f64) -> (f64, Carried) {
        let Stream {
            capacity_flow: flow,
            temperature: entering,
        } = stream;
        let leaving = if flow < STILL {
            entering
        } else {
            // What enters may be beyond the limits already. It can always come back.
            let CustomSize {
                coldest, warmest, ..
            } = self.size;
            let (low, high) = (coldest.min(entering), warmest.max(entering));
            (entering + heat / flow).clamp(low, high)
        };
        let carried = Carried {
            heat_in: flow * entering,
            heat_out: flow * leaving,
        };
        (leaving, carried)
    }

    /// Ends a step, after air and water have passed: stores what is left.
    pub fn end_step(&mut self) {
        let time = STEP.as_secs_f64();
        let Asked { power, to_room, .. } = self.asked;
        let given = std::mem::take(&mut self.given);
        let out = [given.air.given(), given.water.given(), to_room];
        let left = power - out.iter().sum::<f64>();
        let wanted = self.stored + left * time;
        let stored = wanted.clamp(0.0, self.size.storage);
        let keep = 1.0 - time / WINDOW;
        self.missing = self.missing * keep + (wanted - stored);
        let passed = power + out.iter().map(|it| it.abs()).sum::<f64>();
        self.passed = self.passed * keep + passed / 2.0 * time;
        self.stored = stored;
        self.last = Flows {
            power,
            to_room,
            given,
            brought: self.brought / time,
        };
        self.brought = 0.0;
    }

    /// The heat that does not add up, on average over the last hour, in W, when it is more
    /// than can be overlooked. Below zero, the part gave heat that it never had.
    pub fn missing(&self) -> Option<f64> {
        let allowed = TOLERANCE * self.passed + ROUNDING * WINDOW;
        (self.missing.abs() > allowed).then_some(self.missing / WINDOW)
    }

    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        let Flows {
            power,
            to_room,
            given: Given { air, water },
            brought,
        } = self.last;
        HeatReport::new(part, self.stored)
            .electricity_in(self.powered_by.side(), power)
            .heat_in(Side::Outside, brought)
            .heat_in(Side::Part, air.heat_in)
            .heat_out(Side::Part, air.heat_out)
            .heat_in(Side::Part, water.heat_in)
            .heat_out(Side::Part, water.heat_out)
            .heat_out(Side::Part, to_room)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: CustomSize = CustomSize {
        power: 10_000.0,
        heat: 10_000.0,
        coldest: -10.0,
        warmest: 80.0,
        storage: 0.0,
        stored: 0.0,
    };
    /// Water of 20 °C that 1 kW warms by 10 K.
    const WATER: Stream = Stream {
        capacity_flow: 100.0,
        temperature: 20.0,
    };

    fn run(part: &mut CustomPart, water: Stream, seconds: u32) -> f64 {
        let mut leaving = 0.0;
        for _ in 0..2 * seconds {
            leaving = part.pass_water(water);
            part.end_step();
        }
        leaving
    }

    #[test]
    fn electricity_that_becomes_heat_adds_up() {
        let mut part = CustomPart::new(SIZE).expect("a part");
        part.ask(Asked {
            power: 1500.0,
            to_water: 1000.0,
            to_room: 500.0,
            ..Asked::default()
        });
        assert_eq!(run(&mut part, WATER, 7200), 30.0);
        assert_eq!(part.missing(), None);
    }

    #[test]
    fn heat_from_nowhere_is_found_and_forgotten_when_it_is_corrected() {
        let mut part = CustomPart::new(SIZE).expect("a part");
        let asked = Asked {
            power: 1000.0,
            to_water: 2000.0,
            ..Asked::default()
        };
        part.ask(asked);
        run(&mut part, WATER, 60);
        assert!(part.missing().is_some_and(|it| it < 0.0));
        part.ask(Asked {
            power: 2000.0,
            ..asked
        });
        run(&mut part, WATER, 7200);
        assert_eq!(part.missing(), None);
    }

    #[test]
    fn a_store_gives_what_it_holds_and_no_more() {
        let store = CustomSize {
            storage: 3_600_000.0,
            stored: 1_800_000.0,
            ..SIZE
        };
        let mut part = CustomPart::new(store).expect("a part");
        part.ask(Asked {
            to_water: 1000.0,
            ..Asked::default()
        });
        run(&mut part, WATER, 1800);
        assert_eq!(part.missing(), None);
        run(&mut part, WATER, 60);
        assert!(part.missing().is_some_and(|it| it < 0.0));
    }

    #[test]
    fn water_gets_no_warmer_than_the_part_and_takes_nothing_while_it_stands_still() {
        let mut part = CustomPart::new(SIZE).expect("a part");
        part.ask(Asked {
            power: 9000.0,
            to_water: 9000.0,
            ..Asked::default()
        });
        assert_eq!(run(&mut part, WATER, 60), 80.0);
        // 3 kW of it had nowhere to go.
        assert!(part.missing().is_some_and(|it| it > 0.0));
        let still = Stream {
            capacity_flow: 0.0,
            ..WATER
        };
        assert_eq!(run(&mut part, still, 1), 20.0);
    }
}
