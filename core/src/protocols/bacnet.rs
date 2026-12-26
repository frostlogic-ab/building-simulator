//! BACnet/IP: one router on 127.0.0.1, with every device on a virtual network behind it.
//!
//! ```text
//!  client -- UDP 47808 -- router -- virtual network -- 1001, 1002, ...
//!            network 1              network 2
//! ```
//!
//! Each device has a number and a name of its own, and an object for each point, in the
//! order of the point list. The name of an object is the id of its point.
//!
//! | Point | Can only be read | Can be written |
//! |---|---|---|
//! | A number | `analog-input` | `analog-value` |
//! | A switch | `binary-input` | `binary-value` |
//! | A choice between states | `multi-state-input` | `multi-state-value` |
//!
//! Before a device sees a message, it reads all its points between the same two steps. All that
//! it answers with is from there. A write is answered when it is done.
//!
//! An object that can be written has the 16 priorities of [`Commands`](crate::points::Commands).
//! A write without a priority has the lowest, as every write over Modbus.
//!
//! A client can ask for a notice when a value changes, for as long as it says or until it asks
//! again. The library keeps those requests, and compares. A device with any looks ten times a
//! second whether something has changed. Both are in the time of the computer, where the clients
//! are. It also looks before each message, and sends its notices first: whoever has an answer has
//! all notices from before it. The simulated time waits for the answers that the BMS needs, and so
//! also for its notices.
//!
//! Each point also has a trend log, with the records of a day in simulated time.
//!
//! Programs on one computer cannot hear each other's broadcasts on 127.0.0.1. A client that
//! searches for devices therefore registers with the router as a foreign device, which is the
//! normal way to use BACnet across networks. Only programs on this computer may do that.
//!
//! When the devices are open to the local network, a second router stands between that and the
//! same devices, at the same port of another address. It lets everyone in. The two routers do
//! not hear each other, so the first one and its clients notice nothing of it.
//!
//! A device that is silent or was removed answers nothing at all, also when someone searches for
//! it.
//!
//! The library has no part of the time in the simulation. It uses the clock of the computer for
//! its own time limits. The clock of each device shows the simulated time of its last look.

mod device;
mod network;
mod object;
mod router;
mod trend_log;
mod units;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use tokio::runtime::Handle;

use super::{
    AddressList, CannotServe, Device, Followed, Network, NotServed, Protocol, Serving, wait_for,
};
use crate::equipment::description::ProtocolName;
use crate::model::Id;
use device::Server;
use object::Object;
use router::Router;

const PROTOCOL: ProtocolName = ProtocolName::BacnetIp;

/// The port of the router. It is the usual one for BACnet.
pub const PORT: u16 = 47808;

/// The number of the first device. The others follow.
pub const FIRST_DEVICE: u32 = 1001;

/// Serves the devices that speak BACnet/IP.
#[derive(Clone, Copy, Debug)]
pub struct Bacnet {
    port: u16,
}

impl Bacnet {
    /// With the router at `port`, or at any port that is free with 0.
    pub fn new(port: u16) -> Self {
        Self { port }
    }
}

impl Default for Bacnet {
    fn default() -> Self {
        Self::new(PORT)
    }
}

impl Protocol for Bacnet {
    fn name(&self) -> ProtocolName {
        PROTOCOL
    }

    fn address_lists(&self, devices: &[Device]) -> Vec<AddressList> {
        let mut numbers = Numbers::default();
        let numbered = devices.iter().map(|it| (it, numbers.of(&it.id)));
        let numbered = numbered.filter(|(device, _)| device.speaks(PROTOCOL));
        numbered
            .map(|(device, number)| address_list(device, number, self.port, None))
            .collect()
    }

    fn serve(
        &self,
        devices: &[Device],
        network: &Network,
        runtime: &Handle,
    ) -> Result<Box<dyn Serving>, CannotServe> {
        let mut serving = Behind {
            port: self.port,
            network: network.clone(),
            runtime: runtime.clone(),
            router: None,
            outside: None,
            numbers: Numbers::default(),
            served: BTreeMap::new(),
        };
        // A building without any needs no port.
        if devices.iter().any(|it| it.speaks(PROTOCOL)) {
            serving.router()?;
        }
        Ok(Box::new(serving))
    }
}

