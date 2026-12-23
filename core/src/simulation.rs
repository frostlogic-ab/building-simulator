//! The building as it runs: what happens in one step, and the commands that
//! change it between steps.

use std::convert::Infallible;

use crate::clock::{Clock, Moment, Simulated};
use crate::model::Building;
use crate::random::Random;

/// A building with everything that changes while it runs.
pub struct Simulation {
    building: Building,
}

impl Simulation {
    /// Puts `building` on a clock, which stands still at the building's start time.
    pub fn start(building: Building) -> Clock<Self> {
        let (start, seed) = (building.start(), building.random_seed());
        Clock::new(Self { building }, start, seed)
    }

    pub fn building(&self) -> &Building {
        &self.building
    }
}

impl Simulated for Simulation {
    /// Nothing in the building can be changed yet.
    type Command = Infallible;

    fn apply(&mut self, _: Moment, _: u64, command: Infallible) {
        match command {}
    }

    /// The physics and the equipment join here, in a fixed order. There are none yet.
    fn step(&mut self, _: Moment, _: &mut Random) {}
}
