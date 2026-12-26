//! One device behind the router.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use bacnet_objects::DeviceIdentity;
use bacnet_objects::clock::{ClockFrame, ClockReader};
use bacnet_objects::database::ObjectDatabase;
use bacnet_objects::device::{DeviceConfig, DeviceObject};
use bacnet_objects::traits::BACnetObject;
use bacnet_server::mutation::MutationTarget;
use bacnet_server::policy::FnPolicy;
use bacnet_server::server::{BACnetServer, ServerConfig};
use bacnet_types::enums::ObjectType;
use bacnet_types::error::Error;
use bacnet_types::primitives::ObjectIdentifier;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::{select, time};

use super::network::{Station, VirtualNetwork};
use super::object::{Object, ServedObject, present_value};
use super::trend_log::{News, Seen, SeenTo, ServedLog, date_and_time};
use crate::model::Id;
use crate::model::values::{Value, ValueKind};
use crate::points::{Commands, PointId, Priority, Reading, Refused};
use crate::protocols::{Device, Network, NotWritten};

/// We have no number for makers of BACnet devices. 0 is that of ASHRAE, who made the standard.
const VENDOR: u16 = 0;

/// How often a device with subscriptions looks whether something has changed, in real time.
/// The programs that wait for its notices live there too.
const LOOK: Duration = Duration::from_millis(100);

/// After so many looks, it is about every point again. The library waits for a while with a client
/// that did not take a notice, and does not come back to it by itself.
const LOOKS: usize = 100;

/// The server of one device.
pub struct Server {
    device: Device,
    server: Arc<BACnetServer<Station>>,
    notices: JoinHandle<()>,
}

impl Server {
    pub async fn start(
        device: &Device,
        number: u32,
        devices: &Arc<VirtualNetwork>,
        network: &Network,
    ) -> Result<Self, Error> {
        let door = Arc::new(Door {
            device: device.id.clone(),
            points: device.points.iter().map(|it| it.id.clone()).collect(),
            network: network.clone(),
            shown: RwLock::default(),
            logs: RwLock::new(vec![Seen::default(); device.points.len()]),
            looking: tokio::sync::Mutex::new(vec![SeenTo::default(); device.points.len()]),
            // Until it has looked.
            is_silent: AtomicBool::new(true),
            objects: OnceLock::new(),
            messages: OnceLock::new(),
        });
        // Its id, because no two devices on a network may have the same name.
        let identity = DeviceIdentity::new(number, VENDOR)?.with_name(device.id.as_str());
        let version = env!("CARGO_PKG_VERSION");
        let mut about = DeviceObject::new(DeviceConfig {
            identity: identity.clone(),
            vendor_name: "Building Simulator".to_owned(),
            model_name: "Simulated device".to_owned(),
            firmware_revision: version.to_owned(),
            application_software_version: version.to_owned(),
            ..DeviceConfig::default()
        })?;
        about.set_description(device.name.as_str());
        let mut objects = ObjectDatabase::new();
        objects.add(Box::new(about))?;
        let mut ids = Vec::new();
        for (index, object) in Object::all(device).into_iter().enumerate() {
            let (point, kind) = (object.point.id.point.clone(), object.point.kind.clone());
            let object = ServedObject::new(object, index, Arc::clone(&door))?;
            let id = object.object_identifier();
            ids.push((id, kind.clone()));
            objects.add(Box::new(object))?;
            let log = ServedLog::new(&point, &kind, id, index, Arc::clone(&door))?;
            objects.add(Box::new(log))?;
        }

        // Nobody may add and remove objects, or give the device itself another name. Everyone
        // may ask for notices.
        let policy = FnPolicy::new().inline().mutation(|it| {
            let object = match &it.target {
                MutationTarget::WriteProperty(write) => write.object_identifier,
                MutationTarget::WritePropertyMultiple(write) => write.reference.object_identifier,
                MutationTarget::SubscribeCov(_)
                | MutationTarget::SubscribeCovProperty(_)
                | MutationTarget::SubscribeCovPropertyMultiple(_) => return true,
                _ => return false,
            };
            object.object_type() != ObjectType::DEVICE
        });
        let config = ServerConfig {
            device: identity,
            policy: Some(Arc::new(policy)),
            enable_event_enrollment: false,
            ..ServerConfig::default()
        };
        let station = devices.device(number, &door);
        let server = BACnetServer::start_clockless(config, objects, station).await;
        let server = server.map_err(|error| error.into_parts().0)?;
        // It is the first time that anyone sets it.
        let _ = door.objects.set(Arc::clone(server.database()));
        // The server starts without a clock, or it would tell the time of the computer.
        let clock = Arc::<Door>::clone(&door);
        server
            .database()
            .write()
            .await
            .set_clock_reader(Some(clock));
        let server = Arc::new(server);
        let (coming, messages) = mpsc::channel(1);
        let _ = door.messages.set(coming);
        let notices = tokio::spawn(notify(Arc::clone(&server), door, ids, messages));
        Ok(Self {
            device: device.clone(),
            server,
            notices,
        })
    }

