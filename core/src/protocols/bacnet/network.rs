//! The virtual network behind the router. The library can join two stations in memory, but not
//! more.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use bacnet_transport::bip::BipTransport;
use bacnet_transport::port::{
    BipPort, GroupDestinations, ReceivedNpdu, TransportPort, stopped_for_good,
};
use bacnet_types::MacAddr;
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use bytes::Bytes;
use tokio::sync::mpsc::{self, Receiver, Sender};

use super::device::Door;

/// How many messages wait for one station, as in the transports of the library. More are lost, as
/// on a real network.
const QUEUE: usize = 256;

/// The longest message without its address, as on BACnet/IP.
const LONGEST: u16 = 1476;

/// The numbers of the two routers, which no device has: theirs have 22 bits, and begin later than 0.
const ROUTERS: [u32; 2] = [0, 1 << 22];

type Stations = BTreeMap<MacAddr, Sender<ReceivedNpdu>>;

#[derive(Default)]
pub struct VirtualNetwork {
    /// Those that listen, by their addresses.
    stations: RwLock<Stations>,
}

impl VirtualNetwork {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    pub fn router(self: &Arc<Self>) -> Station {
        self.station(ROUTERS[0], None)
    }

    /// The one that lets the local network in.
    pub fn outside_router(self: &Arc<Self>) -> Station {
        self.station(ROUTERS[1], None)
    }

    /// Nothing reaches the device or leaves it without passing `door`.
    pub fn device(self: &Arc<Self>, number: u32, door: &Arc<Door>) -> Station {
        self.station(number, Some(Arc::clone(door)))
    }

    fn station(self: &Arc<Self>, number: u32, door: Option<Arc<Door>>) -> Station {
        Station {
            address: address_of(number),
            network: Arc::clone(self),
            door,
        }
    }

    fn stations(&self) -> RwLockReadGuard<'_, Stations> {
        self.stations.read().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A number has at most 23 bits.
fn address_of(number: u32) -> MacAddr {
    let [_, address @ ..] = number.to_be_bytes();
    MacAddr::from_slice(&address)
}

/// A device, or a router.
pub struct Station {
    address: MacAddr,
    network: Arc<VirtualNetwork>,
    /// A router has none.
    door: Option<Arc<Door>>,
}

impl Station {
    /// The other stations. `None` when this one may not say anything now.
    fn others(&self) -> Result<Option<RwLockReadGuard<'_, Stations>>, Error> {
        let stations = self.network.stations();
        if !stations.contains_key(&self.address) {
            return Err(stopped_for_good());
        }
        let is_silent = self.door.as_ref().is_some_and(|it| it.is_silent());
        Ok((!is_silent).then_some(stations))
    }

    /// Routers do not hear each other, so that nothing goes from one side of this computer to the
    /// other.
    fn is_heard_at(&self, address: &[u8]) -> bool {
        let is_router = |it: &[u8]| ROUTERS.iter().any(|&number| address_of(number)[..] == *it);
        *address != self.address[..] && !(self.door.is_none() && is_router(address))
    }

    fn send(&self, to: &Sender<ReceivedNpdu>, message: Bytes, is_broadcast: bool) {
        let from = self.address.clone();
        let message = ReceivedNpdu::unverified(message, from, is_broadcast, Vec::new(), None);
        // One that does not empty its queue loses it. The client asks again.
        let _ = to.try_send(message);
    }
}

/// Lets messages in one by one, each after the device has read its points and sent its notices.
async fn let_in(door: Arc<Door>, mut from: Receiver<ReceivedNpdu>, to: Sender<ReceivedNpdu>) {
    while let Some(message) = from.recv().await {
        if door.let_in().await && to.send(message).await.is_err() {
            return;
        }
    }
}

impl TransportPort for Station {
    fn data_link(&self) -> Option<DataLink> {
        Some(DataLink::Loopback)
    }

    async fn start(&mut self) -> Result<Receiver<ReceivedNpdu>, Error> {
        let (sender, mut receiver) = mpsc::channel(QUEUE);
        if let Some(door) = &self.door {
            let (inside, device) = mpsc::channel(QUEUE);
            tokio::spawn(let_in(Arc::clone(door), receiver, inside));
            receiver = device;
        }
        let stations = self.network.stations.write();
        let mut stations = stations.unwrap_or_else(PoisonError::into_inner);
        stations.insert(self.address.clone(), sender);
        Ok(receiver)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.abort();
        Ok(())
    }

