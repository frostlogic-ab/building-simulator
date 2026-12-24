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
//!
//! The links follow the building: equipment that is added while it runs gets its program
//! too. When a type of equipment changes so that its program would have to be told
//! something else, the program is started anew.

mod connection;
mod found;
mod heard;
mod last;
mod message;
mod output;
mod permissions;
mod process;
mod session;

use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, SendError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;
use tokio::sync::{oneshot, watch};
use tokio::{runtime, select};

pub use found::Found;
pub use heard::{LinkMessage, Messages, Speaker};
pub use message::{VERSION, Wrong};
pub use output::Output;
pub(crate) use permissions::user_folder;
pub use permissions::{FOLDER_VARIABLE, Permissions};

use crate::clock::Control;
use crate::equipment::description::Timing;
use crate::model::{Building, Id};
use crate::simulation::{Request, Simulation};
use session::{Session, Terms};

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
    /// How it runs now. A person can have chosen another timing than its description has.
    pub timing: Timing,
    pub state: ProgramState,
    /// Whether the simulator waits for a program that you start yourself, for example from
    /// a debugger, and starts none.
    pub is_yours: bool,
    /// The file that you change, as in [`description::Program::file`].
    pub file: Option<String>,
    /// The equipment folder.
    pub folder: Option<PathBuf>,
    /// What the simulator starts, or started last. `None` when its description has no
    /// command, and as long as the program has not been found.
    pub launch: Option<Launch>,
    /// Why it does not run or answer, for people. For example "it ended (exit code:
    /// 1)".
    pub ended: Option<String>,
    /// The last thing that was wrong with what it said, since it connected.
    pub problem: Option<Wrong>,
    /// What it prints. Only of a program that the simulator starts.
    pub output: Output,
    /// What the two have said to each other.
    pub messages: Messages,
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

/// What anyone can ask for a program.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProgramOrder {
    /// Starts it. One that still runs is ended first. It is refused when nobody has
    /// allowed the program, and then people are asked.
    Start,
    /// Ends it, or answers the question about it with no.
    Stop,
    /// Ends it, and waits for one that a person starts, for example from a debugger. That
    /// lasts until [`Self::Start`].
    WaitForYours,
    /// Lets the building wait for it in each round, or not, from now on. The program goes on
    /// as it is, and its description stays.
    Time(Timing),
}

/// Hears whether an order was carried out, or why not.
pub type Answer = Box<dyn FnOnce(Result<(), String>) + Send>;

/// Passes orders on to the talk with one program.
#[derive(Clone)]
pub struct Orders(Sender<Order>);

/// What the talk with a program can be asked for.
enum Order {
    Give(ProgramOrder, Answer),
    /// A person allows the program with this fingerprint. Only [`Allower`] sends
    /// this.
    Allow(String),
    /// The program must leave, because another talk takes the place of this one.
    End,
}

impl Orders {
    /// Never waits for the program.
    pub fn give(&self, order: ProgramOrder, answer: Answer) {
        if let Err(SendError(Order::Give(_, answer))) = self.0.send(Order::Give(order, answer)) {
            answer(Err("the building is being closed".to_owned()));
        }
    }
}

/// Takes in the permissions that a person gives while the building runs. Whoever has
/// this decides what may start, so the local API must never get it.
#[derive(Clone)]
pub struct Allower(OrdersByEquipment);

impl Allower {
    /// Lets the program of `equipment` start, if it still has this fingerprint, and
    /// remembers it. Otherwise people are asked about the one that is there now.
    pub fn allow(&self, equipment: &Id, fingerprint: &str) {
        if let Some(Orders(orders)) = locked(&self.0).get(equipment) {
            // Nothing is left to start when the building is being closed.
            let _ = orders.send(Order::Allow(fingerprint.to_owned()));
        }
    }
}

/// Where each piece of equipment with a program takes orders. Clones share it.
type OrdersByEquipment = Arc<Mutex<BTreeMap<Id, Orders>>>;

fn locked(orders: &OrdersByEquipment) -> MutexGuard<'_, BTreeMap<Id, Orders>> {
    orders.lock().expect("nothing panics with the lock")
}

/// The ports of the programs that a person starts, one after the other. Clones share them.
#[derive(Clone)]
struct Ports(Arc<Mutex<Option<u16>>>);

/// How many ports are tried for a program that a person wants to start all of a sudden.
/// Another building that runs may have the first ones.
const TRIED_PORTS: usize = 20;

impl Ports {
    /// With 0, each program gets any port that is free.
    fn from(first: u16) -> Self {
        Self(Arc::new(Mutex::new(Some(first))))
    }

    /// Listens on the next one. The error has its number too.
    fn listen(&self) -> Result<(TcpListener, u16), (u16, io::Error)> {
        let mut next = self.0.lock().expect("nothing panics with the lock");
        let none_left = || (u16::MAX, io::ErrorKind::AddrNotAvailable.into());
        let first = next.ok_or_else(none_left)?;
        let (listener, port) = listen_on(first).map_err(|error| (first, error))?;
        if first != 0 {
            *next = port.checked_add(1);
        }
        Ok((listener, port))
    }