    /// Whether it serves this device, with these points.
    pub fn is(&self, device: &Device) -> bool {
        let mut ours = self.device.clone();
        // What else it speaks makes no difference here.
        ours.protocols.clone_from(&device.protocols);
        ours == *device
    }

    pub async fn stop(self) {
        self.notices.abort();
        // It lets go of the server.
        let _ = self.notices.await;
        if let Some(mut server) = Arc::into_inner(self.server) {
            // It is gone in any case.
            let _ = server.stop().await;
        }
    }
}

/// Tells the library when a point shows something else, for as long as anyone has asked for
/// notices. The library knows who has, and how much a value must change for each of them.
///
/// It also does so before each of the `messages` to the device. A client that has an answer then
/// has all notices of what changed before it. Without that, a program that the simulated time
/// waits for could not know whether another notice is still to come.
async fn notify(
    server: Arc<BACnetServer<Station>>,
    door: Arc<Door>,
    objects: Vec<(ObjectIdentifier, ValueKind)>,
    mut messages: mpsc::Receiver<oneshot::Sender<()>>,
) {
    let mut told: Vec<Option<Shown>> = vec![None; objects.len()];
    let mut looks = 0;
    loop {
        // Whoever waits goes on when this is dropped.
        let waiting = select! {
            waiting = messages.recv() => waiting,
            () = time::sleep(LOOK) => None,
        };
        looks = (looks + 1) % LOOKS;
        if server.cov_counters().subscriptions_active == 0 {
            // Something can change between the request and the first look, so that look is about
            // every point.
            told = vec![None; objects.len()];
            continue;
        }
        if looks == 0 {
            told = vec![None; objects.len()];
        }
        // The door has just looked for a message.
        if waiting.is_none() && !door.look().await {
            continue;
        }
        for (index, (object, kind)) in objects.iter().enumerate() {
            let Some(shown) = door.shown(index) else {
                continue;
            };
            let value = present_value(shown.value, kind);
            if told[index].replace(shown.clone()) != Some(shown) {
                // It can only fail when the server ends.
                let _ = server.set_present_value_local(object, value).await;
            }
        }
    }
}

/// All that comes to a device passes here first, and all that it says passes here last.
pub struct Door {
    device: Id,
    points: Vec<PointId>,
    network: Network,
    /// What each point showed when the device last looked. All of it is from between the same
    /// two steps.
    shown: RwLock<LastLook>,
    /// The log of each point, as the device last saw it.
    logs: RwLock<Vec<Seen>>,
    /// How much of each log the device has seen. It is locked for as long as the device looks.
    looking: tokio::sync::Mutex<Vec<SeenTo>>,
    /// Whether the device may not say anything.
    is_silent: AtomicBool,
    objects: OnceLock<Objects>,
    /// Tells about each message before the device sees it.
    messages: OnceLock<mpsc::Sender<oneshot::Sender<()>>>,
}

type Objects = Arc<tokio::sync::RwLock<ObjectDatabase>>;

/// What the device saw when it last looked.
#[derive(Default)]
struct LastLook {
    /// The simulated date and time. `None` until the first look.
    clock: Option<ClockFrame>,
    points: Vec<Option<Shown>>,
}

