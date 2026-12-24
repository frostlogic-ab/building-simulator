//! The local API: commands in, state out.
//!
//! A WebSocket server on 127.0.0.1 with JSON messages, for the app and later
//! for scripts. [`protocol`] has the messages.
//!
//! `bsim-local-api` decides who may connect. The BMS has an API of its own, with
//! the same rules.

mod client;
mod files;
pub mod protocol;

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use bsim_local_api::accept;
use schemars::generate::SchemaSettings;
use tokio::net::TcpListener;
use tokio::runtime::{self, Runtime};

pub use bsim_local_api::Key;

use crate::clock::Control;
use crate::protocols::AddressList;
use crate::simulation::Request;
use files::Files;
use protocol::{ClientMessage, ServerMessage};

/// The subprotocol that the server speaks.
pub const SUBPROTOCOL: &str = "building-simulator";

const TYPES_HEADER: &str = "\
// Made from core/src/api/protocol.rs. Do not change it here. To write it again:
// cargo run -p bsim-core --example write_api_types
";

/// The content of `app/src/shared/api.ts`.
///
/// # Panics
/// If a message has a type that cannot be written in TypeScript yet.
pub fn typescript() -> String {
    // A field that serde may leave out is optional.
    let settings = SchemaSettings::draft2020_12().for_serialize();
    let mut generator = settings.into_generator();
    generator.subschema_for::<ClientMessage>();
    generator.subschema_for::<ServerMessage>();
    bsim_local_api::typescript(TYPES_HEADER, SUBPROTOCOL, generator)
}

/// The server. It stops when this is dropped.
pub struct Server {
    port: u16,
    _runtime: Runtime,
}

impl Server {
    /// Listens on a free port of 127.0.0.1, for clients that know `key`. `network` says
    /// where each device is served.
    ///
    /// # Errors
    /// If the computer has no port or thread to give.
    pub fn start(
        control: Control<Request>,
        key: Key,
        network: Vec<AddressList>,
    ) -> io::Result<Self> {
        Self::start_in(None, control, key, network)
    }

    /// As [`Self::start`], for a building that is stored in `folder`. Clients can save it
    /// there.
    ///
    /// # Errors
    /// If the computer has no port or thread to give.
    pub fn start_in(
        folder: Option<PathBuf>,
        control: Control<Request>,
        key: Key,
        network: Vec<AddressList>,
    ) -> io::Result<Self> {
        // One thread is plenty: it only passes on messages, and is not the one
        // that simulates.
        let runtime = runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("local-api")
            .enable_all()
            .build()?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let listener = runtime.block_on(TcpListener::bind(address))?;
        let port = listener.local_addr()?.port();
        let network: Arc<[AddressList]> = network.into();
        let files = Arc::new(Files::new(folder));
        let serve = move |socket| {
            let (network, files) = (Arc::clone(&network), Arc::clone(&files));
            client::serve(socket, control.clone(), network, files)
        };
        runtime.spawn(accept(listener, key, SUBPROTOCOL, serve));
        Ok(Self {
            port,
            _runtime: runtime,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}
