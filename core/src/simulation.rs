//! The building as it runs: what happens in one step, and the commands that
//! change it between steps.

use std::collections::BTreeMap;
use std::mem;
use std::sync::Arc;

use chrono::NaiveDate;
use garde::Validate;
use tokio::sync::watch;

use crate::clock::{Clock, Moment, Simulated};
use crate::equipment::{
    BeamState, CaseState, Change as TypeChange, CoilState, Controllers, CustomPartNow, Decision,
    DoorState, Electronics, EntranceState, OpeningState, OutdoorExchange, OwnTypes, Plant, Program,
    RoomState, changes, file_in, people_in,
};
use crate::link;
use crate::model::commands::{BuildingChange, ChangedSetting, Edit, Edited};
use crate::model::film::Film;
use crate::model::moment::{Difference, Restoring, SavedMoment};
use crate::model::values::{Value, ValueSpec};
use crate::model::weather::RealWeather;
use crate::model::{Building, Id, OUTDOOR, Problem};
use crate::outdoors::{OUTDOOR_TEMPERATURE, Outdoors};
use crate::physics::balance::{Balanced, HeatReport};
use crate::physics::domain::{Domain, Listener};
use crate::physics::electric_network;
use crate::physics::network::{BranchId, Passing};
use crate::physics::refrigerant::Circuit;
use crate::physics::weather;
use crate::points::{
    Activity, Change, Kind, Orders, PointId, PointSpec, Points, Priority, Refused, Sender,
    TrendLogs, Weakest, What,
};
use crate::random::Random;

/// A building with everything that changes while it runs.
pub struct Simulation {
    /// Shared, so that others can keep the building they saw last. Whoever
    /// changes the building puts a new one here.
    building: Arc<Building>,
    /// Points come and go only together with a new building.
    points: Points,
    /// What the devices remember of their points.
    logs: TrendLogs,
    /// What moves in a step. `None` when the points are not the building's own.
    plant: Option<Plant>,
    /// The weather. It stands still without a plant.
    outdoors: Outdoors,
    /// The logic inside the equipment. There is none without a plant.
    controllers: Controllers,
    /// Whether the controllers and the network servers have power.
    electronics: Electronics,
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
    /// What is wrong with your own types of equipment.
    equipment_problems: Vec<Problem>,
    /// Wakes those who follow the building when it is another one.
    replaced: watch::Sender<()>,
    /// What [`Request::Return`] goes back to.
    kept: Option<Kept>,
    /// How often it has gone back.
    returns: u64,
    /// Where the clock must go on, right after that.
    jump: Option<(Moment, Random)>,
    /// What had passed in the last step before the moment that it went back to. The plant only
    /// knows that again after the next step.
    passed: Option<Passed>,
    /// Who wants to hear of each domain in a step. It is no part of the run.
    listener: Option<Listener>,
}

/// The air, the water, the electricity and the refrigerant in a step, by where they passed.
#[derive(Clone)]
struct Passed {
    air: Vec<(BranchId, Passing)>,
    water: Vec<(BranchId, Passing)>,
    electricity: Vec<(electric_network::PartId, electric_network::Flow)>,
    refrigerant: Vec<Circuit>,
}

/// A moment that the run can go back to, with what a saved moment does not have.
struct Kept {
    moment: SavedMoment,
    building: Arc<Building>,
    undo: Vec<Undo>,
    activity: Vec<Activity>,
    logs: TrendLogs,
    passed: Passed,
}

/// How to take back a change.
#[derive(Clone)]
enum Undo {
    /// With the commands that do the opposite, the last one first.
    Points(Vec<Command>),
    Building {
        /// As it was before.
        building: Arc<Building>,
        /// What the change did.
        changes: Vec<BuildingChange>,
        /// The points that followed the change, with their values before it.
        points: Vec<(PointId, Weakest)>,
        /// What was asked of the points of removed equipment. The building does not
        /// say this, and the points are gone.
        orders: Vec<(PointId, Orders)>,
        /// The outdoor temperature that was set by hand, if the change is of the weather.
        by_hand: Option<f64>,
    },
}

