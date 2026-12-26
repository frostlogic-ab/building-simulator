//! The talk with the program of one piece of equipment, on a thread of its own.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::convert::Infallible;
use std::io::{self, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use super::connection::{Connection, LONGEST};
use super::found::Found;
use super::message::{self, Described, DescribedPart, DescribedPoint, ToProgram, VERSION, Wrong};
use super::permissions::Permissions;
use super::process::Process;
use super::{
    Answer, Chosen, Launch, Order, Orders, Ports, ProgramOrder, ProgramState, Status, TIME_TO_END,
};
use crate::clock::{Control, Hold, Moment, STEP, Waited, wall_time};
use crate::equipment::description::{self, MovedBy, Timing};
use crate::equipment::{EquipmentType, PartValues, interfaces};
use crate::model::Id;
use crate::model::equipment::Equipment;
use crate::model::values::Value;
use crate::points::PointId;
use crate::simulation::{Request, Simulation};

/// How often to look for something that nobody tells about.
const POLL: Duration = Duration::from_millis(20);

/// A program that takes longer than this for an answer is waited for, as far as
/// people are concerned. In real time.
const NOTICEABLE: Duration = Duration::from_millis(500);

/// How long a program that runs freely may take for an answer, in real time, when
/// its description does not say.
const FREE_TIME_LIMIT: Duration = Duration::from_secs(5);

/// How many messages a program that runs freely can have before it, without an
/// answer to the first. Then it gets no more until it answers.
const MOST_UNANSWERED: usize = 100;

/// How long a program with a time limit may at least take until it connects. To start
/// is more work than to answer.
const TIME_TO_START: Duration = Duration::from_secs(10);

const YOU_START_IT: &str = "you start this program yourself, so the simulator cannot";
const YOU_STOPPED_IT: &str = "you stopped it";
const STARTS_AGAIN: &str = "it is being started again";
const YOURS_COMES: &str = "it waits for the one that you start";
const NOT_ALLOWED: &str = "nobody has allowed this program to start yet";

/// What a program is told about its equipment before the first step, and how it runs. When
/// any of it changes, the program must start anew.
#[derive(Clone, Debug, PartialEq)]
pub struct Terms {
    equipment: Id,
    type_id: Id,
    pub program: description::Program,
    /// The simulated steps from one round to the next.
    interval: u64,
    sensors: Vec<Described>,
    actuators: Vec<Described>,
    /// Every actuator with a sensor for its position.
    positions: Vec<Id>,
    /// The setpoints and statuses.
    points: Vec<DescribedPoint>,
    parts: Vec<DescribedPart>,
}

impl Terms {
    /// `None` when `equipment`, which is of `equipment_type`, has no program.
    pub fn of(equipment: &Equipment, equipment_type: &EquipmentType) -> Option<Self> {
        let program = equipment_type.program()?.clone();
        let actuators = equipment_type.actuators.iter();
        let motors = actuators.filter_map(|it| match &it.by {
            MovedBy::Motor(motor) => Some((&it.id, motor)),
            MovedBy::Hand { .. } => None,
        });
        let told = motors.clone();
        let told = told.filter(|(_, it)| it.position_sensor.is_some());
        let sensors = equipment_type.sensors.iter().map(|it| Described {
            id: it.id.clone(),
            unit: it.range.unit.clone(),
            min: it.range.min,
            max: it.range.max,
        });
        let points = equipment_type.points.iter();
        let parts = interfaces(equipment, equipment_type).into_iter();
        let controller = equipment_type.controller.as_ref();
        Some(Self {
            equipment: equipment.id.clone(),
            type_id: equipment.type_id.clone(),
            program,
            interval: controller.map_or(1, |it| it.interval_steps()),
            sensors: sensors.collect(),
            positions: told.map(|(id, _)| id.clone()).collect(),
            actuators: motors
                .map(|(id, _)| Described {
                    id: id.clone(),
                    unit: "%".to_owned(),
                    min: 0.0,
                    max: 100.0,
                })
                .collect(),
            points: points.filter_map(DescribedPoint::of).collect(),
            parts: parts.map(DescribedPart::from).collect(),
        })
    }
}

pub struct Session {
    control: Control<Request>,
    listener: TcpListener,
    /// Where to listen when a person wants to start the program all of a sudden.
    ports: Ports,
    /// Whether `listener` has one of those.
    is_at_known_port: bool,
    program: description::Program,
    permissions: Permissions,
    /// What people ask for.
    asked: Receiver<Order>,
    /// The other end of `asked`, for the simulation to pass orders on.
    orders: Orders,
    /// How long the program may take for an answer, in real time.
    time_limit: Option<Duration>,
    /// The simulated steps from one round to the next.
    interval: u64,
    sensors: Vec<Described>,
    actuators: Vec<Described>,
    points: Vec<DescribedPoint>,
    parts: Vec<DescribedPart>,
    /// Those whose energy did not add up in the last round.
    unbalanced: BTreeSet<Id>,
    wanted: Arc<Wanted>,
    /// `None` while the building does not wait for the program. It never waits for
    /// one that runs freely.
    hold: Option<Hold<Request>>,
    /// Whether a program has ever been ready.
    was_ready: bool,
    status: Status,
    /// Whether the simulation knows the status.
    is_reported: bool,
    /// That of the equipment when it was last seen.
    life: Option<Arc<()>>,
}

/// Why the talk is over.
enum Over {
    /// The run has ended, or another talk takes the place of this one.
    Ended,
    /// The program has left, or cannot be understood. The text is for people.
    Gone(String),
    /// Someone wants it to stop.
    Stopped(Answer),
    /// Someone wants it to start again.
    Restarted(Answer),
    /// A person wants to start it, in place of the simulator.
    Yours(Answer),
}

/// Whatever is wrong with a connection, the program cannot be reached.
impl From<io::Error> for Over {
    fn from(_: io::Error) -> Self {
        Self::Gone("it closed the connection".to_owned())
    }
}

/// What to look up for the program.
struct Wanted {
    equipment: Id,
    type_id: Id,
    sensors: Vec<PointId>,
    /// Every actuator with a sensor for its position.
    positions: Vec<PointId>,
}

/// The equipment as its program may know it.
struct Seen {
    life: Arc<()>,
    sensors: BTreeMap<Id, Value>,
    positions: BTreeMap<Id, Value>,
    /// What each setpoint asked for at the end of the last step.
    setpoints: BTreeMap<Id, Value>,
    /// What reaches each part whose physics it calculates.
    parts: BTreeMap<Id, PartValues>,
    /// The heat that does not add up in some of them, in W. Below zero, it came from
    /// nowhere.
    missing: BTreeMap<Id, f64>,
}

/// A message that a program that runs freely has not answered yet.
struct Unanswered {
    since: Instant,
    /// The life of the equipment that a step was about. `None` for a reset.
    step: Option<Arc<()>>,
}

impl Wanted {
    /// `None` when the equipment is not in the building.
    fn look_up(&self, simulation: &Simulation) -> Option<Seen> {
        let mut equipment = simulation.building().equipment().iter();
        let is_there = equipment.any(|it| it.id == self.equipment && it.type_id == self.type_id);
        let program = simulation.programs().get(&self.equipment);
        let program = program.filter(|_| is_there)?;
        let measured = |ids: &[PointId]| {
            let values = ids.iter().filter_map(|id| {
                let reading = simulation.points().reading_inside(id)?;
                Some((id.point.clone(), reading.measured?))
            });
            values.collect()
        };
        let (mut parts, mut missing) = (BTreeMap::new(), BTreeMap::new());
        for it in simulation.custom_parts(&self.equipment) {
            missing.extend(it.missing.map(|heat| (it.part.clone(), heat)));
            parts.insert(it.part.clone(), it.reaching);
        }
        Some(Seen {
            parts,
            missing,
            life: Arc::clone(&program.life),
            sensors: measured(&self.sensors),
            positions: measured(&self.positions),
            setpoints: program.setpoints(),
        })
    }
}

impl Session {
    /// The clock is held from here on, unless the program runs freely. `is_yours` says
    /// whether a person starts the program.
    pub fn new(
        terms: Terms,
        (timing, is_yours): (Timing, bool),
        permissions: Permissions,
        control: Control<Request>,
        (listener, port): (TcpListener, u16),
        ports: Ports,
    ) -> Self {
        let Terms {
            equipment,
            type_id,
            program,
            interval,
            sensors,
            actuators,
            positions,
            points,
            parts,
        } = terms;
        let with_equipment = |ids: Vec<Id>| {
            let ids = ids.into_iter();
            ids.map(|it| PointId::new(equipment.clone(), it)).collect()
        };
        let (order, asked) = channel();
        let mut session = Self {
            control,
            listener,
            ports,
            is_at_known_port: is_yours,
            permissions,
            asked,
            orders: Orders(order),
            time_limit: program.time_limit_s.map(Duration::from_secs_f64),
            interval,
            wanted: Arc::new(Wanted {
                sensors: with_equipment(sensors.iter().map(|it| it.id.clone()).collect()),
                positions: with_equipment(positions),
                equipment: equipment.clone(),
                type_id,
            }),
            sensors,
            actuators,
            points,
            parts,
            unbalanced: BTreeSet::new(),
            hold: None,
            was_ready: false,
            status: Status {
                port,
                timing,
                state: ProgramState::WaitingToConnect,
                is_yours,
                file: program.file().map(str::to_owned),
                folder: program.folder.clone(),
                launch: None,
                ended: None,
                problem: None,
                output: super::Output::default(),
                messages: super::Messages::default(),
            },
            program,
            is_reported: false,
            life: None,
        };
        session.hold_clock();
        session
    }

    pub fn orders(&self) -> Orders {
        self.orders.clone()
    }

    /// Talks to the program until the run ends. The simulator starts it when its
    /// description says how, unless a person wants to do that. When it is over, another
    /// one can come. The run does not wait for any of them when this returns.
    pub fn run(mut self) -> Chosen {
        let mut start = None;
        loop {
            let over = if self.status.is_yours {
                self.run_yours()
            } else {
                self.run_started(start.take())
            };
            match over {
                Over::Yours(answer) => {
                    self.wait_for_yours();
                    answer(Ok(()));
                }
                Over::Restarted(answer) => {
                    self.status.is_yours = false;
                    start = Some(answer);
                }
                Over::Ended | Over::Gone(_) | Over::Stopped(_) => break,
            }
        }
        self.hold = None;
        self.set_state(ProgramState::Gone);
        let yours_at = (self.listener, self.status.port);
        Chosen {
            timing: self.status.timing,
            yours_at: self.status.is_yours.then_some(yours_at),
        }
    }

    /// From now on, a person starts the program. The building waits for it as it does for
    /// one that has never been there.
    fn wait_for_yours(&mut self) {
        if !self.is_at_known_port
            && let Some((listener, port)) = self.ports.listen_on_free()
        {
            self.listener = listener;
            self.status.port = port;
            self.is_at_known_port = true;
        }
        self.status.is_yours = true;
        self.status.ended = None;
        self.status.problem = None;
        self.is_reported = false;
        self.was_ready = false;
        self.hold_clock();
    }

    /// Talks to one program after the other that a person starts. Returns when the run has
    /// ended, or when the simulator is to start it.
    fn run_yours(&mut self) -> Over {
        let mut is_awaited = true;
        loop {
            let state = if is_awaited {
                ProgramState::WaitingToConnect
            } else {
                ProgramState::Gone
            };
            let over = match self.next_connection(None, state) {
                Ok(stream) => {
                    self.status.problem = None;
                    self.talk(stream, None)
                }
                Err(over) => over,
            };
            match over {
                Over::Ended => return Over::Ended,
                Over::Gone(why) => {
                    // The building waits until one has been ready, so that it is
                    // there from the first step on.
                    is_awaited &= !self.was_ready;
                    if !is_awaited {
                        self.leave(why);
                    }
                }
                Over::Stopped(answer) => {
                    is_awaited = false;
                    self.leave(YOU_STOPPED_IT);
                    answer(Ok(()));
                }
                Over::Yours(answer) => {
                    is_awaited = true;
                    self.wait_for_yours();
                    answer(Ok(()));
                }
                Over::Restarted(answer) => {
                    self.leave(STARTS_AGAIN);
                    return Over::Restarted(answer);
                }
            }
        }
    }

    /// Starts the program, and again whenever someone asks for that. Returns when the run
    /// has ended, or when a person is to start it.
    fn run_started(&mut self, mut answer: Option<Answer>) -> Over {
        loop {
            let over = match self.start_and_talk(answer.take()) {
                Over::Gone(why) => {
                    self.leave(why);
                    self.wait_for_start()
                }
                Over::Stopped(done) => {
                    self.leave(YOU_STOPPED_IT);
                    done(Ok(()));
                    self.wait_for_start()
                }
                over => over,
            };
            match over {
                Over::Restarted(start) => answer = Some(start),
                over => return over,
            }
        }
    }

    /// Starts the program if a person has allowed it, and asks for that otherwise.
    /// Returns when it has ended. `answer` hears whether it could be started.
    fn start_and_talk(&mut self, mut answer: Option<Answer>) -> Over {
        let mut tell = |outcome| {
            if let Some(answer) = answer.take() {
                answer(outcome);
            }
        };
        let cannot = |error| format!("it could not be started: {error}");
        let found = loop {
            // Always anew, because the files may have changed since.
            let found = match Found::find(&self.program) {
                Ok(Some(found)) => found,
                Ok(None) => return Over::Gone(YOU_START_IT.to_owned()),
                Err(error) => {
                    tell(Err(cannot(&error)));
                    return Over::Gone(cannot(&error));
                }
            };
            self.status.launch = Some(Launch {
                has_changed: self.permissions.is_changed(&found),
                program: found.clone(),
            });
            self.is_reported = false;
            if self.permissions.is_allowed(&found) {
                break found;
            }
            tell(Err(NOT_ALLOWED.to_owned()));
            if let Err(over) = self.wait_for_permission(&found) {
                return over;
            }
        };
        let process = Process::start(&found, self.status.port, &self.status.output);
        let mut process = match process {
            Ok(process) => process,
            Err(error) => {
                tell(Err(cannot(&error)));
                return Over::Gone(cannot(&error));
            }
        };
        self.status.problem = None;
        self.status.ended = None;
        tell(Ok(()));

        let state = ProgramState::WaitingToConnect;
        let over = match self.next_connection(Some(&mut process), state) {
            Ok(stream) => self.talk(stream, Some(&mut process)),
            Err(over) => over,
        };
        // One that does not answer will not end by itself either.
        let time = if self.status.state == ProgramState::NotAnswering {
            Duration::ZERO
        } else {
            TIME_TO_END
        };
        // The building goes on at once, however long the program takes to end.
        match over {
            Over::Gone(why) => {
                self.leave(&why);
                match process.end(time) {
                    Some(status) => Over::Gone(format!("it ended ({status})")),
                    None => Over::Gone(why),
                }
            }
            over => {
                match &over {
                    Over::Stopped(_) => self.leave(YOU_STOPPED_IT),
                    Over::Restarted(_) => self.leave(STARTS_AGAIN),
                    Over::Yours(_) => self.leave(YOURS_COMES),
                    Over::Ended | Over::Gone(_) => self.hold = None,
                }
                process.end(time);
                over
            }
        }
    }

    /// Asks people for permission to start `program`. Returns when it is worth to look
    /// again whether there is one.
    fn wait_for_permission(&mut self, program: &Found) -> Result<(), Over> {
        self.status.ended = None;
        loop {
            // It also comes from a question about other equipment of the same type.
            if self.permissions.is_allowed(program) {
                return Ok(());
            }
            self.is_in_building()?;
            self.set_state(ProgramState::NeedsPermission);
            match self.asked.recv_timeout(POLL) {
                Ok(Order::Allow(fingerprint)) => {
                    // Otherwise the person has seen another one than this.
                    if fingerprint == program.fingerprint
                        && let Err(error) = self.permissions.allow(program)
                    {
                        self.tell_people(&format!(
                            "your permission counts only until the building is closed: {error}"
                        ));
                    }
                    return Ok(());
                }
                Ok(Order::Give(ProgramOrder::Start, answer)) => {
                    answer(Err(NOT_ALLOWED.to_owned()));
                }
                Ok(Order::Give(ProgramOrder::Stop, answer)) => {
                    answer(Ok(()));
                    return Err(Over::Gone("you did not allow it to start".to_owned()));
                }
                Ok(Order::Give(order, answer)) => self.obey(order, answer)?,
                Ok(Order::End) => return Err(Over::Ended),
                Err(_) => {}
            }
        }
    }

    /// Waits until someone wants the program to start, or to start it. Gives that, or that
    /// the run has ended.
    fn wait_for_start(&mut self) -> Over {
        loop {
            if self.is_in_building().is_err() {
                return Over::Ended;
            }
            self.set_state(ProgramState::Gone);
            match self.asked.recv_timeout(POLL) {
                Ok(Order::Give(ProgramOrder::Stop, answer)) => answer(Ok(())),
                Ok(Order::Give(order, answer)) => {
                    if let Err(over) = self.obey(order, answer) {
                        return over;
                    }
                }
                Ok(Order::End) => return Over::Ended,
                Ok(Order::Allow(_)) | Err(_) => {}
            }
        }
    }

    /// Waits for a program to connect, and is in `state` until then. `Gone` when
    /// `process` has ended instead.
    fn next_connection(
        &mut self,
        mut process: Option<&mut Process>,
        state: ProgramState,
    ) -> Result<TcpStream, Over> {
        let limit = match (&process, self.status.timing) {
            (Some(_), Timing::InStep) => self.time_limit.map(|it| it.max(TIME_TO_START)),
            _ => None,
        };
        let deadline = limit.map(|it| (it, wall_time() + it));
        loop {
            // It has to come first, or a program that connects and ends at once
            // would never be heard.
            let has_ended = process.as_mut().is_some_and(|it| it.has_ended());
            if let Ok((stream, _)) = self.listener.accept() {
                return Ok(stream);
            }
            if has_ended {
                return Err(Over::Gone("it ended".to_owned()));
            }
            if let Some((limit, _)) = deadline.filter(|(_, it)| wall_time() >= *it) {
                return Err(Over::Gone(too_late("did not connect", limit)));
            }
            self.take_order()?;
            self.is_in_building()?;
            self.set_state(state);
            thread::sleep(POLL);
        }
    }

    /// Talks to one program until it is over.
    fn talk(&mut self, stream: TcpStream, process: Option<&mut Process>) -> Over {
        let mut connection = match Connection::new(stream, self.status.messages.clone()) {
            Ok(connection) => connection,
            Err(error) => return error.into(),
        };
        let Err(over) = self
            .greet(&mut connection)
            .and_then(|()| self.converse(&mut connection, process));
        let is_there = self.status.state != ProgramState::NotAnswering;
        if is_there && !matches!(over, Over::Gone(_)) {
            // The building does not wait for it any more.
            self.hold = None;
            stop(&mut connection);
        }
        over
    }

    /// Goes on in the other way whenever a person changes the timing.
    fn converse(
        &mut self,
        connection: &mut Connection,
        mut process: Option<&mut Process>,
    ) -> Result<Infallible, Over> {
        let mut is_first = true;
        loop {
            match self.status.timing {
                Timing::InStep => {
                    self.keep_in_step(connection, process.as_deref_mut(), &mut is_first)?;
                }
                Timing::FreeRunning => self.run_freely(connection, &mut is_first)?,
            }
        }
    }

    fn greet(&mut self, connection: &mut Connection) -> Result<(), Over> {
        let hello = ToProgram::Hello {
            version: VERSION,
            equipment: &self.wanted.equipment,
            step_s: self.interval as f64 * STEP.as_secs_f64(),
            sensors: &self.sensors,
            actuators: &self.actuators,
            points: &self.points,
            parts: &self.parts,
        };
        connection.say(&hello)?;
        let limit = self.time_limit.filter(|_| self.is_in_step());
        let deadline = limit.map(|it| (it, wall_time() + it));
        let answer = loop {
            if let Some(answer) = self.hear(connection)? {
                break answer;
            }
            if let Some((limit, _)) = deadline.filter(|(_, it)| wall_time() >= *it) {
                return Err(Over::Gone(too_late("did not answer", limit)));
            }
        };
        if let Err(wrong) = message::ready(&answer) {
            // It may speak another version, so nothing more can be said.
            let why = format!("it did not say that it is ready: {wrong}");
            self.complain(connection, wrong)?;
            return Err(Over::Gone(why));
        }
        self.was_ready = true;
        self.status.ended = None;
        if self.hold.is_none() {
            self.hold_clock();
        }
        self.set_state(self.at_work());
        Ok(())
    }

    // In step.

    /// Lets the program do its work in every round, while the clock stands still. Returns
    /// when it is to run freely.
    fn keep_in_step(
        &mut self,
        connection: &mut Connection,
        mut process: Option<&mut Process>,
        is_first: &mut bool,
    ) -> Result<(), Over> {
        while self.is_in_step() {
            if !self.next_round(process.as_deref_mut())? {
                break;
            }
            let (now, Some(seen)) = self.look()? else {
                self.wait_for_equipment()?;
                continue;
            };
            let starts_anew = !self.is_same_life(&seen) && !*is_first;
            self.set_state(ProgramState::InStep);
            if starts_anew {
                let answer = self.ask(connection, &ToProgram::Reset)?;
                if let Some(Err(wrong)) = answer.as_deref().map(message::done) {
                    self.complain(connection, wrong)?;
                }
            }
            *is_first = false;
            self.tell_energy(connection, &seen)?;
            let step = ToProgram::Step {
                time_ms: now.milliseconds(),
                sensors: &seen.sensors,
                positions: &seen.positions,
                setpoints: &seen.setpoints,
                parts: &seen.parts,
            };
            // An answer that came too late is about a time that is long gone. The
            // next round is at another one.
            let Some(answer) = self.ask(connection, &step)? else {
                continue;
            };
            self.carry_out(connection, &answer)?;
            if let Some(hold) = &self.hold {
                hold.run_until(now.step() + self.interval);
            }
        }
        Ok(())
    }

    /// Waits until the clock stands still for the next round. Rounds are always at
    /// the same times, whenever the program connected. `false` when the program is to run
    /// freely instead.
    fn next_round(&mut self, mut process: Option<&mut Process>) -> Result<bool, Over> {
        while self.is_in_step() {
            let Some(hold) = &self.hold else {
                self.hold_clock();
                continue;
            };
            match hold.wait_at_most(POLL) {
                Waited::Ended => return Err(Over::Ended),
                Waited::Here(now) => {
                    let round = now.step().next_multiple_of(self.interval);
                    // Also at a high speed, where the clock is always here in time.
                    self.take_order()?;
                    if !self.is_in_step() {
                        break;
                    }
                    if round == now.step() {
                        return Ok(true);
                    }
                    if let Some(hold) = &self.hold {
                        hold.run_until(round);
                    }
                }
                // The building may be paused for hours.
                Waited::NotYet => {
                    self.take_order()?;
                    if process.as_mut().is_some_and(|it| it.has_ended()) {
                        return Err(Over::Gone("it ended".to_owned()));
                    }
                }
            }
        }
        Ok(false)
    }

    /// Lets the building go on until the equipment is back in it.
    fn wait_for_equipment(&mut self) -> Result<(), Over> {
        self.hold = None;
        while self.look()?.1.is_none() {
            self.take_order()?;
            thread::sleep(POLL);
        }
        self.hold_clock();
        Ok(())
    }

    /// Without a time limit it waits for ever: the program may stand at a breakpoint.
    /// With one, the building goes on after that. `None` when the answer came too
    /// late. The clock is then held again.
    fn ask(
        &mut self,
        connection: &mut Connection,
        message: &ToProgram<'_>,
    ) -> Result<Option<Vec<u8>>, Over> {
        connection.say(message)?;
        let asked = wall_time();
        let mut is_late = false;
        loop {
            if let Some(answer) = self.hear(connection)? {
                if is_late {
                    self.status.ended = None;
                    self.hold_clock();
                }
                self.set_state(self.at_work());
                return Ok((!is_late).then_some(answer));
            }
            // A person can change the timing in the meantime, and with it the limit.
            let limit = self.limit();
            let waited = asked.elapsed();
            if limit.is_none() && self.hold.is_none() {
                is_late = false;
                self.status.ended = None;
                self.hold_clock();
            }
            if is_late {
                self.is_in_building()?;
                self.set_state(ProgramState::NotAnswering);
            } else if limit.is_some_and(|it| waited >= it) {
                is_late = true;
                self.stop_waiting();
                self.hold = None;
            } else if waited >= NOTICEABLE {
                self.set_state(self.while_waiting());
            }
        }
    }

    // Free running.

    /// Tells the program what is measured in every round and uses the newest answer.
    /// The building waits for nothing. Returns when the program is to run in step, and has
    /// answered all that it was told until then.
    fn run_freely(&mut self, connection: &mut Connection, is_first: &mut bool) -> Result<(), Over> {
        let mut unanswered: VecDeque<Unanswered> = VecDeque::new();
        let mut last_round = None;
        loop {
            if self.is_in_step() && unanswered.is_empty() {
                return Ok(());
            }
            if let Some(answer) = self.hear(connection)? {
                let Some(asked) = unanswered.pop_front() else {
                    let wrong = Wrong::message("nothing was asked, so there is nothing to answer");
                    self.complain(connection, wrong)?;
                    continue;
                };
                let is_late = self.is_late(&asked);
                if !is_late || unanswered.is_empty() {
                    self.status.ended = None;
                    self.set_state(self.at_work());
                }
                match asked.step {
                    None => {
                        if let Err(wrong) = message::done(&answer) {
                            self.complain(connection, wrong)?;
                        }
                    }
                    // Only when it is about the equipment that is there now.
                    Some(life) if !is_late && self.is_life(&life) => {
                        self.carry_out(connection, &answer)?;
                    }
                    Some(_) => {}
                }
            }
            if unanswered.front().is_some_and(|it| self.is_late(it)) {
                self.hold = None;
                if self.status.state != ProgramState::NotAnswering {
                    self.stop_waiting();
                }
                self.is_in_building()?;
                self.set_state(ProgramState::NotAnswering);
                continue;
            }
            if self.is_in_step() {
                // The building waits from here on, and the program is told nothing more
                // until it has caught up.
                if self.hold.is_none() {
                    self.hold_clock();
                }
                let oldest = unanswered.front();
                if oldest.is_some_and(|it| it.since.elapsed() >= NOTICEABLE) {
                    self.status.ended = None;
                    self.set_state(ProgramState::WaitingForAnswer);
                }
                continue;
            }

            let round = self.control.status().now.step() / self.interval;
            if last_round == Some(round) || unanswered.len() >= MOST_UNANSWERED {
                continue;
            }
            last_round = Some(round);
            let (now, Some(seen)) = self.look()? else {
                continue;
            };
            let starts_anew = !self.is_same_life(&seen) && !*is_first;
            *is_first = false;
            self.set_state(ProgramState::FreeRunning);
            if starts_anew {
                connection.say(&ToProgram::Reset)?;
                unanswered.push_back(Unanswered {
                    since: wall_time(),
                    step: None,
                });
            }
            self.tell_energy(connection, &seen)?;
            connection.say(&ToProgram::Step {
                time_ms: now.milliseconds(),
                sensors: &seen.sensors,
                positions: &seen.positions,
                setpoints: &seen.setpoints,
                parts: &seen.parts,
            })?;
            unanswered.push_back(Unanswered {
                since: wall_time(),
                step: Some(seen.life),
            });
        }
    }

    // Both.

    /// The next answer, if it comes within a moment.
    fn hear(&mut self, connection: &mut Connection) -> Result<Option<Vec<u8>>, Over> {
        match connection.hear() {
            Ok(Some(answer)) => Ok(Some(answer)),
            Ok(None) if self.control.has_ended() => Err(Over::Ended),
            Ok(None) => self.take_order().map(|()| None),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                let message = format!("a line can have {LONGEST} bytes at most");
                let why = format!("it sent a line that is too long: {message}");
                self.complain(connection, Wrong::message(message))?;
                Err(Over::Gone(why))
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Tells the program and the people when the energy of a part stops adding up.
    fn tell_energy(&mut self, connection: &mut Connection, seen: &Seen) -> Result<(), Over> {
        for (part, missing) in &seen.missing {
            if self.unbalanced.contains(part) {
                continue;
            }
            let why = if *missing < 0.0 {
                "this part gives heat that it never had. All that it gives must come from its \
                 electricity, or from heat that it takes or has stored"
            } else {
                "this part takes in more than it gives, and cannot hold the rest. Give that as \
                 heat, or let the part store more"
            };
            let wrong = Wrong::field(
                format!("parts.{part}"),
                format!("the energy does not add up: {why}"),
            );
            self.tell_people(&wrong.to_string());
            self.complain(connection, wrong)?;
        }
        self.unbalanced = seen.missing.keys().cloned().collect();
        Ok(())
    }

    /// Passes on what the answer to a step asks for.
    fn carry_out(&mut self, connection: &mut Connection, answer: &[u8]) -> Result<(), Over> {
        match message::decision(answer, &self.actuators, &self.points, &self.parts) {
            Ok(decision) => {
                let equipment = self.wanted.equipment.clone();
                self.control.send(Request::Decide {
                    equipment,
                    decision,
                });
                Ok(())
            }
            // The building goes on. The actuators keep what they were asked for, and the
            // statuses what was reported.
            Err(wrong) => self.complain(connection, wrong),
        }
    }

    /// Takes in what people ask for while the program runs, or is about to.
    fn take_order(&mut self) -> Result<(), Over> {
        match self.asked.try_recv() {
            Ok(Order::Give(order, answer)) => self.obey(order, answer),
            Ok(Order::End) => Err(Over::Ended),
            // It is allowed already.
            Ok(Order::Allow(_)) | Err(_) => Ok(()),
        }
    }

    /// The error says that the talk with the program is over because of this.
    fn obey(&mut self, order: ProgramOrder, answer: Answer) -> Result<(), Over> {
        match order {
            ProgramOrder::Start if self.program.command.is_none() => {
                answer(Err(YOU_START_IT.to_owned()));
            }
            ProgramOrder::Start => return Err(Over::Restarted(answer)),
            ProgramOrder::Stop => return Err(Over::Stopped(answer)),
            // It is there, or awaited already.
            ProgramOrder::WaitForYours
                if self.status.is_yours && self.status.state != ProgramState::Gone =>
            {
                answer(Ok(()));
            }
            ProgramOrder::WaitForYours => return Err(Over::Yours(answer)),
            ProgramOrder::Time(timing) => {
                self.is_reported &= self.status.timing == timing;
                self.status.timing = timing;
                if timing == Timing::FreeRunning {
                    self.hold = None;
                }
                answer(Ok(()));
            }
        }
        Ok(())
    }

    fn is_in_step(&self) -> bool {
        self.status.timing == Timing::InStep
    }

    /// The state of a program that answers.
    fn at_work(&self) -> ProgramState {
        match self.status.timing {
            Timing::InStep => ProgramState::InStep,
            Timing::FreeRunning => ProgramState::FreeRunning,
        }
    }

    /// The state of a program that takes more than a moment.
    fn while_waiting(&self) -> ProgramState {
        match self.status.timing {
            Timing::InStep => ProgramState::WaitingForAnswer,
            Timing::FreeRunning => ProgramState::FreeRunning,
        }
    }

    /// How long the program may take for an answer. `None` when the building waits for
    /// ever.
    fn limit(&self) -> Option<Duration> {
        let default = (!self.is_in_step()).then_some(FREE_TIME_LIMIT);
        self.time_limit.or(default)
    }

    fn is_late(&self, asked: &Unanswered) -> bool {
        self.limit().is_some_and(|it| asked.since.elapsed() >= it)
    }

    fn hold_clock(&mut self) {
        if self.is_in_step() {
            let name = format!("the program of {}", self.wanted.equipment);
            self.hold = Some(self.control.hold(name));
        }
    }

    /// The program is dead, as far as the building is concerned, until it answers.
    fn stop_waiting(&mut self) {
        let limit = self.time_limit.unwrap_or(FREE_TIME_LIMIT);
        let why = too_late("did not answer", limit);
        self.tell_people(&why);
        self.status.ended = Some(why);
        self.set_state(ProgramState::NotAnswering);
    }

    /// Lets the building go on without the program.
    fn leave(&mut self, why: impl Into<String>) {
        let why = why.into();
        if self.status.ended.as_ref() != Some(&why) {
            self.tell_people(&why);
            self.status.ended = Some(why);
            self.is_reported = false;
        }
        // First this, so that not one step is taken with a controller that is gone.
        self.set_state(ProgramState::Gone);
        self.hold = None;
    }

    /// For those who run the simulator without the app.
    fn tell_people(&self, why: &str) {
        // Nobody may be left to read it.
        let _ = writeln!(
            io::stderr(),
            "the program of {}: {why}",
            self.wanted.equipment
        );
    }

    /// Tells the program and the people what is wrong with its answer.
    fn complain(&mut self, connection: &mut Connection, wrong: Wrong) -> Result<(), Over> {
        let said = connection.say(&ToProgram::Error { wrong: &wrong });
        if self.status.problem.as_ref() != Some(&wrong) {
            self.status.problem = Some(wrong);
            self.report();
        }
        Ok(said?)
    }

    fn set_state(&mut self, state: ProgramState) {
        if self.status.state != state || !self.is_reported {
            self.status.state = state;
            self.report();
        }
    }

    fn report(&mut self) {
        self.control.send(Request::Report {
            equipment: self.wanted.equipment.clone(),
            status: self.status.clone(),
            orders: self.orders.clone(),
        });
        self.is_reported = true;
    }

    /// Lets go of the clock when the equipment is not in the building: it must not
    /// wait for the program of something that you have taken away.
    fn is_in_building(&mut self) -> Result<bool, Over> {
        let seen = self.look()?.1;
        match &seen {
            None => self.hold = None,
            Some(seen) => {
                self.is_same_life(seen);
            }
        }
        Ok(seen.is_some())
    }

    /// Whether the equipment has been in the building since it was last seen.
    /// Otherwise it starts anew, and nobody knows the status of its program.
    fn is_same_life(&mut self, seen: &Seen) -> bool {
        let is_same = self.is_life(&seen.life);
        self.life = Some(Arc::clone(&seen.life));
        self.is_reported &= is_same;
        is_same
    }

    fn is_life(&self, life: &Arc<()>) -> bool {
        self.life.as_ref().is_some_and(|it| Arc::ptr_eq(it, life))
    }

    /// The equipment as it is now, with the time. `None` when it is not in the
    /// building.
    fn look(&self) -> Result<(Moment, Option<Seen>), Over> {
        let (show, shown) = channel();
        let wanted = Arc::clone(&self.wanted);
        self.control
            .send(Request::Look(Box::new(move |now, simulation| {
                // The session waits for this until the run ends.
                let _ = show.send((now, wanted.look_up(simulation)));
            })));
        loop {
            match shown.recv_timeout(POLL) {
                Ok(seen) => return Ok(seen),
                Err(RecvTimeoutError::Timeout) if !self.control.has_ended() => {}
                Err(_) => return Err(Over::Ended),
            }
        }
    }
}

fn too_late(what: &str, limit: Duration) -> String {
    format!("it {what} within {} s", limit.as_secs_f64())
}

/// Lets the program finish what it does. It may still be busy with a step, and
/// answer that first.
fn stop(connection: &mut Connection) {
    let deadline = wall_time() + TIME_TO_END;
    if connection.say(&ToProgram::Stop).is_err() {
        return;
    }
    while wall_time() < deadline {
        match connection.hear() {
            Ok(Some(answer)) if message::done(&answer).is_ok() => return,
            Ok(_) => {}
            Err(_) => return,
        }
    }
}