    /// The same on the first of the next ones that is free. `None` when any port will do, or
    /// when none of them is free.
    fn listen_on_free(&self) -> Option<(TcpListener, u16)> {
        let mut next = self.0.lock().expect("nothing panics with the lock");
        let first = next.filter(|it| *it != 0)?;
        let mut free = (first..=u16::MAX).take(TRIED_PORTS);
        let (listener, port) = free.find_map(|port| listen_on(port).ok())?;
        *next = port.checked_add(1);
        Some((listener, port))
    }
}

/// Waits for programs on this computer at `port`, or at any that is free if it is 0.
fn listen_on(port: u16) -> io::Result<(TcpListener, u16)> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

/// The connections to all programs. When this is dropped, the run ends and every
/// program is told to stop.
pub struct Links {
    control: Control<Request>,
    awaited: Vec<(Id, u16)>,
    orders: OrdersByEquipment,
    /// Ends the thread that follows the building when it is dropped.
    stop: Option<oneshot::Sender<()>>,
    follower: Option<JoinHandle<()>>,
}

impl Links {
    /// Starts the programs of all equipment in `simulation` that `permissions`
    /// allows, and asks people about the others. It holds the clock until each program
    /// that runs in step has connected. `control` is that of the clock, which must not
    /// have taken a step yet. Programs that you start yourself get the ports from
    /// `first_port` on, in the order of the building. With 0, each gets any port
    /// that is free.
    ///
    /// Equipment that is added later gets its program in the same way. When that cannot
    /// run, the building goes on without it.
    ///
    /// # Errors
    /// If one program is not there or cannot be waited for. Then the run has ended.
    pub fn start(
        simulation: &Simulation,
        control: Control<Request>,
        first_port: u16,
        permissions: &Permissions,
    ) -> Result<Self, CannotLink> {
        let mut linker = Linker {
            control: control.clone(),
            permissions: permissions.clone(),
            ports: Ports::from(first_port),
            orders: OrdersByEquipment::default(),
            sessions: BTreeMap::new(),
        };
        let mut awaited = Vec::new();
        for (equipment, terms) in terms_in(simulation.building()) {
            let program = &terms.program;
            let name = program.command.as_ref().and_then(|it| it.first());
            if let Some(name) = name {
                found::locate(name, program.folder.as_deref()).map_err(|error| {
                    CannotLink::new(&equipment, Failure::Program(name.clone(), error))
                })?;
            }
            let is_awaited = name.is_none();
            let port = linker.open(&equipment, terms, None)?;
            if is_awaited {
                awaited.push((equipment, port));
            }
        }
        let orders = Arc::clone(&linker.orders);
        let replaced = simulation.when_replaced();
        let (stop, stopped) = oneshot::channel();
        let thread = thread::Builder::new().name("equipment-links".to_owned());
        let follower = thread.spawn(move || linker.follow(replaced, stopped));
        // The linker is gone then, and with it the run.
        let follower = follower.map_err(CannotLink::follow)?;
        Ok(Self {
            control,
            awaited,
            orders,
            stop: Some(stop),
            follower: Some(follower),
        })
    }

    /// The equipment whose program you start yourself, with the port on 127.0.0.1
    /// where it must connect. Only what was there at the start is here. The status of each
    /// program has its port too.
    pub fn awaited(&self) -> &[(Id, u16)] {
        &self.awaited
    }

    /// For whoever asks people about programs.
    pub fn allower(&self) -> Allower {
        Allower(Arc::clone(&self.orders))
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        self.control.stop();
        self.stop = None;
        if let Some(follower) = self.follower.take() {
            let _ = follower.join();
        }
    }
}

/// Every piece of equipment with a program, in the order of the building.
fn terms_in(building: &Building) -> Vec<(Id, Terms)> {
    let equipment = building.equipment().iter();
    let terms = equipment.filter_map(|it| {
        let terms = Terms::of(it, building.type_of(it))?;
        Some((it.id.clone(), terms))
    });
    terms.collect()
}

/// Opens and closes the talks with the programs. When it is dropped, the run ends, and
/// it waits until every program is gone.
struct Linker {
    control: Control<Request>,
    permissions: Permissions,
    /// For the programs that a person starts.
    ports: Ports,
    orders: OrdersByEquipment,
    /// Also of equipment that was removed. It can come back.
    sessions: BTreeMap<Id, Open>,
}

/// A talk on a thread of its own.
struct Open {
    terms: Terms,
    /// Gives what the next talk about the same equipment must know.
    thread: JoinHandle<Chosen>,
}

/// What people have chosen for a program while the building runs.
struct Chosen {
    timing: Timing,
    /// Where the program connects that they start themselves, if they do. People know that
    /// port.
    yours_at: Option<(TcpListener, u16)>,
}