/// A change from outside.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Writes to a point as anyone on the network can, with the lowest priority.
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
    /// Writes to a point with a priority of BACnet. It stays until it is released.
    WriteAt {
        who: Sender,
        point: PointId,
        priority: Priority,
        value: Value,
    },
    /// Takes back what was written with this priority, by anyone.
    Release {
        who: Sender,
        point: PointId,
        priority: Priority,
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
    ///
    /// An outdoor temperature that is set like this wins over the real weather, until
    /// [`Command::FollowWeather`].
    ChangePhysically { point: PointId, value: Value },
    /// Gives the building real weather from now on. The weather today is that of the day
    /// `from` in the `year`. Without `from`, it is the day with the same date. If there was
    /// real weather already, a temperature that is set by hand stays.
    UseWeather { year: Id, from: Option<NaiveDate> },
    /// Lets go of the outdoor temperature that was set by hand, so that it follows the
    /// real weather again. That has gone on in the meantime.
    FollowWeather,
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
    /// Says from now on when each domain is done in a step, to measure how long it takes.
    Listen(Listener),
    /// Says that this building is in its files now. Only the local API sends this.
    Saved(Arc<Building>),
    /// Gives the building other shots for the film view. They only show the building, so this
    /// is no change that can be undone, and it stays when the run goes back to a kept moment.
    SetFilm { film: Film, answer: Done },
    /// Keeps the state of the run now, with the building, to go back to it later. It takes the
    /// place of one that was kept before.
    Keep(Done),
    /// Puts everything back as it was at the kept moment: the building, its state, the time,
    /// the activity list and what can be undone. With `keep`, it can be done again. It is
    /// refused when no moment is kept.
    Return { keep: bool, answer: Done },
    /// Your own types of equipment as they are now. The building goes on with them. Only
    /// [`OwnEquipment`](crate::equipment::OwnEquipment) sends this.
    UseEquipment(OwnTypes),
    /// What the program of this equipment asks for from the next step on. It takes the
    /// place of a built-in controller, so it is no change from
    /// outside. Only the [equipment link](crate::link) sends this.
    Decide { equipment: Id, decision: Decision },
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

/// The same, for what the points have no say in.
pub type Done = Box<dyn FnOnce(Result<(), String>) + Send>;

/// Gets to see the simulation. It is called on the thread of the clock, so it
/// must be quick.
pub type Look = Box<dyn FnOnce(Moment, &Simulation) + Send>;

impl Simulation {
    /// Puts `building` on a clock, which stands still at the building's start time.
    pub fn start(building: Building) -> Clock<Self> {
        let (start, seed) = (building.start(), building.random_seed());
        let outdoors = Outdoors::new(&building);
        Clock::new(Self::at_work(building, outdoors), start, seed)
    }

    /// Puts `building` on a clock, which stands still at a saved moment. Everything that is
    /// in the moment goes on from there, and the rest starts as in [`Self::start`].
    /// [`Self::differences`] says what that is.
    ///
    /// # Errors
    /// If the moment belongs to another building.
    pub fn start_from(building: Building, moment: &SavedMoment) -> Result<Clock<Self>, String> {
        moment.check_is_of(&building)?;
        let simulation = Self::at_moment(building, moment);
        Ok(Clock::at(simulation, moment.now(), moment.random()))
    }

    fn at_moment(building: Building, moment: &SavedMoment) -> Self {
        let mut saved = Restoring::new(moment, &building);
        let outdoors = Outdoors::restored(&building, &mut saved, moment.now());
        let mut simulation = Self::at_work(building, outdoors);
        simulation.points.restore_from(&mut saved);
        if let Some(plant) = &mut simulation.plant {
            plant.restore_from(&mut saved);
        }
        simulation.controllers.restore_from(&mut saved);
        simulation.electronics.restore_from(&mut saved);
        simulation.controllers.note_setpoints(&simulation.points);
        simulation.random = moment.random();
        simulation.differences = Some(saved.differences().into());
        simulation
    }

    /// The complete state now, which [`Self::start_from`] goes on from.
    pub fn save_moment(&self, now: Moment) -> SavedMoment {
        let mut moment = SavedMoment::new(&self.building, now, &self.random);
        self.outdoors.save_in(&self.building, &mut moment);
        self.points.save_in(&mut moment);
        if let Some(plant) = &self.plant {
            plant.save_in(&mut moment);
        }
        self.controllers.save_in(&mut moment);
        self.electronics.save_in(&mut moment);
        moment
    }

    fn at_work(building: Building, outdoors: Outdoors) -> Self {
        let mut points = Points::default();
        add_weather(&outdoors, &mut points);
        add_people(&building, &mut points);
        let plant = Plant::new(&building, outdoors.now(), &mut points);
        Self::with(building, outdoors, points, Some(plant))
    }

    /// As [`Self::start`], with these points instead of the building's own. The
    /// physics knows nothing of them, so there is none. This is for tests of what
    /// reads and writes points.
    pub fn start_with(building: Building, points: Points) -> Clock<Self> {
        let (start, seed) = (building.start(), building.random_seed());
        let outdoors = Outdoors::new(&building);
        Clock::new(Self::with(building, outdoors, points, None), start, seed)
    }

    fn with(building: Building, outdoors: Outdoors, points: Points, plant: Option<Plant>) -> Self {
        let (mut controllers, electronics) = match &plant {
            Some(_) => (Controllers::new(&building), Electronics::new(&building)),
            None => (Controllers::default(), Electronics::default()),
        };
        controllers.note_setpoints(&points);
        let random = Random::new(building.random_seed());
        let building = Arc::new(building);
        Self {
            outdoors,
            saved: Arc::clone(&building),
            building,
            points,
            logs: TrendLogs::default(),
            plant,
            controllers,
            electronics,
            undo: Vec::new(),
            random,
            has_unsaved_changes: false,
            differences: None,
            equipment_problems: Vec::new(),
            replaced: watch::Sender::new(()),
            kept: None,
            returns: 0,
            jump: None,
            passed: None,
            listener: None,
        }
    }

    pub fn building(&self) -> &Arc<Building> {
        &self.building
    }

    /// Tells each time that [`Self::building`] is another one from now on. It says only
    /// that. Look at the simulation to see what is new.
    pub fn when_replaced(&self) -> watch::Receiver<()> {
        self.replaced.subscribe()
    }

    pub fn points(&self) -> &Points {
        &self.points
    }

    /// What each device remembers of its points.
    pub fn trend_logs(&self) -> &TrendLogs {
        &self.logs
    }

    /// The weather, and whether it is set by hand.
    pub fn outdoors(&self) -> &Outdoors {
        &self.outdoors
    }

    /// How often the run has gone back to a kept moment. Whoever remembers something of the
    /// run must begin anew when this is another number.
    pub fn returns(&self) -> u64 {
        self.returns
    }

    /// The building as it belongs in its files. While a moment is kept, that is the building of
    /// that moment, because whatever has changed since will be put back.
    pub(crate) fn building_to_save(&self) -> Arc<Building> {
        match &self.kept {
            Some(kept) => self.with_film_now(&kept.building),
            None => Arc::clone(&self.building),
        }
    }

    /// The state that belongs to [`Self::building_to_save`].
    pub(crate) fn moment_to_save(&self, now: Moment) -> SavedMoment {
        match &self.kept {
            Some(kept) => kept.moment.clone(),
            None => self.save_moment(now),
        }
    }

    /// `building` with the shots that there are now, which do not follow any other change.
    fn with_film_now(&self, building: &Arc<Building>) -> Arc<Building> {
        let film = self.building.film();
        if building.film() == film {
            Arc::clone(building)
        } else {
            Arc::new(building.with_film(film.cloned()))
        }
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

    /// What is true in every room, in the order of the building.
    pub fn rooms(&self) -> impl Iterator<Item = RoomState<'_>> {
        self.plant.iter().flat_map(Plant::rooms)
    }

    /// How many people are in each room now, by its id.
    pub fn people(&self, now: Moment) -> impl Iterator<Item = (&Id, f64)> {
        let plant = self.plant.iter();
        plant.flat_map(move |it| it.people(now.date_time(), &self.points))
    }

    /// Every evaporator that cools air, with the frost on it.
    pub fn coils(&self) -> impl Iterator<Item = CoilState<'_>> {
        self.plant.iter().flat_map(Plant::coils)
    }

    /// Every display case, with the goods in it.
    pub fn cases(&self) -> impl Iterator<Item = CaseState<'_>> {
        self.plant.iter().flat_map(Plant::cases)
    }

    /// Every chilled beam, with the water that has settled on it.
    pub fn beams(&self) -> impl Iterator<Item = BeamState<'_>> {
        self.plant.iter().flat_map(Plant::beams)
    }

    /// Every door that lets air through between two rooms, in the order of the building.
    pub fn doors(&self) -> impl Iterator<Item = DoorState<'_>> {
        self.plant.iter().flat_map(Plant::doors)
    }

    /// Every place where a room is open to another one, in the order of the building.
    pub fn openings(&self) -> impl Iterator<Item = OpeningState<'_>> {
        self.plant.iter().flat_map(Plant::openings)
    }

    /// The doors of every entrance, with the outdoor air that they truly let in.
    pub fn entrances(&self) -> impl Iterator<Item = EntranceState<'_>> {
        self.plant.iter().flat_map(Plant::entrances)
    }

    /// The air and the water that the building exchanged with the outdoors in the last step.
    pub fn outdoor_exchange(&self) -> OutdoorExchange {
        let plant = self.plant.as_ref();
        plant.map(Plant::outdoor_exchange).unwrap_or_default()
    }

    /// All water from the air that is in the building now, in kg, also as frost.
    pub fn water(&self) -> f64 {
        self.plant.as_ref().map_or(0.0, Plant::water)
    }

    /// The refrigerant circuits, with the true state in every place.
    pub fn refrigerant_circuits(&self) -> &[Circuit] {
        match &self.passed {
            Some(passed) => &passed.refrigerant,
            None => self.plant.as_ref().map_or(&[], Plant::refrigerant_circuits),
        }
    }

    /// The air that truly passed through every duct, and every way through a part.
    pub fn air_passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        let passed = self.passed.iter().flat_map(|it| &it.air);
        let plant = self.plant.iter().filter(|_| self.passed.is_none());
        passed
            .map(|(id, passing)| (id, *passing))
            .chain(plant.flat_map(Plant::air_passing))
    }

    /// The water that truly passed through every pipe, and every way through a part.
    pub fn water_passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        let passed = self.passed.iter().flat_map(|it| &it.water);
        let plant = self.plant.iter().filter(|_| self.passed.is_none());
        passed
            .map(|(id, passing)| (id, *passing))
            .chain(plant.flat_map(Plant::water_passing))
    }

    /// The electricity that truly passed through every cable, breaker and meter.
    pub fn electricity_passing(
        &self,
    ) -> impl Iterator<Item = (&electric_network::PartId, electric_network::Flow)> {
        let passed = self.passed.iter().flat_map(|it| &it.electricity);
        let plant = self.plant.iter().filter(|_| self.passed.is_none());
        passed
            .map(|(id, flow)| (id, *flow))
            .chain(plant.flat_map(Plant::electricity_passing))
    }

    /// Every breaker that switched itself off and is still off, by its handle.
    pub fn tripped(&self) -> impl Iterator<Item = &PointId> {
        self.plant.iter().flat_map(Plant::tripped)
    }

    /// Whether this equipment has all the electricity that it needs. Equipment that needs
    /// none has, and so has everything in a building without an electricity supply.
    pub fn has_power(&self, equipment: &Id) -> bool {
        let plant = self.plant.as_ref();
        plant.is_none_or(|it| it.has_power(equipment))
    }

    /// The programs of your own that are the controllers of equipment, by its id.
    pub(crate) fn programs(&self) -> &BTreeMap<Id, Program> {
        self.controllers.programs()
    }

    /// What reaches each part of `equipment` whose physics its program calculates.
    pub(crate) fn custom_parts(&self, equipment: &Id) -> impl Iterator<Item = CustomPartNow<'_>> {
        let plant = self.plant.iter();
        plant.flat_map(move |it| it.custom_parts(equipment))
    }

    /// What is wrong with your own types of equipment now. The building goes on with the
    /// last version that worked.
    pub fn equipment_problems(&self) -> &[Problem] {
        &self.equipment_problems
    }

    /// Whether nothing on the network can reach this device now, because it has no power or
    /// because the program that is its controller does not work.
    pub fn is_silent(&self, device: &Id) -> bool {
        let program = self.programs().get(device);
        !self.electronics.work(device) || program.is_some_and(|it| !it.is_alive())
    }

    /// What the whole building takes from its electricity supply now, in W. `None` when it
    /// has none.
    pub fn electricity_supplied(&self) -> Option<f64> {
        self.plant.as_ref()?.electricity_supplied()
    }

    fn change(&mut self, now: Moment, command: Command) -> Result<(), Refused> {
        let undo = match command {
            Command::Undo => {
                self.take_back(now)?;
                None
            }
            Command::Edit(edit) => self.edit(now, edit)?,
            Command::UseWeather { year, from } => self.use_weather(now, year, from)?,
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
        let command = match command {
            Command::ChangePhysically { point, value } if self.is_outdoors(&point) => {
                return self.set_outdoors(now, value);
            }
            Command::FollowWeather => return self.follow_weather(now),
            command => command,
        };
        let listed = self.points.activity().len();
        let opposite: Box<dyn FnOnce(Value) -> Command> = match command {
            Command::Write { who, point, value } => {
                let commands = self.points.commands(&point);
                let before = commands.and_then(|it| it.at(Priority::LOWEST));
                self.points.write(now, who.clone(), &point, value)?;
                if who != Sender::You {
                    return Ok(None);
                }
                Box::new(move |_| match before {
                    Some(it) => Command::Write {
                        who,
                        point,
                        value: it.value,
                    },
                    None => Command::Release {
                        who,
                        point,
                        priority: Priority::LOWEST,
                    },
                })
            }
            // Only the network writes with a priority, and its writes are not yours. A release
            // of yours is only the opposite of a write.
            Command::WriteAt {
                who,
                point,
                priority,
                value,
            } => {
                self.check_reaches(&who, &point.device)?;
                self.points.write_at(now, who, &point, priority, value)?;
                return Ok(None);
            }
            Command::Release {
                who,
                point,
                priority,
            } => {
                self.check_reaches(&who, &point.device)?;
                self.points.release(now, who, &point, priority)?;
                return Ok(None);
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
                for (id, _) in &values {
                    self.check_reaches(&who, &id.device)?;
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
            | Command::UseWeather { .. }
            | Command::FollowWeather
            | Command::Undo => unreachable!("it does not change one point"),
        };
        Ok(
            match self.points.activity().get(listed).map(|it| &it.what) {
                Some(What::Point { old, .. }) => Some(opposite(*old)),
                _ => None,
            },
        )
    }

    /// Whether `who` can reach the device. Only programs on the network can fail to.
    fn check_reaches(&self, who: &Sender, device: &Id) -> Result<(), Refused> {
        let is_silent = who.is_on_network() && self.is_silent(device);
        if is_silent {
            Err(Refused::Silent)
        } else {
            Ok(())
        }
    }

    /// Whether `point` is the temperature outdoors, which the weather decides.
    fn is_outdoors(&self, point: &PointId) -> bool {
        self.plant.is_some() && *point == outdoor_point()
    }

    /// Sets the outdoor temperature by hand. Returns the command that undoes it.
    fn set_outdoors(&mut self, now: Moment, value: Value) -> Result<Option<Command>, Refused> {
        let point = outdoor_point();
        let before = self.outdoors.by_hand();
        if before.map(Value::Number) == Some(value) {
            return Ok(None);
        }
        let change = match before {
            Some(_) => Change::Physical,
            None => Change::Hand,
        };
        let old = Value::Number(self.outdoors.temperature());
        self.points.list_physical(now, &point, change, old, value)?;
        let Value::Number(temperature) = value else {
            unreachable!("the value is checked");
        };
        self.outdoors.set_by_hand(now, &self.building, temperature);
        self.show_outdoors();
        Ok(Some(match before {
            Some(temperature) => Command::ChangePhysically {
                point,
                value: Value::Number(temperature),
            },
            None => Command::FollowWeather,
        }))
    }

    /// Lets the outdoor temperature follow the real weather again. Returns the command
    /// that undoes it.
    fn follow_weather(&mut self, now: Moment) -> Result<Option<Command>, Refused> {
        let real = self.building.weather().ok_or(Refused::NoRealWeather)?;
        let Some(temperature) = self.outdoors.by_hand() else {
            return Ok(None);
        };
        let real = real.at(now.date_time(), self.building.start().date());
        let (point, old) = (outdoor_point(), Value::Number(temperature));
        let new = Value::Number(real.temperature);
        self.points
            .list_physical(now, &point, Change::Auto, old, new)?;
        self.outdoors.switch(now, None);
        Ok(Some(Command::ChangePhysically { point, value: old }))
    }

    /// Gives the building real weather. It decides over the temperature too, unless the
    /// building had real weather already and a person has set the temperature in its place.
    fn use_weather(
        &mut self,
        now: Moment,
        year: Id,
        from: Option<NaiveDate>,
    ) -> Result<Option<Undo>, Refused> {
        let today = now.date_time().date();
        let known = weather::years().get(&year);
        let weather = RealWeather {
            // An unknown year is refused below, whatever the day is.
            from: from.unwrap_or_else(|| known.map_or(today, |it| it.same_day(today))),
            year,
            since: Some(today),
        };
        let had_real = self.building.weather().is_some();
        let by_hand = self.outdoors.by_hand().filter(|_| had_real);
        let undo = self.edit(now, Edit::UseWeather(weather))?;
        if undo.is_some() {
            self.outdoors.switch(now, by_hand);
        }
        Ok(undo)
    }

    /// Shows the outdoor temperature as it is now.
    fn show_outdoors(&mut self) {
        let temperature = Value::Number(self.outdoors.now().temperature);
        let shown = self.points.follow_building(&outdoor_point(), temperature);
        shown.expect("a building with a plant has the point, and the weather fits it");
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
            BuildingChange::Removed { equipment } | BuildingChange::Replaced { equipment, .. } => {
                Some(self.points.orders_of(equipment))
            }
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
                if changes.is_empty() && old.value() != value {
                    changes.push(BuildingChange::Setting {
                        equipment: equipment.clone(),
                        setting: setting.clone(),
                        old: old.value(),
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
            by_hand: self.outdoors.by_hand(),
        }))
    }

    fn take_back(&mut self, now: Moment) -> Result<(), Refused> {
        let mut undo = self.undo.pop().ok_or(Refused::NothingToUndo)?;
        // Your own equipment may be of another version than before the change.
        if let Undo::Building { building, .. } = &mut undo
            && building.types() != self.building.types()
        {
            match building.with_types(self.building.types().clone()) {
                Ok(it) => *building = Arc::new(it),
                Err(problem) => {
                    // It can be taken back when the files are as they were.
                    self.undo.push(undo);
                    return Err(Refused::BadBuilding(problem));
                }
            }
        }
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
                by_hand,
            } => {
                self.put_in(self.with_film_now(&building));
                let mut all = changes.iter();
                if all.any(|it| matches!(it, BuildingChange::Weather { .. })) {
                    self.outdoors.switch(now, by_hand);
                }
                if self.plant.is_some() {
                    self.points.restore_orders(orders);
                }
                for (point, had) in points {
                    // It is gone if your own type of equipment has lost it since.
                    let _ = self.points.put_back(&point, had);
                }
                for change in changes.into_iter().rev() {
                    self.points.list(now, change.reversed());
                }
            }
        }
        self.points.mark_as_undo(listed);
        Ok(())
    }

    /// Goes on with your own types of equipment as they are now. Whatever is wrong with
    /// one of them, the building keeps the version that it had.
    fn use_equipment(&mut self, own: OwnTypes) {
        let mut building = Arc::clone(&self.building);
        let mut problems = Vec::new();
        for change in changes(building.types(), &own) {
            let mut types = building.types().clone();
            let (id, is_gone) = match change {
                TypeChange::Put(id, it) => {
                    types.insert(id.clone(), it);
                    (id, false)
                }
                TypeChange::Remove(id) => {
                    types.remove(&id);
                    (id, true)
                }
            };
            match building.with_types(types) {
                Ok(it) => building = Arc::new(it),
                Err(reason) => {
                    let message = if is_gone {
                        "the folder is gone, but equipment in the building is of this type. Put \
                         the folder back, or remove that equipment. Until then, it goes on as it was"
                            .to_owned()
                    } else {
                        format!(
                            "equipment in the building cannot be like this: {reason}. Until this is \
                             corrected, it goes on as it was"
                        )
                    };
                    problems.push(Problem::new(&file_in(id.as_str()), "", message));
                }
            }
        }
        if !Arc::ptr_eq(&building, &self.building) {
            self.put_in(building);
        }
        self.equipment_problems = own.problems;
        self.equipment_problems.extend(problems);
    }

    /// Replaces the building. Everything that is in both keeps its state, which is
    /// found by id.
    fn put_in(&mut self, building: Arc<Building>) {
        if let Some(plant) = &self.plant {
            let mut points = Points::default();
            add_weather(&self.outdoors, &mut points);
            add_people(&building, &mut points);
            self.plant = Some(plant.rebuilt(&building, self.outdoors.now(), &mut points));
            points.continue_from(mem::take(&mut self.points));
            self.points = points;
            self.controllers = mem::take(&mut self.controllers).rebuilt(&building);
            self.electronics = mem::take(&mut self.electronics).rebuilt(&building);
            self.passed = None;
        }
        self.building = building;
        self.compare_with_saved();
        self.replaced.send_replace(());
    }

    fn compare_with_saved(&mut self) {
        self.has_unsaved_changes = !self.building_to_save().is_same_in_files(&self.saved);
    }

    fn set_film(&mut self, film: Film) -> Result<(), String> {
        film.validate().map_err(|report| {
            let reasons = report.iter().map(|(at, why)| format!("{at}: {why}"));
            reasons.collect::<Vec<_>>().join("; ")
        })?;
        if self.building.film() != Some(&film) {
            // Nothing that runs depends on it, so everything else stays as it is.
            self.building = Arc::new(self.building.with_film(Some(film)));
            self.compare_with_saved();
            self.replaced.send_replace(());
        }
        Ok(())
    }

    fn keep(&mut self, now: Moment) {
        self.kept = Some(Kept {
            moment: self.save_moment(now),
            building: Arc::clone(&self.building),
            undo: self.undo.clone(),
            activity: self.points.activity().to_vec(),
            logs: self.logs.clone(),
            passed: Passed {
                air: owned(self.air_passing()),
                water: owned(self.water_passing()),
                electricity: owned(self.electricity_passing()),
                refrigerant: self.refrigerant_circuits().to_vec(),
            },
        });
    }

    /// Goes back to the kept moment. The clock hears about it in [`Simulated::take_jump`].
    fn go_back(&mut self, keep: bool) -> Result<(), String> {
        let kept = self.kept.take().ok_or("no moment is kept")?;
        let mut building = self.with_film_now(&kept.building);
        // Your own equipment may be of another version by now. If the building cannot be with
        // it, it goes on as it was, as after a change of the files.
        if building.types() != self.building.types()
            && let Ok(it) = building.with_types(self.building.types().clone())
        {
            building = Arc::new(it);
        }
        let Self {
            outdoors,
            mut points,
            plant,
            mut controllers,
            electronics,
            random,
            ..
        } = Self::at_moment((*building).clone(), &kept.moment);
        points.set_activity(kept.activity.clone());
        controllers.keep_programs_of(mem::take(&mut self.controllers));
        self.outdoors = outdoors;
        self.points = points;
        self.plant = plant;
        self.controllers = controllers;
        self.electronics = electronics;
        self.random = random;
        self.undo.clone_from(&kept.undo);
        self.passed = Some(kept.passed.clone());
        self.logs.go_back_to(&kept.logs);
        self.returns += 1;
        self.jump = Some((kept.moment.now(), kept.moment.random()));
        let is_other = *building != *self.building;
        if is_other {
            self.building = building;
        }
        self.kept = keep.then_some(kept);
        self.compare_with_saved();
        if is_other {
            self.replaced.send_replace(());
        }
        Ok(())
    }
}

