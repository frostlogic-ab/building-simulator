//! The equipment link: connects equipment software that runs as its own program.
//!
//! A type of equipment can name your own program as its controller. For each piece
//! of such equipment there is a TCP port on 127.0.0.1, where the program connects.
//! It can be written in any language. `docs/equipment-link.md` has the messages.
//!
//! In each round of the controller, the program gets what the sensors measured and
//! answers what its actuators should do. It is never told a true value. The
//! equipment type says how the two go together in time:
//!
//! - **In step:** the clock stands still in each round until the program has
//!   answered, as it does for the [BMS](crate::clock::followers). There is no time
//!   limit unless the type sets one, so a breakpoint in the program stops the time of
//!   the building too. The same program gives the same run, if it uses nothing but
//!   what it is told.
//! - **Free running:** the building waits for nothing and uses the newest answer, as
//!   with real hardware.
//!
//! When a program ends or stops answering, its equipment is hardware with a dead
//! controller: the actuators go to their safe positions, and the device is silent on
//! the network. The rest of the building goes on. Another program can come.
//!
//! The equipment type can say how to start the program, and [`Links`] then does so,
//! but only when a person has [allowed](Permissions) that exact program. The local
//! API can tell that a question is open. It cannot answer it, so that none of its
//! clients can start a program that nobody was asked about. Without a command, the
//! building waits until you have started the program, for example from a debugger.

mod connection;
mod found;
mod message;
mod output;
mod permissions;
mod process;
mod session;

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::mpsc::{SendError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;

pub use found::Found;
pub use message::{VERSION, Wrong};
pub use output::Output;
pub use permissions::{FOLDER_VARIABLE, Permissions};

use crate::clock::Control;
use crate::equipment::description::Timing;
use crate::model::{Building, Id};
use crate::simulation::{Request, Simulation};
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
#[derive(Clone, Debug)]
pub struct Status {
    /// Where the simulator waits for it on 127.0.0.1.
    pub port: u16,
    pub timing: Timing,
    pub state: ProgramState,
    /// What the simulator starts. `None` when you start the program yourself.
    pub launch: Option<Launch>,
    /// Why it does not run or answer, for people. For example "it ended (exit code:
    /// 1)".
    pub ended: Option<String>,
    /// The last thing that was wrong with what it said, since it connected.
    pub problem: Option<Wrong>,
    /// What it prints. Only of a program that the simulator starts.
    pub output: Output,
}

/// The program that the simulator starts, or asks people about.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub program: Found,
    /// Whether a person has allowed an earlier version of it.
    pub has_changed: bool,
}

/// What a program is doing. While the building waits for a program in step, its time
/// stands still.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProgramState {
    /// Nobody has allowed it to start yet.
    NeedsPermission,
    /// The program has not connected yet.
    WaitingToConnect,
    /// The building has waited for an answer for more than a moment, for example
    /// because your program stands at a breakpoint.
    WaitingForAnswer,
    /// It answers in every round.
    InStep,
    /// It answers, and the building does not wait for it.
    FreeRunning,
    /// It has not answered within its time limit, and the building goes on without
    /// it. It is back as soon as it answers.
    NotAnswering,
    /// It has left, and the building goes on without it.
    Gone,
}

impl ProgramState {
    /// Whether the equipment has a controller that works. Without one, its actuators
    /// go to their safe positions and it is silent on the network.
    pub fn is_alive(self) -> bool {
        match self {
            Self::WaitingForAnswer | Self::InStep | Self::FreeRunning => true,
            Self::NeedsPermission | Self::WaitingToConnect | Self::NotAnswering | Self::Gone => {
                false
            }
        }
    }
}

/// What anyone can ask for a program that the simulator starts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProgramOrder {
    /// Starts it. One that still runs is ended first. It is refused when nobody has
    /// allowed the program, and then people are asked.
    Start,
    /// Ends it, or answers the question about it with no.
    Stop,
}

/// Hears whether an order was carried out, or why not.
pub type Answer = Box<dyn FnOnce(Result<(), String>) + Send>;

/// Passes orders on to the talk with one program.
#[derive(Clone)]
pub struct Orders(Sender<Order>);

/// What the talk with a program can be asked for.
enum Order {
    Start(Answer),
    Stop(Answer),
    /// A person allows the program with this fingerprint. Only [`Allower`] sends
    /// this.
    Allow(String),
}