fn address_list(
    device: &Device,
    number: u32,
    port: u16,
    network_host: Option<Ipv4Addr>,
) -> AddressList {
    let objects = Object::all(device);
    AddressList {
        device: device.id.clone(),
        name: device.name.clone(),
        protocol: PROTOCOL,
        host: Ipv4Addr::LOCALHOST,
        network_host,
        port,
        device_number: Some(number),
        unit_number: None,
        gateway: None,
        own_server: false,
        points: objects.iter().map(Object::address).collect(),
    }
}

/// The number of every device that has been in the building in this run. Those that do not speak
/// BACnet have one too, so that no other number changes when one begins to.
#[derive(Default)]
struct Numbers(BTreeMap<Id, u32>);

impl Numbers {
    fn of(&mut self, device: &Id) -> u32 {
        // A building has far fewer than the four million that there are.
        let next = FIRST_DEVICE + self.0.len() as u32;
        *self.0.entry(device.clone()).or_insert(next)
    }
}

/// The router and the devices behind it. A device that is removed stays there and is silent,
/// because the removal can be undone.
struct Behind {
    port: u16,
    network: Network,
    runtime: Handle,
    router: Option<Router>,
    /// The one for the local network, with its address.
    outside: Option<(Ipv4Addr, Router)>,
    numbers: Numbers,
    served: BTreeMap<Id, Server>,
}

impl Behind {
    /// Starts it the first time that it is needed.
    fn router(&mut self) -> Result<&Router, CannotServe> {
        let router = match self.router.take() {
            Some(router) => router,
            None => wait_for(&self.runtime, Router::start(self.port))?,
        };
        Ok(self.router.insert(router))
    }

    /// Lets others reach the devices at this address, or nobody without one.
    fn open(&mut self, open_on: Option<Ipv4Addr>) -> Result<(), CannotServe> {
        if self.outside.as_ref().map(|(address, _)| *address) == open_on {
            return Ok(());
        }
        if let Some((_, router)) = self.outside.take() {
            wait_for(&self.runtime, router.stop());
        }
        let Some(address) = open_on else {
            return Ok(());
        };
        let router = self.router()?;
        let (port, devices) = (router.port, router.devices.clone());
        let router = wait_for(&self.runtime, Router::start_outside(address, port, devices))?;
        self.outside = Some((address, router));
        Ok(())
    }

    /// Makes sure that `device` is served as it is now. The error says why it cannot be.
    fn serve(
        &mut self,
        device: &Device,
        number: u32,
        network_host: Option<Ipv4Addr>,
    ) -> Result<AddressList, String> {
        let router = self.router().map_err(|error| error.to_string())?;
        let (port, virtual_network) = (router.port, router.devices.clone());
        // Another device can come under the same id, with other points.
        if self.served.get(&device.id).is_none_or(|it| !it.is(device)) {
            self.stop(&device.id);
            let server = Server::start(device, number, &virtual_network, &self.network);
            let server = wait_for(&self.runtime, server).map_err(|error| error.to_string())?;
            self.served.insert(device.id.clone(), server);
        }
        Ok(address_list(device, number, port, network_host))
    }

    fn stop(&mut self, device: &Id) {
        if let Some(server) = self.served.remove(device) {
            wait_for(&self.runtime, server.stop());
        }
    }
}

impl Serving for Behind {
    fn follow(&mut self, devices: &[Device], open_on: Option<Ipv4Addr>) -> Followed {
        let mut followed = Followed::default();
        // Without any device, there is nothing to open.
        let open_on = open_on.filter(|_| devices.iter().any(|it| it.speaks(PROTOCOL)));
        let not_open = self.open(open_on).err().map(|error| error.to_string());
        let network_host = open_on.filter(|_| not_open.is_none());
        for device in devices {
            let number = self.numbers.of(&device.id);
            if !device.speaks(PROTOCOL) {
                self.stop(&device.id);
                continue;
            }
            let served = self.serve(device, number, network_host);
            let not_served = match &served {
                Ok(_) => not_open.clone().map(|reason| (true, reason)),
                Err(reason) => Some((false, reason.clone())),
            };
            followed.lists.extend(served);
            let not_served = not_served.map(|(only_from_network, reason)| NotServed {
                device: device.id.clone(),
                protocol: PROTOCOL,
                only_from_network,
                reason,
            });
            followed.not_served.extend(not_served);
        }
        followed
    }
}
