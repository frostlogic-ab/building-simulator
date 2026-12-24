//! The building as it runs: what happens in one step, and the commands that
//! change it between steps.

use std::collections::BTreeMap;
use std::mem;
use std::sync::Arc;

use crate::clock::{Clock, Moment, Simulated};
use crate::equipment::{Controllers, Plant, Program};
use crate::link;
use crate::model::commands::{BuildingChange, ChangedSetting, Edit, Edited};
use crate::model::moment::{Difference, Restoring, SavedMoment};
use crate::model::values::Value;
use crate::model::{Building, Id, OUTDOOR};
use crate::physics::balance::{Balanced, HeatReport};
use crate::physics::network::{BranchId, Passing};
use crate::physics::refrigerant::Circuit;
use crate::points::{Kind, Orders, PointId, PointSpec, Points, Refused, Sender, What};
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
    /// How to take back each change that you made, the oldest first.
    undo: Vec<Undo>,
    /// Where the random numbers have come to. The clock owns them, and only shows them in
    /// a step.
    random: Random,
    /// The building as it is in its files.
    saved: Arc<Building>,
    /// Whether that is another one than `building`.
    has_unsaved_changes: bool,
    /// What did not match when the run started from a saved moment. `None` when it did not
    /// start from one.
    differences: Option<Arc<[Difference]>>,
}

/// How to take back a change.
enum Undo {
    /// With the commands that do the opposite, the last one first.
    Points(Vec<Command>),
    Building {
        /// As it was before.
        building: Arc<Building>,
        /// What the change did.
        changes: Vec<BuildingChange>,
        /// The points that followed the change, with their values before it.
        points: Vec<(PointId, Value)>,
        /// What was asked of the points of removed equipment. The building does not
        /// say this, and the points are gone.
        orders: Vec<(PointId, Orders)>,
    },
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
    /// Puts several actuators in Hand at the same value, for example both fans of a
    /// unit: all of them, or none when one is refused. It is undone as one change.
    SetHandAll { points: Vec<PointId>, value: Value },
    /// Puts several actuators back in Auto, in the same way.
    SetAutoAll { points: Vec<PointId> },
    /// Changes a physical part or the weather, for example closes a hand valve.
    /// The network can neither do this nor undo it. For a part of the equipment, it
    /// is the same as [`Edit::MoveByHand`].
    ChangePhysically { point: PointId, value: Value },
    /// Changes the building. Everything that the change is not about keeps its
    /// temperatures, positions and timers.
    Edit(Edit),
    /// Takes back the last change that you made and have not taken back yet, of
    /// the building or of a point. What it changed gets the value from before it,
    /// also if someone else has written to it since. Temperatures carry on from
    /// where they are. Equipment that comes back starts at the temperatures of new
    /// equipment, with its setpoints, Hand and Auto as they were.
    Undo,
}