impl Linker {
    /// Starts to talk to the program of `equipment`, and returns the port where it must
    /// connect. `chosen` is what people had chosen before, if that still counts.
    fn open(
        &mut self,
        equipment: &Id,
        terms: Terms,
        chosen: Option<Chosen>,
    ) -> Result<u16, CannotLink> {
        let has_command = terms.program.command.is_some();
        let Chosen { timing, yours_at } = chosen.unwrap_or(Chosen {
            timing: terms.program.timing,
            yours_at: None,
        });
        let is_yours = yours_at.is_some() || !has_command;
        let listening = match yours_at {
            Some(listening) => Ok(listening),
            None if has_command => listen_on(0).map_err(|error| (0, error)),
            None => self.ports.listen(),
        };
        let listening = listening
            .map_err(|(port, error)| CannotLink::new(equipment, Failure::Port(port, error)))?;
        let port = listening.1;
        let session = Session::new(
            terms.clone(),
            (timing, is_yours),
            self.permissions.clone(),
            self.control.clone(),
            listening,
            self.ports.clone(),
        );
        let orders = session.orders();
        let thread = thread::Builder::new().name("equipment-link".to_owned());
        let thread = thread.spawn(move || session.run());
        let thread = thread.map_err(|error| CannotLink::new(equipment, Failure::Thread(error)))?;
        locked(&self.orders).insert(equipment.clone(), orders);
        self.sessions
            .insert(equipment.clone(), Open { terms, thread });
        Ok(port)
    }

    /// Opens a talk for all equipment that comes, until it is `stopped`.
    fn follow(mut self, mut replaced: watch::Receiver<()>, mut stopped: oneshot::Receiver<()>) {
        let Ok(runtime) = runtime::Builder::new_current_thread().build() else {
            // The programs that are there go on without it.
            let _ = stopped.blocking_recv();
            return;
        };
        let mut is_replaced = || {
            runtime.block_on(async {
                select! {
                    changed = replaced.changed() => changed.is_ok(),
                    _ = &mut stopped => false,
                }
            })
        };
        while is_replaced() {
            let Some(wanted) = self.look() else { return };
            for (equipment, terms) in wanted {
                if let Err(error) = self.follow_one(&equipment, terms) {
                    // Nobody may be left to read it.
                    let _ = writeln!(io::stderr(), "{error}");
                }
            }
        }
    }

    fn follow_one(&mut self, equipment: &Id, terms: Terms) -> Result<(), CannotLink> {
        let Some(open) = self.sessions.get(equipment) else {
            return self.open(equipment, terms, None).map(drop);
        };
        if open.terms == terms {
            return Ok(());
        }
        let (before, now) = (open.terms.program.clone(), &terms.program);
        // The last report of the old talk must come before the first of the new one.
        let mut chosen = self.close(equipment);
        if let Some(chosen) = &mut chosen {
            // Whoever changes this in the description wants it to be so.
            if before.timing != now.timing {
                chosen.timing = now.timing;
            }
            if before.command.is_none() && now.command.is_some() {
                chosen.yours_at = None;
            }
        }
        self.open(equipment, terms, chosen).map(drop)
    }

    /// Lets the program of `equipment` finish, and waits until it is gone.
    fn close(&mut self, equipment: &Id) -> Option<Chosen> {
        if let Some(Orders(orders)) = locked(&self.orders).remove(equipment) {
            let _ = orders.send(Order::End);
        }
        // One that panicked has let go of the clock and of its program.
        self.sessions.remove(equipment)?.thread.join().ok()
    }

    /// The equipment with programs that is in the building now. `None` when the run has
    /// ended.
    fn look(&self) -> Option<Vec<(Id, Terms)>> {
        let (show, shown) = channel();
        let look = move |_, simulation: &Simulation| {
            let _ = show.send(terms_in(simulation.building()));
        };
        self.control.send(Request::Look(Box::new(look)));
        loop {
            match shown.recv_timeout(Duration::from_millis(20)) {
                Ok(terms) => return Some(terms),
                Err(RecvTimeoutError::Timeout) if !self.control.has_ended() => {}
                Err(_) => return None,
            }
        }
    }
}

impl Drop for Linker {
    fn drop(&mut self) {
        self.control.stop();
        for (_, open) in std::mem::take(&mut self.sessions) {
            // One that panicked has let go of the clock and of its program.
            let _ = open.thread.join();
        }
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

/// Why the program of a piece of equipment cannot run.
#[derive(Debug)]
pub struct CannotLink {
    /// `None` when it is about all of them.
    equipment: Option<Id>,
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
            equipment: Some(equipment.clone()),
            failure,
        }
    }

    fn follow(error: io::Error) -> Self {
        Self {
            equipment: None,
            failure: Failure::Thread(error),
        }
    }
}

impl fmt::Display for CannotLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let equipment = self.equipment.as_ref();
        let equipment = equipment.map_or("any equipment", Id::as_str);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_that_another_program_uses_is_passed_over_only_when_asked_for() {
        let (_other, taken) = listen_on(0).expect("a free port");
        let ports = Ports::from(taken);
        assert_eq!(ports.listen().expect_err("it is taken").0, taken);
        // The ones after it can be taken too, but not all of them.
        let (_mine, port) = ports.listen_on_free().expect("a free port");
        assert!(port > taken);
        let (_next, next) = ports.listen_on_free().expect("a free port");
        assert!(next > port);
        assert!(Ports::from(0).listen_on_free().is_none(), "any will do");
    }
}
