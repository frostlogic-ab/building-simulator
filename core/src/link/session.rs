//! The talk with the program of one piece of equipment, on a thread of its own.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::io;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use super::connection::{Connection, LONGEST};
use super::message::{self, Described, ToProgram, VERSION, Wrong};
use super::process::Process;
use super::{ProgramState, Status, TIME_TO_END};
use crate::clock::{Control, Hold, Moment, STEP, wall_time};
use crate::equipment::EquipmentType;
use crate::equipment::description::MovedBy;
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

pub struct Session {
    control: Control<Request>,
    listener: TcpListener,
    /// The simulated steps from one round to the next.
    interval: u64,
    sensors: Vec<Described>,
    actuators: Vec<Described>,
    wanted: Arc<Wanted>,
    /// `None` while the building does not wait for the program.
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
    /// The run has ended.
    Ended,
    /// The program has left, or cannot be understood.
    Gone,
}

/// Whatever is wrong with a connection, the program cannot be reached.
impl From<io::Error> for Over {
    fn from(_: io::Error) -> Self {
        Self::Gone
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
        Some(Seen {
            life: Arc::clone(&program.life),
            sensors: measured(&self.sensors),
            positions: measured(&self.positions),
        })
    }
}

impl Session {
    /// The clock is held from here on. `equipment_type` is that of `equipment`, and
    /// has a program.
    pub fn new(
        equipment: &Equipment,
        equipment_type: &EquipmentType,
        control: Control<Request>,
        listener: TcpListener,
        port: u16,
    ) -> Self {
        let point = |id: &Id| PointId::new(equipment.id.clone(), id.clone());
        let motors = equipment_type
            .actuators
            .iter()
            .filter_map(|it| match &it.by {
                MovedBy::Motor(motor) => Some((&it.id, motor)),
                MovedBy::Hand { .. } => None,
            });
        let told = motors
            .clone()
            .filter(|(_, it)| it.position_sensor.is_some());
        let sensors = equipment_type.sensors.iter();
        let controller = equipment_type.controller.as_ref();
        let mut session = Self {
            control,
            listener,
            interval: controller.map_or(1, |it| it.interval_steps()),
            sensors: sensors
                .clone()
                .map(|it| Described {
                    id: it.id.clone(),
                    unit: it.range.unit.clone(),
                    min: it.range.min,
                    max: it.range.max,
                })
                .collect(),
            actuators: motors
                .map(|(id, _)| Described {
                    id: id.clone(),
                    unit: "%".to_owned(),
                    min: 0.0,
                    max: 100.0,
                })
                .collect(),
            wanted: Arc::new(Wanted {
                equipment: equipment.id.clone(),
                type_id: equipment.type_id.clone(),
                sensors: sensors.map(|it| point(&it.id)).collect(),
                positions: told.map(|(id, _)| point(id)).collect(),
            }),
            hold: None,
            was_ready: false,
            status: Status {
                port,
                state: ProgramState::WaitingToConnect,
                problem: None,
            },
            is_reported: false,
            life: None,
        };
        session.hold_clock();
        session
    }

    /// Talks to the program that `process` is, or to one program after the other
    /// that you start, until the run ends. The run does not wait for any of them
    /// when this returns.
    pub fn run(mut self, mut process: Option<Process>) {
        while let Ok(stream) = self.next_connection(process.as_mut()) {
            self.status.problem = None;
            // The connection is closed when this returns.
            let over = self.talk(stream);
            if matches!(over, Over::Ended) {
                break;
            }
            // Nobody starts a program that has ended again, so it would be waited
            // for in vain. One that you start yourself is waited for until one has
            // been ready, so that it is there from the first step on.
            if self.was_ready || process.is_some() {
                self.hold = None;
            }
            if process.is_some() {
                break;
            }
        }
        self.hold = None;
        self.set_state(ProgramState::Gone);
        if let Some(process) = process {
            process.end();
        }
    }

    /// Waits for a program to connect. `Gone` when `process` has ended instead.
    fn next_connection(&mut self, mut process: Option<&mut Process>) -> Result<TcpStream, Over> {
        loop {
            // It has to come first, or a program that connects and ends at once
            // would never be heard.
            let has_ended = process.as_mut().is_some_and(|it| it.has_ended());
            if let Ok((stream, _)) = self.listener.accept() {
                return Ok(stream);
            }
            if has_ended {
                return Err(Over::Gone);
            }
            match self.look()? {
                // The clock must not wait for the program of something that you
                // have taken away.
                None => self.hold = None,
                Some(seen) => {
                    self.is_same_life(&seen);
                }
            }
            self.set_state(if self.hold.is_some() {
                ProgramState::WaitingToConnect
            } else {
                ProgramState::Gone
            });
            thread::sleep(POLL);
        }
    }

    /// Talks to one program until it is over.
    fn talk(&mut self, stream: TcpStream) -> Over {
        let Ok(mut connection) = Connection::new(stream) else {
            return Over::Gone;
        };
        let Err(over) = self
            .greet(&mut connection)
            .and_then(|()| self.keep_in_step(&mut connection));
        if matches!(over, Over::Ended) {
            stop(&mut connection);
        }
        over
    }

