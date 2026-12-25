//! The local API: commands in, state out.
//!
//! A WebSocket server on 127.0.0.1 with JSON messages, for the app and later
//! for scripts. [`protocol`] has the messages.
//!
//! `bsim-local-api` decides who may connect. The BMS has an API of its own, with
//! the same rules.

pub(crate) mod client;
mod files;
pub mod protocol;
mod recordings;
mod templates;

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use bsim_local_api::accept;
use schemars::generate::SchemaSettings;
use tokio::net::TcpListener;
use tokio::runtime::{self, Runtime};

pub use bsim_local_api::Key;
pub use templates::Templates;

use crate::clock::Control;
use crate::protocols::AddressBook;
use crate::simulation::Request;
use files::Files;
use protocol::{ClientMessage, ServerMessage};
use recordings::Recordings;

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

/// Where clients can store something. Without a folder, commands that need it are refused.
#[derive(Clone, Debug, Default)]
pub struct Folders {
    /// The building that runs is stored here, and is saved here again.
    pub building: Option<PathBuf>,
    /// For recordings of the run. It is made when it is first needed.
    pub recordings: Option<PathBuf>,
    /// The templates that come with the program. They are only read.
    pub templates: Option<PathBuf>,
    /// The templates of the user. It is made when it is first needed.
    pub own_templates: Option<PathBuf>,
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
        network: impl Into<AddressBook>,
    ) -> io::Result<Self> {
        Self::start_in(Folders::default(), control, key, network)
    }

    /// As [`Self::start`], for clients that can also store what is kept in `folders`.
    ///
    /// # Errors
    /// If the computer has no port or thread to give.
    pub fn start_in(
        folders: Folders,
        control: Control<Request>,
        key: Key,
        network: impl Into<AddressBook>,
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
        let network = network.into();
        let files = Arc::new(Files::new(folders.building));
        let templates = Templates::new(folders.templates, folders.own_templates);
        let templates = Arc::new(templates);
        // All clients see the same recording.
        let recordings = Recordings::new(control.clone(), network.clone(), folders.recordings);
        let recordings = Arc::new(recordings);
        let serve = move |socket| {
            client::serve(
                socket,
                control.clone(),
                network.clone(),
                Arc::clone(&files),
                Arc::clone(&templates),
                Arc::clone(&recordings),
            )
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
