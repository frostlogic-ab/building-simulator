//! The equipment link: connects equipment software that runs as its own program.
//!
//! A type of equipment can name your own program as its controller. For each piece
//! of such equipment there is a TCP port on 127.0.0.1, where the program connects.
//! It can be written in any language. `docs/equipment-link.md` has the messages.
//!
//! The program runs in step with the building. The clock stands still in each
//! round of the controller, as it does for the [BMS](crate::clock::followers),
//! while the program gets what the sensors measured and answers what its actuators
//! should do. It is never told a true value. There is no time limit, so a
//! breakpoint in the program stops the time of the building too.
//!
//! The equipment type can say how to start the program, and [`Links`] then does so.
//! Otherwise the building waits until you have started it, for example from a
//! debugger. When a program is gone, the building goes on without it, and its
//! actuators keep what they were last asked for.
//!
//! The same program gives the same run, if it uses nothing but what it is told.

mod connection;
mod message;
mod process;
mod session;

use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;

pub use message::{VERSION, Wrong};

use crate::clock::Control;
use crate::model::Id;
use crate::simulation::{Request, Simulation};
use process::Process;
use session::Session;

/// The port of the first program that you start yourself, unless you choose
/// another. The others follow.
pub const FIRST_PORT: u16 = 7021;

/// The environment variable that tells a program that the simulator starts where
/// to connect on 127.0.0.1.
pub const PORT_VARIABLE: &str = "BSIM_LINK_PORT";

/// How long a program gets to finish when the building is closed, in real time.
/// The same again to end, if the simulator started it.
pub const TIME_TO_END: Duration = Duration::from_secs(3);

/// How it goes with a program.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// Where the simulator waits for it on 127.0.0.1.
    pub port: u16,
    pub state: ProgramState,
    /// The last thing that was wrong with what it said, since it connected.
    pub problem: Option<Wrong>,
}

/// What a program is doing. In both waiting states, the time of the building
/// stands still: it is waiting for your program.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProgramState {
    /// The building waits until your program has connected.
    WaitingToConnect,
    /// The building has waited for an answer for more than a moment, for example
    /// because your program stands at a breakpoint.
    WaitingForAnswer,
    /// It answers in every round.
    InStep,
    /// It has left, and the building goes on without it.
    Gone,
}

/// The connections to all programs. When this is dropped, the run ends and every
/// program is told to stop.
pub struct Links {
    control: Control<Request>,
    sessions: Vec<JoinHandle<()>>,
    awaited: Vec<(Id, u16)>,
}

impl Links {
    /// Starts the programs of all equipment in `simulation`, and holds its clock
    /// until each one has connected. `control` is that of the clock, which must not
    /// have taken a step yet. Programs that you start yourself get the ports from
    /// `first_port` on, in the order of the building. With 0, each gets any port
    /// that is free.
    ///
    /// Equipment that is added while the building runs gets no program.
    ///
    /// # Errors
    /// If one program cannot be started or waited for. Then the run has ended.
    pub fn start(
        simulation: &Simulation,
        control: Control<Request>,
        first_port: u16,
    ) -> Result<Self, CannotLink> {
        let mut links = Self {
            control: control.clone(),
            sessions: Vec::new(),
            awaited: Vec::new(),
        };
        let building = simulation.building();
        let mut next_port = Some(first_port);
        for equipment in building.equipment() {
            let equipment_type = building.type_of(equipment);
            let Some(program) = equipment_type.program() else {
                continue;
            };
            let fails = |error| CannotLink::new(&equipment.id, error);

            let command = program.command.as_deref();
            let port = match command {
                Some(_) => 0,
                None => next_port.ok_or_else(|| {
                    fails(Failure::Port(
                        u16::MAX,
                        io::ErrorKind::AddrNotAvailable.into(),
                    ))
                })?,
            };
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            let listener = TcpListener::bind(address)
                .and_then(|it| it.set_nonblocking(true).map(|()| it))
                .map_err(|error| fails(Failure::Port(port, error)))?;
            let bound = listener.local_addr();
            let port = bound
                .map_err(|error| fails(Failure::Port(port, error)))?
                .port();
            let process = match command {
                Some(command) => {
                    let folder = program.folder.as_deref();
                    let process = Process::start(command, folder, port);
                    let name = command.first().cloned().unwrap_or_default();
                    Some(process.map_err(|error| fails(Failure::Program(name, error)))?)
                }
                None => {
                    links.awaited.push((equipment.id.clone(), port));
                    if first_port != 0 {
                        next_port = port.checked_add(1);
                    }
                    None
                }
            };

            let session = Session::new(equipment, equipment_type, control.clone(), listener, port);
            let thread = thread::Builder::new().name("equipment-link".to_owned());
            let thread = thread.spawn(move || session.run(process));
            links
                .sessions
                .push(thread.map_err(|error| fails(Failure::Thread(error)))?);
        }
        Ok(links)
    }

    /// The equipment whose program you start yourself, with the port on 127.0.0.1
    /// where it must connect.
    pub fn awaited(&self) -> &[(Id, u16)] {
        &self.awaited
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        self.control.stop();
        for session in self.sessions.drain(..) {
            // One that panicked has let go of the clock and of its program.
            let _ = session.join();
        }
    }
}

/// Why the program of a piece of equipment cannot run.
#[derive(Debug)]
pub struct CannotLink {
    equipment: Id,
    failure: Failure,
}

#[derive(Debug)]
enum Failure {
    /// The name of the program.
    Program(String, io::Error),
    Port(u16, io::Error),
    /// The computer has no thread to give.
    Thread(io::Error),
}

impl CannotLink {
    fn new(equipment: &Id, failure: Failure) -> Self {
        Self {
            equipment: equipment.clone(),
            failure,
        }
    }
}

impl fmt::Display for CannotLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let equipment = &self.equipment;
        match &self.failure {
            Failure::Program(name, error) => {
                write!(
                    f,
                    "cannot start \"{name}\", the program of {equipment}: {error}"
                )
            }
            Failure::Port(port, error) if error.kind() == io::ErrorKind::AddrInUse => write!(
                f,
                "cannot wait for the program of {equipment}: another program already uses \
                 port {port}. It may be another building that is running"
            ),
            Failure::Port(port, error) => write!(
                f,
                "cannot wait for the program of {equipment} on port {port}: {error}"
            ),
            Failure::Thread(error) => {
                write!(f, "cannot wait for the program of {equipment}: {error}")
            }
        }
    }
}

impl std::error::Error for CannotLink {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.failure {
            Failure::Program(_, error) | Failure::Port(_, error) | Failure::Thread(error) => {
                Some(error)
            }
        }
    }
}
