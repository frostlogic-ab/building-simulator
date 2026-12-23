//! The building as it runs: what happens in one step, and the commands that
//! change it between steps.

use std::sync::Arc;

use crate::clock::{Clock, Moment, Simulated};
use crate::model::Building;
use crate::model::values::Value;
use crate::points::{PointId, Points, Refused, Sender};
use crate::random::Random;

/// A building with everything that changes while it runs.
pub struct Simulation {
    /// Shared, so that others can keep the building they saw last. Whoever
    /// changes the building puts a new one here.
    building: Arc<Building>,
    /// Points come and go only together with a new building.
    points: Points,
}

/// A change from outside.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Writes to a point as anyone on the network can.
    Write {
        who: Sender,
        point: PointId,
        value: Value,
    },
    /// Puts an actuator in Hand.
    SetHand { point: PointId, value: Value },
    /// Puts an actuator back in Auto.
    SetAuto { point: PointId },
}

/// What other threads can ask of a running simulation. It is done between two
/// steps.
pub enum Request {
    /// Makes a change, and tells how it went.
    Change(Command, Answer),
    /// Shows the simulation as it is. It can change nothing, so a run is the
    /// same however many look at it.
    Look(Look),
}

/// Gets the outcome of a command. It is called on the thread of the clock, so it
/// must be quick.
pub type Answer = Box<dyn FnOnce(Result<(), Refused>) + Send>;

/// Gets to see the simulation. It is called on the thread of the clock, so it
/// must be quick.
pub type Look = Box<dyn FnOnce(Moment, &Simulation) + Send>;

impl Simulation {
    /// Puts `building` on a clock, which stands still at the building's start time.
    pub fn start(building: Building) -> Clock<Self> {
        Self::start_with(building, Points::default())
    }

    /// As [`Self::start`], with points that do not come from the building.
    pub fn start_with(building: Building, points: Points) -> Clock<Self> {
        let (start, seed) = (building.start(), building.random_seed());
        let building = Arc::new(building);
        Clock::new(Self { building, points }, start, seed)
    }

    pub fn building(&self) -> &Arc<Building> {
        &self.building
    }

    pub fn points(&self) -> &Points {
        &self.points
    }

    fn change(&mut self, now: Moment, command: Command) -> Result<(), Refused> {
        match command {
            Command::Write { who, point, value } => self.points.write(now, who, &point, value),
            Command::SetHand { point, value } => self.points.set_hand(now, &point, value),
            Command::SetAuto { point } => self.points.set_auto(now, &point),
        }
    }
}

impl Simulated for Simulation {
    type Command = Request;

    fn apply(&mut self, now: Moment, _: u64, request: Request) {
        match request {
            Request::Change(command, answer) => answer(self.change(now, command)),
            Request::Look(look) => look(now, self),
        }
    }

    /// The physics and the equipment join here, in a fixed order, between the
    /// actuators and the sensors. There are none yet.
    fn step(&mut self, _: Moment, random: &mut Random) {
        self.points.move_actuators();
        self.points.measure(random);
    }
}
