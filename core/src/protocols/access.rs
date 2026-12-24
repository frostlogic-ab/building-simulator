//! Who can reach the servers: only programs on this computer, or others on the local network
//! too.
//!
//! These protocols take commands from anyone who reaches them, so a person must open them on
//! purpose, over one network card. It lasts until the building is closed. Nothing stores it,
//! and only the servers of the devices follow it: the local API and the connection of the clock
//! never do.

use std::io;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use if_addrs::IfAddr;
use schemars::JsonSchema;
use serde::Serialize;
use tokio::sync::{mpsc, oneshot, watch};

use crate::equipment::description::ProtocolName;
use crate::model::Id;

/// How the devices are served now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    /// The address of this computer over which others can connect. `None` when only programs on
    /// this computer can.
    pub open_on: Option<Ipv4Addr>,
    pub not_served: Vec<NotServed>,
}

/// A device that cannot be reached over a protocol that it should speak.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct NotServed {
    pub device: Id,
    pub protocol: ProtocolName,
    /// Whether programs on this computer reach it, and only the others do not.
    pub only_from_network: bool,
    /// In words for people.
    pub reason: String,
}

/// A network card of this computer, with one of its addresses.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct NetworkInterface {
    /// As the system calls it, for example `Ethernet` or `en0`.
    pub name: String,
    pub address: Ipv4Addr,
}

/// The network cards over which others could connect. One that has given itself an address,
/// because it found no network, comes last.
///
/// # Errors
/// If the system does not tell.
pub fn interfaces() -> io::Result<Vec<NetworkInterface>> {
    let all = if_addrs::get_if_addrs()?.into_iter();
    let mut interfaces: Vec<_> = all
        .filter(|it| it.is_oper_up())
        .filter_map(|it| match it.ip() {
            IpAddr::V4(address) if problem_with(address).is_none() && !address.is_loopback() => {
                Some(NetworkInterface {
                    name: it.name,
                    address,
                })
            }
            _ => None,
        })
        .collect();
    interfaces.sort_by_key(|it| (it.address.is_link_local(), it.name.clone(), it.address));
    interfaces.dedup();
    Ok(interfaces)
}

/// The address that reaches everyone in the network of `address`.
pub(super) fn broadcast_of(address: Ipv4Addr) -> Ipv4Addr {
    if address.is_loopback() {
        return address;
    }
    let all = if_addrs::get_if_addrs().unwrap_or_default().into_iter();
    let mut broadcast = all.filter_map(|it| match it.addr {
        IfAddr::V4(it) if it.ip == address && it.prefixlen < 31 => it.broadcast,
        _ => None,
    });
    broadcast.next().unwrap_or(Ipv4Addr::BROADCAST)
}

/// Why the servers cannot listen on `address`, whatever addresses the computer has.
fn problem_with(address: Ipv4Addr) -> Option<&'static str> {
    if address.is_unspecified() {
        // It would open every network card, also those that the person does not think of.
        Some("choose the address of one network card")
    } else if address == Ipv4Addr::LOCALHOST {
        Some("programs on this computer can connect there already")
    } else if address.is_broadcast() || address.is_multicast() {
        Some("it is not the address of a computer")
    } else {
        None
    }
}

/// Opens and closes the servers of the devices.
#[derive(Clone, Debug)]
pub struct Gate {
    now: watch::Receiver<Access>,
    asked: mpsc::Sender<Asked>,
}

/// From where the servers should be reached, and who waits until they can be.
pub(super) struct Asked {
    pub open_on: Option<Ipv4Addr>,
    pub done: oneshot::Sender<()>,
}

/// The side of the servers.
pub(super) struct GateKeeper {
    pub now: watch::Sender<Access>,
    pub asked: mpsc::Receiver<Asked>,
}

impl Gate {
    /// It is closed at first, always.
    pub(super) fn new(not_served: Vec<NotServed>) -> (Self, GateKeeper) {
        let (write, now) = watch::channel(Access {
            open_on: None,
            not_served,
        });
        let (ask, asked) = mpsc::channel(1);
        (Self { now, asked: ask }, GateKeeper { now: write, asked })
    }

    pub fn now(&self) -> Access {
        self.now.borrow().clone()
    }

    /// Lets others on the local network connect at this address of the computer, and at no
    /// other one than that. It returns when they can.
    ///
    /// # Errors
    /// Why nothing was opened, in words for people. When only some devices cannot be reached,
    /// [`Access::not_served`] says so.
    pub async fn open(&self, address: Ipv4Addr) -> Result<(), String> {
        if let Some(problem) = problem_with(address) {
            return Err(format!("{address} cannot be opened: {problem}"));
        }
        // The system lets nobody listen at an address that is not its own.
        if UdpSocket::bind((address, 0)).is_err() {
            return Err(format!("this computer does not have the address {address}"));
        }
        self.ask(Some(address)).await
    }

    /// Lets only programs on this computer connect again, and ends the connections of the
    /// others.
    ///
    /// # Errors
    /// If the devices are not served any more.
    pub async fn close(&self) -> Result<(), String> {
        self.ask(None).await
    }

    async fn ask(&self, open_on: Option<Ipv4Addr>) -> Result<(), String> {
        let (done, is_done) = oneshot::channel();
        let sent = self.asked.send(Asked { open_on, done }).await;
        let gone = || "the devices are not on the network".to_owned();
        sent.map_err(|_| gone())?;
        is_done.await.map_err(|_| gone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_address_of_one_network_card_can_be_opened() {
        for address in ["0.0.0.0", "127.0.0.1", "255.255.255.255", "224.0.0.1"] {
            let address = address.parse().expect("an address");
            assert!(problem_with(address).is_some(), "{address}");
        }
        assert_eq!(problem_with(Ipv4Addr::new(192, 168, 1, 20)), None);
    }

    #[test]
    fn this_computer_alone_is_no_network() {
        for it in interfaces().expect("the system should tell") {
            assert!(!it.address.is_loopback(), "{it:?}");
        }
    }
}