fn owned<'a, K: Clone + 'a, V>(passing: impl Iterator<Item = (&'a K, V)>) -> Vec<(K, V)> {
    passing.map(|(id, it)| (id.clone(), it)).collect()
}

fn tell(listener: &mut Option<Listener>, domain: Domain) {
    if let Some(listener) = listener {
        listener(domain);
    }
}

/// The network can only see the weather through a sensor.
fn add_weather(outdoors: &Outdoors, points: &mut Points) {
    let mut temperature = Building::setting_specs()
        .into_iter()
        .find(|it| it.id.as_str() == OUTDOOR_TEMPERATURE)
        .expect("every building has an outdoor temperature");
    let first = Value::Number(outdoors.now().temperature);
    let PointId { device, point } = outdoor_point();
    temperature.id = point;
    points.add(device, PointSpec::new(temperature, Kind::Physical), first);
}

/// How many people work in each room is set by hand. The network can only see what
/// they do to the air.
fn add_people(building: &Building, points: &mut Points) {
    for room in building.rooms() {
        let PointId { device, point } = people_in(&room.id);
        let people = ValueSpec::number(point.as_str(), "people", 0.0, room.most_people());
        let first = Value::Number(room.planned_people());
        points.add(device, PointSpec::new(people, Kind::Physical), first);
    }
}

fn outdoor_point() -> PointId {
    PointId::new(id(OUTDOOR), id("temperature"))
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
            Request::Listen(listener) => self.listener = Some(listener),
            Request::Saved(building) => {
                self.saved = building;
                self.compare_with_saved();
            }
            Request::SetFilm { film, answer } => answer(self.set_film(film)),
            Request::Keep(answer) => {
                self.keep(now);
                answer(Ok(()));
            }
            Request::Return { keep, answer } => answer(self.go_back(keep)),
            Request::UseEquipment(own) => self.use_equipment(own),
            // The equipment may be gone by now.
            Request::Decide {
                equipment,
                decision,
            } => {
                if let Some(program) = self.controllers.program_mut(&equipment) {
                    program.decide(decision);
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
        // The request may have brought equipment into the building.
        self.controllers.note_new_setpoints(&self.points);
    }

    fn take_jump(&mut self) -> Option<(Moment, Random)> {
        self.jump.take()
    }

    /// The physics and the equipment join here, in a fixed order: power, controllers,
    /// actuators, physics, sensors.
    fn step(&mut self, now: Moment, random: &mut Random) {
        if let Some(plant) = &mut self.plant {
            plant.follow_breakers(&self.points);
            self.electronics
                .step(|equipment| plant.has_power(equipment));
        }
        let mut logs = mem::take(&mut self.logs);
        logs.take(now, self.points.readings(), |device| self.is_silent(device));
        self.logs = logs;
        self.controllers
            .run(now, &mut self.points, &self.electronics);
        self.points.move_actuators();
        if self.plant.is_some() {
            self.outdoors.step(now, &self.building);
            self.show_outdoors();
        }
        tell(&mut self.listener, Domain::Control);
        if let Some(plant) = &mut self.plant {
            let controllers = &self.controllers;
            plant.ask_custom_parts(|equipment, part| controllers.asked_of(equipment, part));
            let works = |equipment: &Id| self.electronics.work(equipment);
            plant.step(
                now.date_time(),
                self.outdoors.now(),
                &mut self.points,
                works,
                |domain| tell(&mut self.listener, domain),
            );
            for breaker in plant.just_tripped(&self.points) {
                self.points.trip(now, &breaker);
            }
        }
        self.passed = None;
        self.points.measure(random);
        self.controllers.note_setpoints(&self.points);
        self.random = random.clone();
        tell(&mut self.listener, Domain::Sensors);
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