/// What a point shows.
#[derive(Clone, PartialEq)]
pub struct Shown {
    pub value: Value,
    /// Whether an actuator does not follow the network now.
    pub is_overridden: bool,
    /// What is asked for by priority, if it can be written.
    pub commands: Option<Commands>,
}

impl Shown {
    fn of(reading: &Reading<'_>) -> Option<Self> {
        Some(Self {
            value: reading.shown()?,
            is_overridden: reading.is_overridden(),
            commands: reading.commands.cloned(),
        })
    }
}

impl Door {
    /// Gets the device ready for a message: it looks, and says what has changed to those who
    /// want to know. `false` when it must not see the message.
    pub async fn let_in(&self) -> bool {
        if !self.look().await {
            return false;
        }
        if let Some(messages) = self.messages.get() {
            let (told, is_told) = oneshot::channel();
            // It fails when the device ends, or was told. Both are fine.
            if messages.send(told).await.is_ok() {
                let _ = is_told.await;
            }
        }
        true
    }

    /// Reads all points. `false` when the device is silent.
    pub async fn look(&self) -> bool {
        let Some(objects) = self.objects.get() else {
            return false;
        };
        // Another look at the same time could take in the same records twice.
        let mut last = self.looking.lock().await;
        let (points, seen) = (self.points.clone(), last.clone());
        let device = self.device.clone();
        let read = self.network.look(device, move |now| {
            let shown = points.iter().map(|it| Shown::of(&now.readings.get(it)?));
            let (local_date, local_time) = date_and_time(now.at.date_time());
            let look = LastLook {
                clock: Some(ClockFrame {
                    local_date,
                    local_time,
                    // BACnet counts the minutes to the west.
                    utc_offset: (now.utc_offset_h * -60.0) as i16,
                    daylight_savings_status: false,
                }),
                points: shown.collect(),
            };
            let news = points.iter().zip(seen);
            let news = news.map(|(point, seen)| Some(News::of(now.logs.get(point)?, seen)));
            (look, news.collect::<Vec<_>>())
        });
        let read = read.await;
        self.is_silent.store(read.is_err(), Ordering::Relaxed);
        let Ok((shown, news)) = read else {
            return false;
        };
        // The library holds the objects for as long as it reads for one answer. That answer
        // must not get some values from now and some from before.
        let _nobody_reads = objects.write().await;
        *self.shown.write().unwrap_or_else(PoisonError::into_inner) = shown;
        let mut logs = self.logs.write().unwrap_or_else(PoisonError::into_inner);
        for ((log, last), new) in logs.iter_mut().zip(last.iter_mut()).zip(news) {
            if let Some(new) = new {
                *last = new.to;
                log.add(new);
            }
        }
        true
    }

    /// `None` when the device has no such point any more.
    pub fn shown(&self, index: usize) -> Option<Shown> {
        let shown = self.shown.read().unwrap_or_else(PoisonError::into_inner);
        shown.points.get(index)?.clone()
    }

    /// Shows the log of a point.
    pub fn log<T>(&self, index: usize, look: impl FnOnce(&Seen) -> T) -> T {
        let logs = self.logs.read().unwrap_or_else(PoisonError::into_inner);
        look(&logs[index])
    }

    /// Writes between two steps, and blocks this thread until that is done. Without a value, it
    /// releases the priority.
    pub fn write(
        &self,
        who: SocketAddr,
        point: PointId,
        priority: Priority,
        value: Option<Value>,
    ) -> Result<(), NotWritten> {
        let written = self.network.write_blocking(who, point, priority, value);
        if written == Err(NotWritten::Refused(Refused::Silent)) {
            self.is_silent.store(true, Ordering::Relaxed);
        }
        written
    }

    pub fn is_silent(&self) -> bool {
        self.is_silent.load(Ordering::Relaxed)
    }
}

/// The clock of the device shows the simulated time, as its logs do. It stands still when the
/// building does.
impl ClockReader for Door {
    fn read_clock(&self) -> Option<ClockFrame> {
        let shown = self.shown.read().unwrap_or_else(PoisonError::into_inner);
        shown.clock
    }
}