    fn abort(&self) {
        let stations = self.network.stations.write();
        let mut stations = stations.unwrap_or_else(PoisonError::into_inner);
        stations.remove(&self.address);
    }

    async fn send_unicast(&self, message: &[u8], address: &[u8]) -> Result<(), Error> {
        let others = self.others()?;
        // As on a real network, nobody tells the sender that there is no such station.
        let to = others.as_ref().and_then(|it| it.get(address));
        if let Some(to) = to.filter(|_| self.is_heard_at(address)) {
            self.send(to, Bytes::copy_from_slice(message), false);
        }
        Ok(())
    }

    async fn send_broadcast(&self, message: &[u8]) -> Result<(), Error> {
        let message = Bytes::copy_from_slice(message);
        for (address, to) in self.others()?.iter().flat_map(|it| it.iter()) {
            if self.is_heard_at(address) {
                self.send(to, message.clone(), true);
            }
        }
        Ok(())
    }

    fn local_mac(&self) -> &[u8] {
        &self.address
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        LONGEST
    }

    fn group_destinations(&self) -> GroupDestinations {
        GroupDestinations::new(|_| false)
    }
}

/// A side of the router. The library wants both to have the same type.
pub enum Side {
    Computer(Box<BipTransport>),
    Devices(Station),
}

/// Calls the same method of the transport on this side.
macro_rules! side {
    ($self:ident, $port:ident => $call:expr) => {
        match $self {
            Self::Computer($port) => $call,
            Self::Devices($port) => $call,
        }
    };
}

/// Every method that `BipTransport` has a version of its own of must be here. One that is
/// forgotten falls back to the default of the trait without a warning.
impl TransportPort for Side {
    fn data_link(&self) -> Option<DataLink> {
        side!(self, port => port.data_link())
    }

    fn bip_transport(&self) -> Option<&BipTransport> {
        side!(self, port => port.bip_transport())
    }

    fn bip_broadcast_endpoint(&self) -> Option<std::net::SocketAddrV4> {
        side!(self, port => port.bip_broadcast_endpoint())
    }

    fn supports_local_nonrouter_number_controls(&self) -> bool {
        side!(self, port => port.supports_local_nonrouter_number_controls())
    }

    fn bip_port(&self) -> Option<BipPort> {
        side!(self, port => port.bip_port())
    }

    fn prepare_for_routing(&mut self) {
        side!(self, port => port.prepare_for_routing())
    }

    async fn start(&mut self) -> Result<Receiver<ReceivedNpdu>, Error> {
        side!(self, port => port.start().await)
    }

    async fn stop(&self) -> Result<(), Error> {
        side!(self, port => port.stop().await)
    }

    fn abort(&self) {
        side!(self, port => port.abort())
    }

    async fn send_unicast(&self, message: &[u8], address: &[u8]) -> Result<(), Error> {
        side!(self, port => port.send_unicast(message, address).await)
    }

    async fn send_broadcast(&self, message: &[u8]) -> Result<(), Error> {
        side!(self, port => port.send_broadcast(message).await)
    }

    fn local_mac(&self) -> &[u8] {
        side!(self, port => port.local_mac())
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        side!(self, port => port.local_receive_apdu_capacity())
    }

    fn egress_apdu_limit(&self) -> u16 {
        side!(self, port => port.egress_apdu_limit())
    }

    fn max_npdu(&self) -> bacnet_npdu::NpduLimits {
        side!(self, port => port.max_npdu())
    }

    fn link_returns(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        side!(self, port => port.link_returns())
    }

    fn is_broadcast_mac(&self, address: &[u8]) -> bool {
        side!(self, port => port.is_broadcast_mac(address))
    }

    fn is_group_destination(&self, address: &[u8]) -> bool {
        side!(self, port => port.is_group_destination(address))
    }

    fn group_destinations(&self) -> GroupDestinations {
        side!(self, port => port.group_destinations())
    }

    fn local_broadcast_destinations(&self) -> GroupDestinations {
        side!(self, port => port.local_broadcast_destinations())
    }
}