/// What other threads can ask of a running simulation. It is done between two
/// steps.
pub enum Request {
    /// Makes a change, and tells how it went.
    Change(Command, Answer),
    /// Shows the simulation as it is. It can change nothing, so a run is the
    /// same however many look at it.
    Look(Look),
    /// Says that this building is in its files now. Only the local API sends this.
    Saved(Arc<Building>),
    /// What the program of this equipment asks of its actuators from the next step
    /// on. It takes the place of a built-in controller, so it is no change from
    /// outside. Only the [equipment link](crate::link) sends this.
    Decide {
        equipment: Id,
        commands: Vec<(Id, Value)>,
    },
    /// How it goes with the program of this equipment, and where it takes orders.
    /// Without a program that works, the equipment has a dead controller. Only the
    /// equipment link sends this.
    Report {
        equipment: Id,
        status: link::Status,
        orders: link::Orders,
    },
    /// Starts or stops the program of this equipment. It is no change of the building,
    /// and is passed on without waiting for it.
    Order {
        equipment: Id,
        order: link::ProgramOrder,
        answer: link::Answer,
    },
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
        let (start, seed) = (building.start(), building.random_seed());
        Clock::new(Self::at_work(building), start, seed)
    }

    /// Puts `building` on a clock, which stands still at a saved moment. Everything that is
    /// in the moment goes on from there, and the rest starts as in [`Self::start`].
    /// [`Self::differences`] says what that is.
    ///
    /// # Errors
    /// If the moment belongs to another building.
    pub fn start_from(building: Building, moment: &SavedMoment) -> Result<Clock<Self>, String> {
        moment.check_is_of(&building)?;
        let mut saved = Restoring::new(moment, &building);
        let mut simulation = Self::at_work(building);
        simulation.points.restore_from(&mut saved);
        if let Some(plant) = &mut simulation.plant {
            plant.restore_from(&mut saved);
        }
        simulation.controllers.restore_from(&mut saved);
        simulation.random = moment.random();
        simulation.differences = Some(saved.differences().into());
        Ok(Clock::at(simulation, moment.now(), moment.random()))
    }

    /// The complete state now, which [`Self::start_from`] goes on from.
    pub fn save_moment(&self, now: Moment) -> SavedMoment {
        let mut moment = SavedMoment::new(&self.building, now, &self.random);
        self.points.save_in(&mut moment);
        if let Some(plant) = &self.plant {
            plant.save_in(&mut moment);
        }
        self.controllers.save_in(&mut moment);
        moment
    }

    fn at_work(building: Building) -> Self {
        let mut points = Points::default();
        add_weather(&building, &mut points);
        let plant = Plant::new(&building, outdoor_temperature(&points), &mut points);
        Self::with(building, points, Some(plant))
    }

    /// As [`Self::start`], with these points instead of the building's own. The
    /// physics knows nothing of them, so there is none. This is for tests of what
    /// reads and writes points.
    pub fn start_with(building: Building, points: Points) -> Clock<Self> {
        let (start, seed) = (building.start(), building.random_seed());
        Clock::new(Self::with(building, points, None), start, seed)
    }

    fn with(building: Building, points: Points, plant: Option<Plant>) -> Self {
        let controllers = match &plant {
            Some(_) => Controllers::new(&building),
            None => Controllers::default(),
        };
        let random = Random::new(building.random_seed());
        let building = Arc::new(building);
        Self {
            saved: Arc::clone(&building),
            building,
            points,
            plant,
            controllers,
            undo: Vec::new(),
            random,
            has_unsaved_changes: false,
            differences: None,
        }
    }

    pub fn building(&self) -> &Arc<Building> {
        &self.building
    }

    pub fn points(&self) -> &Points {
        &self.points
    }

    /// Whether you have made a change that [`Command::Undo`] can take back.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether the building is not as it is in its files. What only changes the state, such
    /// as a setpoint, does not count: a saved moment has that.
    pub fn has_unsaved_changes(&self) -> bool {
        self.has_unsaved_changes
    }

    /// What did not match when the run started from a saved moment. `None` when it did not
    /// start from one.
    pub fn differences(&self) -> Option<&Arc<[Difference]>> {
        self.differences.as_ref()
    }

    /// The refrigerant circuits, with the true state in every place.
    pub fn refrigerant_circuits(&self) -> &[Circuit] {
        self.plant.as_ref().map_or(&[], Plant::refrigerant_circuits)
    }

    /// The air that truly passed through every duct, and every way through a part.
    pub fn air_passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        self.plant.iter().flat_map(Plant::air_passing)
    }

    /// The water that truly passed through every pipe, and every way through a part.
    pub fn water_passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        self.plant.iter().flat_map(Plant::water_passing)
    }

    /// The programs of your own that are the controllers of equipment, by its id.
    pub(crate) fn programs(&self) -> &BTreeMap<Id, Program> {
        self.controllers.programs()
    }

    /// Whether nothing on the network can reach this device now, because the program
    /// that is its controller does not work.
    pub fn is_silent(&self, device: &Id) -> bool {
        let program = self.programs().get(device);
        program.is_some_and(|it| !it.is_alive())
    }

    fn change(&mut self, now: Moment, command: Command) -> Result<(), Refused> {
        let undo = match command {
            Command::Undo => {
                self.take_back(now)?;
                None
            }
            Command::Edit(edit) => self.edit(now, edit)?,
            Command::ChangePhysically { point, value } if self.is_in_building(&point) => {
                let PointId { device, point } = point;
                let edit = Edit::MoveByHand {
                    equipment: device,
                    actuator: point,
                    value,
                };
                self.edit(now, edit)?
            }
            Command::SetHandAll { points, value } => {
                for point in &points {
                    self.points.check_hand(point, value)?;
                }
                let commands = points.into_iter();
                self.change_points(now, commands.map(|point| Command::SetHand { point, value }))?
            }
            Command::SetAutoAll { points } => {
                for point in &points {
                    self.points.check_actuator(point)?;
                }
                let commands = points.into_iter();
                self.change_points(now, commands.map(|point| Command::SetAuto { point }))?
            }
            command => self.change_points(now, [command])?,
        };
        self.undo.extend(undo);
        Ok(())
    }

    /// Whether `point` is a part of the equipment that a hand moves. The building
    /// says where that stands.
    fn is_in_building(&self, point: &PointId) -> bool {
        let is_physical = self.points.spec(point).map(|it| &it.kind) == Some(&Kind::Physical);
        let mut equipment = self.building.equipment().iter();
        is_physical && equipment.any(|it| it.id == point.device)
    }

    /// Returns how to undo all of them as one, if they are your changes and changed
    /// something.
    fn change_points(
        &mut self,
        now: Moment,
        commands: impl IntoIterator<Item = Command>,
    ) -> Result<Option<Undo>, Refused> {
        let mut opposites = Vec::new();
        for command in commands {
            opposites.extend(self.change_point(now, command)?);
        }
        opposites.reverse();
        Ok((!opposites.is_empty()).then_some(Undo::Points(opposites)))
    }

    /// Returns the command that undoes it, if it is your change and it changed
    /// something.
    fn change_point(&mut self, now: Moment, command: Command) -> Result<Option<Command>, Refused> {
        let listed = self.points.activity().len();
        let opposite: Box<dyn FnOnce(Value) -> Command> = match command {
            Command::Write { who, point, value } => {
                self.points.write(now, who, &point, value)?;
                if who != Sender::You {
                    return Ok(None);
                }
                Box::new(move |value| Command::Write { who, point, value })
            }
            Command::SetHand { point, value } => {
                let hand = self.points.hand(&point);
                self.points.set_hand(now, &point, value)?;
                Box::new(move |_| match hand {
                    Some(value) => Command::SetHand { point, value },
                    None => Command::SetAuto { point },
                })
            }
            Command::SetAuto { point } => {
                self.points.set_auto(now, &point)?;
                Box::new(move |value| Command::SetHand { point, value })
            }
            Command::WriteAll { who, values } => {
                if values.iter().any(|(id, _)| self.is_silent(&id.device)) {
                    return Err(Refused::Silent);
                }
                self.points.write_all(now, who, &values)?;
                // Only the network writes like this, and its writes are not yours.
                return Ok(None);
            }
            Command::ChangePhysically { point, value } => {
                self.points.change_physically(now, &point, value)?;
                Box::new(move |value| Command::ChangePhysically { point, value })
            }
            Command::SetHandAll { .. }
            | Command::SetAutoAll { .. }
            | Command::Edit(_)
            | Command::Undo => unreachable!("it does not change one point"),
        };
        Ok(
            match self.points.activity().get(listed).map(|it| &it.what) {
                Some(What::Point { old, .. }) => Some(opposite(*old)),
                _ => None,
            },
        )
    }

    /// Returns how to undo it, if it changed something.
    fn edit(&mut self, now: Moment, edit: Edit) -> Result<Option<Undo>, Refused> {
        let edited = self.building.edited(edit).map_err(Refused::BadBuilding)?;
        let Edited {
            building,
            mut changes,
            setting,
        } = edited;
        let before = Arc::clone(&self.building);
        let removed = changes.iter().filter_map(|it| match it {
            BuildingChange::Removed { equipment } => Some(self.points.orders_of(equipment)),
            _ => None,
        });
        let orders = removed.flatten().collect();
        if !changes.is_empty() {
            self.put_in(Arc::new(building));
        }
        let mut points = Vec::new();
        if let Some(ChangedSetting {
            equipment,
            setting,
            value,
            points: following,
        }) = setting
        {
            for point in following {
                let Ok(old) = self.points.follow_building(&point, value) else {
                    // The type is checked, so only points that are not the
                    // building's own can refuse it.
                    debug_assert!(self.plant.is_none(), "{point}");
                    continue;
                };
                // The setting was this already, but someone had written another
                // value to the setpoint.
                if changes.is_empty() && old != value {
                    changes.push(BuildingChange::Setting {
                        equipment: equipment.clone(),
                        setting: setting.clone(),
                        old,
                        new: value,
                    });
                }
                points.push((point, old));
            }
        }
        if changes.is_empty() {
            return Ok(None);
        }
        for change in &changes {
            self.points.list(now, change.clone());
        }
        Ok(Some(Undo::Building {
            building: before,
            changes,
            points,
            orders,
        }))
    }

    fn take_back(&mut self, now: Moment) -> Result<(), Refused> {
        let undo = self.undo.pop().ok_or(Refused::NothingToUndo)?;
        let listed = self.points.activity().len();
        match undo {
            Undo::Points(commands) => {
                self.change_points(now, commands)?;
            }
            Undo::Building {
                building,
                changes,
                points,
                orders,
            } => {
                self.put_in(building);
                if self.plant.is_some() {
                    self.points.restore_orders(orders);
                }
                for (point, value) in points {
                    self.points.follow_building(&point, value)?;
                }
                for change in changes.into_iter().rev() {
                    self.points.list(now, change.reversed());
                }
            }
        }
        self.points.mark_as_undo(listed);
        Ok(())
    }

    /// Replaces the building. Everything that is in both keeps its state, which is
    /// found by id.
    fn put_in(&mut self, building: Arc<Building>) {
        if let Some(plant) = &self.plant {
            let mut points = Points::default();
            add_weather(&building, &mut points);
            let outdoor = outdoor_temperature(&self.points);
            self.plant = Some(plant.rebuilt(&building, outdoor, &mut points));
            points.continue_from(mem::take(&mut self.points));
            self.points = points;
            self.controllers = mem::take(&mut self.controllers).rebuilt(&building);
        }
        self.building = building;
        self.compare_with_saved();
    }

    fn compare_with_saved(&mut self) {
        self.has_unsaved_changes = *self.building != *self.saved;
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
            Request::Saved(building) => {
                self.saved = building;
                self.compare_with_saved();
            }
            // The equipment may be gone by now.
            Request::Decide {
                equipment,
                commands,
            } => {
                if let Some(program) = self.controllers.program_mut(&equipment) {
                    program.decide(commands);
                }
            }
            Request::Report {
                equipment,
                status,
                orders,
            } => {
                if let Some(program) = self.controllers.program_mut(&equipment) {
                    program.report(status, orders);
                }
            }
            Request::Order {
                equipment,
                order,
                answer,
            } => {
                let program = self.programs().get(&equipment);
                match program.and_then(|it| it.orders.as_ref()) {
                    Some(orders) => orders.give(order, answer),
                    None => answer(Err(format!("{equipment} has no program"))),
                }
            }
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
        self.random = random.clone();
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