    fn greet(&mut self, connection: &mut Connection) -> Result<(), Over> {
        let hello = ToProgram::Hello {
            version: VERSION,
            equipment: &self.wanted.equipment,
            step_s: self.interval as f64 * STEP.as_secs_f64(),
            sensors: &self.sensors,
            actuators: &self.actuators,
        };
        connection.say(&hello)?;
        let answer = self.wait_for_answer(connection)?;
        if let Err(wrong) = message::ready(&answer) {
            // It may speak another version, so nothing more can be said.
            self.complain(connection, wrong)?;
            return Err(Over::Gone);
        }
        self.was_ready = true;
        if self.hold.is_none() {
            self.hold_clock();
        }
        self.set_state(ProgramState::InStep);
        Ok(())
    }

    /// Lets the program do its work in every round, while the clock stands still.
    fn keep_in_step(&mut self, connection: &mut Connection) -> Result<Infallible, Over> {
        let mut is_first = true;
        loop {
            let now = self.next_round()?;
            let Some(seen) = self.look()? else {
                self.wait_for_equipment()?;
                continue;
            };
            let starts_anew = !self.is_same_life(&seen) && !is_first;
            self.set_state(ProgramState::InStep);
            if starts_anew {
                let answer = self.ask(connection, &ToProgram::Reset)?;
                if let Err(wrong) = message::done(&answer) {
                    self.complain(connection, wrong)?;
                }
            }
            is_first = false;
            let step = ToProgram::Step {
                time_ms: now.milliseconds(),
                sensors: &seen.sensors,
                positions: &seen.positions,
            };
            let answer = self.ask(connection, &step)?;
            match message::commands(&answer, &self.actuators) {
                Ok(commands) => {
                    let equipment = self.wanted.equipment.clone();
                    self.control.send(Request::Decide {
                        equipment,
                        commands,
                    });
                }
                // The building goes on. The actuators keep what they were asked for.
                Err(wrong) => self.complain(connection, wrong)?,
            }
            if let Some(hold) = &self.hold {
                hold.run_until(now.step() + self.interval);
            }
        }
    }

    /// Waits until the clock stands still for the next round. Rounds are always at
    /// the same times, whenever the program connected.
    fn next_round(&self) -> Result<Moment, Over> {
        let hold = self.hold.as_ref().ok_or(Over::Gone)?;
        loop {
            let now = hold.wait().ok_or(Over::Ended)?;
            let round = now.step().next_multiple_of(self.interval);
            if round == now.step() {
                return Ok(now);
            }
            hold.run_until(round);
        }
    }

    /// Lets the building go on until the equipment is back in it.
    fn wait_for_equipment(&mut self) -> Result<(), Over> {
        self.hold = None;
        while self.look()?.is_none() {
            thread::sleep(POLL);
        }
        self.hold_clock();
        Ok(())
    }

    fn hold_clock(&mut self) {
        let name = format!("the program of {}", self.wanted.equipment);
        self.hold = Some(self.control.hold(name));
    }

    fn ask(
        &mut self,
        connection: &mut Connection,
        message: &ToProgram<'_>,
    ) -> Result<Vec<u8>, Over> {
        connection.say(message)?;
        self.wait_for_answer(connection)
    }

    /// There is no time limit: the program may stand at a breakpoint.
    fn wait_for_answer(&mut self, connection: &mut Connection) -> Result<Vec<u8>, Over> {
        let before = self.status.state;
        let noticeable = wall_time() + NOTICEABLE;
        loop {
            match connection.hear() {
                Ok(Some(answer)) => {
                    self.set_state(before);
                    return Ok(answer);
                }
                Ok(None) if self.control.has_ended() => return Err(Over::Ended),
                Ok(None) if wall_time() >= noticeable => {
                    self.set_state(ProgramState::WaitingForAnswer);
                }
                Ok(None) => {}
                Err(error) => {
                    if error.kind() == io::ErrorKind::InvalidData {
                        let message = format!("a line can have {LONGEST} bytes at most");
                        self.complain(connection, Wrong::message(message))?;
                    }
                    return Err(Over::Gone);
                }
            }
        }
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
        });
        self.is_reported = true;
    }

    /// Whether the equipment has been in the building since it was last seen.
    /// Otherwise it starts anew, and nobody knows the status of its program.
    fn is_same_life(&mut self, seen: &Seen) -> bool {
        let life = self.life.replace(Arc::clone(&seen.life));
        let is_same = life.is_some_and(|it| Arc::ptr_eq(&it, &seen.life));
        self.is_reported &= is_same;
        is_same
    }

    /// `None` when the equipment is not in the building.
    fn look(&self) -> Result<Option<Seen>, Over> {
        let (show, shown) = channel();
        let wanted = Arc::clone(&self.wanted);
        self.control
            .send(Request::Look(Box::new(move |_, simulation| {
                // The session waits for this until the run ends.
                let _ = show.send(wanted.look_up(simulation));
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
