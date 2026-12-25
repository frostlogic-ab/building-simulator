//! The routers to the virtual network: one from this computer, and one from the local network.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

use bacnet_network::router::{BACnetRouter, RouterOptions, RouterPort, StartedRouter};
use bacnet_transport::bbmd::ForeignDevicePolicy;
use bacnet_transport::bip::{BbmdOptions, BipMode, BipTransport};
use bacnet_types::error::Error;

use super::network::{Side, VirtualNetwork};
use crate::protocols::{CannotServe, access};

/// The numbers of the networks that they join.
const COMPUTER: u16 = 1;
const DEVICES: u16 = 2;
/// A device that answers must know through which router, so this differs from the first.
const LOCAL_NETWORK: u16 = 3;

pub struct Router {
    /// The one that is really used.
    pub port: u16,
    pub devices: Arc<VirtualNetwork>,
    /// It stops when this is dropped.
    router: BACnetRouter,
}

impl Router {
    /// With 0, at any port that is free.
    pub async fn start(port: u16) -> Result<Self, CannotServe> {
        /// Another program can take a port that was free a moment ago.
        const TRIES: usize = 10;

        if port != 0 {
            return Self::start_at(port).await;
        }
        let mut tries = 1;
        loop {
            let port = free_port().map_err(|error| failed(Ipv4Addr::LOCALHOST, 0, error))?;
            match Self::start_at(port).await {
                Err(_) if tries < TRIES => tries += 1,
                started => return started,
            }
        }
    }

    /// For programs on this computer only.
    async fn start_at(port: u16) -> Result<Self, CannotServe> {
        let host = Ipv4Addr::LOCALHOST;
        let devices = VirtualNetwork::new();
        let side = RouterPort::new(Side::Devices(devices.router()), DEVICES);
        Self::join(
            host,
            port,
            COMPUTER,
            Some(vec![host.octets()]),
            side,
            devices,
        )
        .await
    }

    /// A second one to the same `devices`, for everyone who can reach `host`.
    pub async fn start_outside(
        host: Ipv4Addr,
        port: u16,
        devices: Arc<VirtualNetwork>,
    ) -> Result<Self, CannotServe> {
        let side = RouterPort::new(Side::Devices(devices.outside_router()), DEVICES);
        Self::join(host, port, LOCAL_NETWORK, None, side, devices).await
    }

    /// Returns when nobody can reach it any more.
    pub async fn stop(mut self) {
        // It is gone in any case.
        let _ = self.router.stop().await;
    }

    /// `allowed_sources` are the addresses of those who may register, or everyone.
    async fn join(
        host: Ipv4Addr,
        port: u16,
        network: u16,
        allowed_sources: Option<Vec<[u8; 4]>>,
        side: RouterPort<Side>,
        devices: Arc<VirtualNetwork>,
    ) -> Result<Self, CannotServe> {
        let mut computer = BipTransport::new(host, port, access::broadcast_of(host));
        // Without this, it opens the port on every network card and drops what comes from
        // elsewhere. On macOS it still opens one there, which only hears broadcasts and drops
        // them too.
        computer.set_share_port_by_address(true);
        computer.set_mode(BipMode::Bbmd(BbmdOptions {
            foreign_device_policy: Some(ForeignDevicePolicy {
                allowed_sources,
                // All programs on this computer have the same address, and one that is started
                // again counts as another one until the time of the first is over.
                max_entries_per_source: 64,
                max_fdt_fanout: 64,
                ..ForeignDevicePolicy::default()
            }),
            // Nobody else hears a broadcast of this computer to itself.
            alone_on_subnet: host.is_loopback(),
            ..BbmdOptions::default()
        }));

        let computer = RouterPort::new(Side::Computer(Box::new(computer)), network);
        let sides = vec![computer, side];
        let started = BACnetRouter::start(sides, RouterOptions::new()).await;
        let started = started.map_err(|error| failed(host, port, into_io(error)))?;
        let StartedRouter {
            router, mut apdus, ..
        } = started;
        // It is not a device itself, so nobody reads what is sent to it.
        tokio::spawn(async move { while apdus.recv().await.is_some() {} });
        Ok(Self {
            port,
            devices,
            router,
        })
    }
}

fn failed(host: Ipv4Addr, port: u16, error: io::Error) -> CannotServe {
    CannotServe::NoRouter {
        address: SocketAddr::from((host, port)),
        error,
    }
}

/// The library must know the port before it starts.
fn free_port() -> io::Result<u16> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    Ok(socket.local_addr()?.port())
}

fn into_io(error: Error) -> io::Error {
    match error {
        Error::Transport(error) => error,
        error => io::Error::other(error),
    }
}