impl Orders {
    /// Never waits for the program.
    pub fn give(&self, order: ProgramOrder, answer: Answer) {
        let order = match order {
            ProgramOrder::Start => Order::Start(answer),
            ProgramOrder::Stop => Order::Stop(answer),
        };
        if let Err(SendError(Order::Start(answer) | Order::Stop(answer))) = self.0.send(order) {
            answer(Err("the building is being closed".to_owned()));
        }
    }
}

/// Takes in the permissions that a person gives while the building runs. Whoever has
/// this decides what may start, so the local API must never get it.
#[derive(Clone)]
pub struct Allower(BTreeMap<Id, Orders>);

impl Allower {
    /// Lets the program of `equipment` start, if it still has this fingerprint, and
    /// remembers it. Otherwise people are asked about the one that is there now.
    pub fn allow(&self, equipment: &Id, fingerprint: &str) {
        if let Some(Orders(orders)) = self.0.get(equipment) {
            // Nothing is left to start when the building is being closed.
            let _ = orders.send(Order::Allow(fingerprint.to_owned()));
        }
    }
}

/// The connections to all programs. When this is dropped, the run ends and every
/// program is told to stop.
pub struct Links {
    control: Control<Request>,
    sessions: Vec<JoinHandle<()>>,
    awaited: Vec<(Id, u16)>,
    orders: BTreeMap<Id, Orders>,
}

impl Links {
    /// Starts the programs of all equipment in `simulation` that `permissions`
    /// allows, and asks people about the others. It holds the clock until each program
    /// that runs in step has connected. `control` is that of the clock, which must not
    /// have taken a step yet. Programs that you start yourself get the ports from
    /// `first_port` on, in the order of the building. With 0, each gets any port
    /// that is free.
    ///
    /// Equipment that is added while the building runs gets no program.
    ///
    /// # Errors
    /// If one program is not there or cannot be waited for. Then the run has ended.
    pub fn start(
        simulation: &Simulation,
        control: Control<Request>,
        first_port: u16,
        permissions: &Permissions,
    ) -> Result<Self, CannotLink> {
        let mut links = Self {
            control: control.clone(),
            sessions: Vec::new(),
            awaited: Vec::new(),
            orders: BTreeMap::new(),
        };
        let building = simulation.building();
        let mut next_port = Some(first_port);
        for equipment in building.equipment() {
            let equipment_type = building.type_of(equipment);
            let Some(program) = equipment_type.program() else {
                continue;
            };
            let fails = |error| CannotLink::new(&equipment.id, error);

            let name = program.command.as_ref().and_then(|it| it.first());
            if let Some(name) = name {
                found::locate(name, program.folder.as_deref())
                    .map_err(|error| fails(Failure::Program(name.clone(), error)))?;
            }
            let port = match name {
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
            if name.is_none() {
                links.awaited.push((equipment.id.clone(), port));
                if first_port != 0 {
                    next_port = port.checked_add(1);
                }
            }

            let session = Session::new(
                equipment,
                equipment_type,
                program,
                permissions.clone(),
                control.clone(),
                (listener, port),
            );
            links.orders.insert(equipment.id.clone(), session.orders());
            let thread = thread::Builder::new().name("equipment-link".to_owned());
            let thread = thread.spawn(move || session.run());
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

    /// For whoever asks people about programs.
    pub fn allower(&self) -> Allower {
        Allower(self.orders.clone())
    }
}

/// The programs in `building` that nobody has allowed yet, with their equipment. A
/// run that has nobody to ask cannot start with these.
///
/// # Errors
/// If a program is not there, or cannot be read.
pub fn not_allowed(
    building: &Building,
    permissions: &Permissions,
) -> Result<Vec<(Id, Found)>, CannotLink> {
    let mut not_allowed = Vec::new();
    for equipment in building.equipment() {
        let Some(program) = building.type_of(equipment).program() else {
            continue;
        };
        let found = Found::find(program).map_err(|error| {
            let name = program.command.iter().flatten().next();
            let name = name.cloned().unwrap_or_default();
            CannotLink::new(&equipment.id, Failure::Program(name, error))
        })?;
        let found = found.filter(|it| !permissions.is_allowed(it));
        not_allowed.extend(found.map(|it| (equipment.id.clone(), it)));
    }
    Ok(not_allowed)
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
