//! The building as it runs: what happens in one step, and the commands that
//! change it between steps.

use std::convert::Infallible;

use crate::clock::{Clock, Moment, Simulated};
use crate::model::{Building, Id, OUTDOOR};
use crate::physics::balance::{Balanced, HeatReport};
use crate::points::{Kind, PointSpec, Points};
use crate::random::Random;

/// The setting that the point `outdoor/temperature` starts from.
const OUTDOOR_TEMPERATURE: &str = "outdoor-temperature";

/// A building with everything that changes while it runs.
pub struct Simulation {
    building: Building,
    points: Points,
}

impl Simulation {
    /// Puts `building` on a clock, which stands still at the building's start time.
    pub fn start(building: Building) -> Clock<Self> {
        let (start, seed) = (building.start(), building.random_seed());
        let points = first_points(&building);
        Clock::new(Self { building, points }, start, seed)
    }

    pub fn building(&self) -> &Building {
        &self.building
    }

    pub fn points(&self) -> &Points {
        &self.points
    }
}

/// The points of the building, with the values they start with.
fn first_points(building: &Building) -> Points {
    let mut points = Points::default();

    // The weather is set by hand. The network can only see it through a sensor.
    let mut temperature = Building::setting_specs()
        .into_iter()
        .find(|it| it.id.as_str() == OUTDOOR_TEMPERATURE)
        .expect("every building has an outdoor temperature");
    let first = building.settings()[OUTDOOR_TEMPERATURE].value;
    temperature.id = id("temperature");
    let spec = PointSpec::new(temperature, Kind::Physical);
    points.add(id(OUTDOOR), spec, first);

    points
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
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

impl Balanced for Simulation {
    /// Every part of the physics reports here. There are none yet.
    fn heat_reports(&self) -> Vec<HeatReport> {
        Vec::new()
    }
}
