//! The router between this computer and the virtual network.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

use bacnet_network::router::{BACnetRouter, RouterOptions, RouterPort, StartedRouter};
use bacnet_transport::bbmd::ForeignDevicePolicy;
use bacnet_transport::bip::{BbmdOptions, BipMode, BipTransport};
use bacnet_types::error::Error;

use super::network::{Side, VirtualNetwork};
use crate::protocols::CannotServe;

/// The numbers of the two networks that it joins.
const COMPUTER: u16 = 1;
const DEVICES: u16 = 2;

pub struct Router {
    /// The one that is really used.
    pub port: u16,
    pub devices: Arc<VirtualNetwork>,
    /// It stops when this is dropped.
    _router: BACnetRouter,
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
            let port = free_port().map_err(|error| failed(0, error))?;
            match Self::start_at(port).await {
                Err(_) if tries < TRIES => tries += 1,
                started => return started,
            }
        }
    }

    async fn start_at(port: u16) -> Result<Self, CannotServe> {
        let host = Ipv4Addr::LOCALHOST;
        let mut computer = BipTransport::new(host, port, host);
        // Without this, it opens the port on every network card and drops what comes from
        // elsewhere. On macOS it still opens one there, which only hears broadcasts and drops
        // them too.
        computer.set_share_port_by_address(true);
        computer.set_mode(BipMode::Bbmd(BbmdOptions {
            foreign_device_policy: Some(ForeignDevicePolicy {
                allowed_sources: Some(vec![host.octets()]),
                ..ForeignDevicePolicy::default()
            }),
            alone_on_subnet: true,
            ..BbmdOptions::default()
        }));

        let devices = VirtualNetwork::new();
        let sides = vec![
            RouterPort::new(Side::Computer(Box::new(computer)), COMPUTER),
            RouterPort::new(Side::Devices(devices.router()), DEVICES),
        ];
        let started = BACnetRouter::start(sides, RouterOptions::new()).await;
        let started = started.map_err(|error| failed(port, into_io(error)))?;
        let StartedRouter {
            router, mut apdus, ..
        } = started;
        // It is not a device itself, so nobody reads what is sent to it.
        tokio::spawn(async move { while apdus.recv().await.is_some() {} });
        Ok(Self {
            port,
            devices,
            _router: router,
        })
    }
}

fn failed(port: u16, error: io::Error) -> CannotServe {
    CannotServe::NoRouter {
        address: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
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
