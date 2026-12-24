//! One device behind the router.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use bacnet_objects::DeviceIdentity;
use bacnet_objects::database::ObjectDatabase;
use bacnet_objects::device::{DeviceConfig, DeviceObject};
use bacnet_server::mutation::MutationTarget;
use bacnet_server::policy::FnPolicy;
use bacnet_server::server::{BACnetServer, ServerConfig};
use bacnet_types::enums::ObjectType;
use bacnet_types::error::Error;

use super::network::{Station, VirtualNetwork};
use super::object::{Object, ServedObject};
use crate::model::Id;
use crate::model::values::Value;
use crate::points::{Decider, PointId, Reading, Refused};
use crate::protocols::{Device, Network, NotWritten, shown};

/// We have no number for makers of BACnet devices. 0 is that of ASHRAE, who made the standard.
const VENDOR: u16 = 0;

/// The server of one device.
pub struct Server {
    device: Device,
    server: BACnetServer<Station>,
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
            // Until it has looked.
            is_silent: AtomicBool::new(true),
            objects: OnceLock::new(),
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
        for (index, object) in Object::all(device).into_iter().enumerate() {
            let object = ServedObject::new(object, index, Arc::clone(&door))?;
            objects.add(Box::new(object))?;
        }

        // Nobody may add and remove objects, or give the device itself another name.
        let policy = FnPolicy::new().inline().mutation(|it| {
            let object = match &it.target {
                MutationTarget::WriteProperty(write) => write.object_identifier,
                MutationTarget::WritePropertyMultiple(write) => write.reference.object_identifier,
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
        Ok(Self {
            device: device.clone(),
            server,
        })
    }

    /// Whether it serves this device, with these points.
    pub fn is(&self, device: &Device) -> bool {
        let mut ours = self.device.clone();
        // What else it speaks makes no difference here.
        ours.protocols.clone_from(&device.protocols);
        ours == *device
    }

    pub async fn stop(mut self) {
        // It is gone in any case.
        let _ = self.server.stop().await;
    }
}

/// All that comes to a device passes here first, and all that it says passes here last.
pub struct Door {
    device: Id,
    points: Vec<PointId>,
    network: Network,
    /// What each point showed when the device last looked. All of it is from between the same
    /// two steps.
    shown: RwLock<Vec<Option<Shown>>>,
    /// Whether the device may not say anything.
    is_silent: AtomicBool,
    objects: OnceLock<Objects>,
}

type Objects = Arc<tokio::sync::RwLock<ObjectDatabase>>;

/// What a point shows.
#[derive(Clone, Copy)]
pub struct Shown {
    pub value: Value,
    /// Whether an actuator does not follow the network now.
    pub is_overridden: bool,
}

impl Shown {
    fn of(reading: &Reading<'_>) -> Option<Self> {
        Some(Self {
            value: shown(reading)?,
            is_overridden: reading.decider.is_some_and(|it| it != Decider::Auto),
        })
    }
}

impl Door {
    /// Reads all points for the message that comes next. `false` when the device must not see
    /// it.
    pub async fn look(&self) -> bool {
        let Some(objects) = self.objects.get() else {
            return false;
        };
        let points = self.points.clone();
        let read = self.network.read(self.device.clone(), move |readings| {
            let shown = points.iter().map(|it| Shown::of(&readings.get(it)?));
            shown.collect()
        });
        let read = read.await;
        self.is_silent.store(read.is_err(), Ordering::Relaxed);
        let Ok(shown) = read else { return false };
        // The library holds the objects for as long as it reads for one answer. That answer
        // must not get some values from now and some from before.
        let _nobody_reads = objects.write().await;
        *self.shown.write().unwrap_or_else(PoisonError::into_inner) = shown;
        true
    }

    /// `None` when the device has no such point any more.
    pub fn shown(&self, index: usize) -> Option<Shown> {
        let shown = self.shown.read().unwrap_or_else(PoisonError::into_inner);
        *shown.get(index)?
    }

    /// Writes between two steps, and blocks this thread until that is done.
    pub fn write(&self, who: SocketAddr, point: PointId, value: Value) -> Result<(), NotWritten> {
        let written = self.network.write_blocking(who, vec![(point, value)]);
        if written == Err(NotWritten::Refused(Refused::Silent)) {
            self.is_silent.store(true, Ordering::Relaxed);
        }
        written
    }

    pub fn is_silent(&self) -> bool {
        self.is_silent.load(Ordering::Relaxed)
    }
}
