//! The virtual network behind the router. `rusty-bacnet` has a loopback that joins two stations,
//! but nothing that joins fifty, so this is the part the product would have to write itself.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use bacnet_transport::bip::BipTransport;
use bacnet_transport::port::{
    BipPort, GroupDestinations, ReceivedNpdu, TransportPort, stopped_for_good,
};
use bacnet_types::MacAddr;
use bacnet_types::data_link::DataLink;
use bacnet_types::error::Error;
use bytes::Bytes;
use tokio::sync::mpsc;

/// How many messages wait for one station, as in the transports of the library.
const QUEUE: usize = 256;

#[derive(Default)]
pub struct VirtualNetwork {
    stations: RwLock<HashMap<MacAddr, mpsc::Sender<ReceivedNpdu>>>,
    messages: AtomicU64,
    dropped: AtomicU64,
    /// Drop one message in this many, to see that the trial notices. 0 drops none.
    drop_every: u64,
    /// A station that nothing reaches any more, once `silent` is set.
    silenced: MacAddr,
    silent: AtomicBool,
}

impl VirtualNetwork {
    pub fn new(drop_every: u64, silenced: &[u8]) -> Arc<Self> {
        Arc::new(Self {
            drop_every,
            silenced: MacAddr::from_slice(silenced),
            ..Self::default()
        })
    }

    pub fn station(self: &Arc<Self>, mac: &[u8]) -> VirtualPort {
        VirtualPort {
            mac: MacAddr::from_slice(mac),
            network: Arc::clone(self),
        }
    }

    /// The station stops to answer, like a device that has lost its power.
    pub fn silence(&self) {
        self.silent.store(true, Ordering::Relaxed);
    }

    pub fn messages(&self) -> u64 {
        self.messages.load(Ordering::Relaxed)
    }

    /// Messages lost because a station did not empty its queue in time.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    fn deliver(&self, to: &mpsc::Sender<ReceivedNpdu>, from: &MacAddr, npdu: Bytes, group: bool) {
        let number = self.messages.fetch_add(1, Ordering::Relaxed) + 1;
        if self.drop_every > 0 && number.is_multiple_of(self.drop_every) {
            return;
        }
        let message = ReceivedNpdu::unverified(npdu, from.clone(), group, Vec::new(), None);
        if to.try_send(message).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// One station on the virtual network: a device, or the router.
pub struct VirtualPort {
    mac: MacAddr,
    network: Arc<VirtualNetwork>,
}

impl VirtualPort {
    fn check_running(
        &self,
        stations: &HashMap<MacAddr, mpsc::Sender<ReceivedNpdu>>,
    ) -> Result<(), Error> {
        if stations.contains_key(&self.mac) {
            Ok(())
        } else {
            Err(stopped_for_good())
        }
    }
}

impl TransportPort for VirtualPort {
    fn data_link(&self) -> Option<DataLink> {
        Some(DataLink::Loopback)
    }

    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        let (sender, receiver) = mpsc::channel(QUEUE);
        let mut stations = self.network.stations.write().unwrap();
        stations.insert(self.mac.clone(), sender);
        Ok(receiver)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.abort();
        Ok(())
    }

    fn abort(&self) {
        self.network.stations.write().unwrap().remove(&self.mac);
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        let stations = self.network.stations.read().unwrap();
        self.check_running(&stations)?;
        // As on a real network, nobody tells the sender that there is no such station.
        let silent =
            self.network.silent.load(Ordering::Relaxed) && self.network.silenced[..] == *mac;
        if let Some(to) = stations.get(mac).filter(|_| !silent) {
            self.network
                .deliver(to, &self.mac, Bytes::copy_from_slice(npdu), false);
        }
        Ok(())
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        let stations = self.network.stations.read().unwrap();
        self.check_running(&stations)?;
        let npdu = Bytes::copy_from_slice(npdu);
        for (mac, to) in stations.iter() {
            if *mac != self.mac {
                self.network.deliver(to, &self.mac, npdu.clone(), true);
            }
        }
        Ok(())
    }

    fn local_mac(&self) -> &[u8] {
        &self.mac
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        1476
    }

    fn group_destinations(&self) -> GroupDestinations {
        GroupDestinations::new(|_| false)
    }
}

/// A side of the router. All ports of a router must have the same type.
pub enum RouterSide {
    Ip(Box<BipTransport>),
    Virtual(VirtualPort),
}

/// Calls the same method of the transport on this side.
macro_rules! side {
    ($self:ident, $port:ident => $call:expr) => {
        match $self {
            RouterSide::Ip($port) => $call,
            RouterSide::Virtual($port) => $call,
        }
    };
}

/// Every method that `BipTransport` has a version of its own of must be passed on here: one that is
/// forgotten falls back to the default of the trait without a warning.
impl TransportPort for RouterSide {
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

    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        side!(self, port => port.start().await)
    }

    async fn stop(&self) -> Result<(), Error> {
        side!(self, port => port.stop().await)
    }

    fn abort(&self) {
        side!(self, port => port.abort())
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        side!(self, port => port.send_unicast(npdu, mac).await)
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        side!(self, port => port.send_broadcast(npdu).await)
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

    fn is_broadcast_mac(&self, mac: &[u8]) -> bool {
        side!(self, port => port.is_broadcast_mac(mac))
    }

    fn is_group_destination(&self, mac: &[u8]) -> bool {
        side!(self, port => port.is_group_destination(mac))
    }

    fn group_destinations(&self) -> GroupDestinations {
        side!(self, port => port.group_destinations())
    }

    fn local_broadcast_destinations(&self) -> GroupDestinations {
        side!(self, port => port.local_broadcast_destinations())
    }
}
