//! The building as it runs: what happens in one step, and the commands that
//! change it between steps.

use std::sync::Arc;

use crate::clock::{Clock, Moment, Simulated};
use crate::equipment::{Controllers, Plant};
use crate::model::values::Value;
use crate::model::{Building, Id, OUTDOOR};
use crate::physics::balance::{Balanced, HeatReport};
use crate::points::{Kind, PointId, PointSpec, Points, Refused, Sender};
use crate::random::Random;

/// The setting that the point `outdoor/temperature` starts from.
const OUTDOOR_TEMPERATURE: &str = "outdoor-temperature";

/// A building with everything that changes while it runs.
pub struct Simulation {
    /// Shared, so that others can keep the building they saw last. Whoever
    /// changes the building puts a new one here.
    building: Arc<Building>,
    /// Points come and go only together with a new building.
    points: Points,
    /// What moves in a step. `None` when the points are not the building's own.
    plant: Option<Plant>,
    /// The logic inside the equipment. There is none without a plant.
    controllers: Controllers,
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
    /// The same for several points: all of them, or none when one is refused.
    WriteAll {
        who: Sender,
        values: Vec<(PointId, Value)>,
    },
    /// Puts an actuator in Hand.
    SetHand { point: PointId, value: Value },
    /// Puts an actuator back in Auto.
    SetAuto { point: PointId },
    /// Changes a physical part or the weather, for example closes a hand valve.
    /// The network can neither do this nor undo it.
    ChangePhysically { point: PointId, value: Value },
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
        let mut points = Points::default();
        add_weather(&building, &mut points);
        let plant = Plant::new(&building, outdoor_temperature(&points), &mut points);
        Self::on_clock(building, points, Some(plant))
    }

    /// As [`Self::start`], with these points instead of the building's own. The
    /// physics knows nothing of them, so there is none. This is for tests of what
    /// reads and writes points.
    pub fn start_with(building: Building, points: Points) -> Clock<Self> {
        Self::on_clock(building, points, None)
    }

    fn on_clock(building: Building, points: Points, plant: Option<Plant>) -> Clock<Self> {
        let (start, seed) = (building.start(), building.random_seed());
        let controllers = match &plant {
            Some(_) => Controllers::new(&building),
            None => Controllers::default(),
        };
        let simulation = Self {
            building: Arc::new(building),
            points,
            plant,
            controllers,
        };
        Clock::new(simulation, start, seed)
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
            Command::WriteAll { who, values } => self.points.write_all(now, who, &values),
            Command::SetHand { point, value } => self.points.set_hand(now, &point, value),
            Command::SetAuto { point } => self.points.set_auto(now, &point),
            Command::ChangePhysically { point, value } => {
                self.points.change_physically(now, &point, value)
            }
        }
    }
}

/// The weather is set by hand. The network can only see it through a sensor.
fn add_weather(building: &Building, points: &mut Points) {
    let mut temperature = Building::setting_specs()
        .into_iter()
        .find(|it| it.id.as_str() == OUTDOOR_TEMPERATURE)
        .expect("every building has an outdoor temperature");
    let first = building.settings()[OUTDOOR_TEMPERATURE].value;
    let PointId { device, point } = outdoor_point();
    temperature.id = point;
    points.add(device, PointSpec::new(temperature, Kind::Physical), first);
}

fn outdoor_point() -> PointId {
    PointId::new(id(OUTDOOR), id("temperature"))
}

/// In °C. Only for points that [`add_weather`] has been given.
fn outdoor_temperature(points: &Points) -> f64 {
    match points.values(&outdoor_point()).and_then(|it| it.true_value) {
        Some(Value::Number(temperature)) => temperature,
        _ => unreachable!("every building has an outdoor temperature"),
    }
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

impl Simulated for Simulation {
    type Command = Request;

    fn apply(&mut self, now: Moment, _: u64, request: Request) {
        match request {
            Request::Change(command, answer) => answer(self.change(now, command)),
            Request::Look(look) => look(now, self),
        }
    }

    /// The physics and the equipment join here, in a fixed order: controllers,
    /// actuators, physics, sensors.
    fn step(&mut self, now: Moment, random: &mut Random) {
        self.controllers.run(now, &mut self.points);
        self.points.move_actuators();
        if let Some(plant) = &mut self.plant {
            plant.step(outdoor_temperature(&self.points), &mut self.points);
        }
        self.points.measure(random);
    }
}

impl Balanced for Simulation {
    /// Every part of the physics reports here.
    fn heat_reports(&self) -> Vec<HeatReport> {
        self.plant
            .as_ref()
            .map(Plant::heat_reports)
            .unwrap_or_default()
    }
}
