//! The local API: what the BMS knows, for its screens in the app.
//!
//! A WebSocket server on 127.0.0.1 with JSON messages. [`protocol`] has the
//! messages, and `bsim-local-api` decides who may connect: only a client that knows
//! the key of this start, and never a web page.
//!
//! It tells only what the BMS has read over the network protocols. A device that is
//! silent is silent here too, whatever the building is really like.
//!
//! The BMS answers between two readings, so nothing in it ever waits for a client.

mod client;
pub mod protocol;

use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;

use bsim_local_api::accept;
use schemars::generate::SchemaSettings;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};

pub use bsim_local_api::Key;
pub(crate) use protocol::Look;
pub use protocol::{Command, State};

use crate::config::AddressList;
use crate::opcua_client::Certificate;
use crate::trends::Reading;
use protocol::{ClientMessage, ServerMessage};

/// The subprotocol that the server speaks.
pub const SUBPROTOCOL: &str = "building-simulator-bms";

/// How many clients can wait at once before the others have to wait with sending.
const QUEUE: usize = 16;

const TYPES_HEADER: &str = "\
// Made from bms/src/api/protocol.rs. Do not change it here. To write it again:
// cargo run -p bsim-bms --example write_bms_api_types
";

/// What a client wants from the BMS.
pub enum Order {
    /// To see all that it knows.
    Look(oneshot::Sender<State>),
    /// To have something done. The error says why it was refused.
    Do(Box<Command>, oneshot::Sender<Result<Answer, String>>),
}

/// What came of a command that was not refused.
pub enum Answer {
    Done,
    /// It comes when the disk has given it. The BMS does not wait for that.
    Trend(Reading),
    Found(Vec<AddressList>),
    /// A person must say yes to this certificate first.
    Untrusted(Certificate),
}

/// The side of the BMS: what clients ask for.
pub struct Requests {
    orders: mpsc::Receiver<Order>,
    changes: watch::Sender<()>,
}

/// The side of the clients.
#[derive(Clone)]
pub struct Handle {
    orders: mpsc::Sender<Order>,
    changes: watch::Receiver<()>,
}

/// Connects the clients with the BMS.
pub fn channel() -> (Handle, Requests) {
    let (order, orders) = mpsc::channel(QUEUE);
    let (change, changes) = watch::channel(());
    let handle = Handle {
        orders: order,
        changes,
    };
    let requests = Requests {
        orders,
        changes: change,
    };
    (handle, requests)
}

impl Requests {
    /// `None` when there can be no more. Nothing is lost when this is dropped.
    pub async fn next(&mut self) -> Option<Order> {
        self.orders.recv().await
    }

    /// Lets every client look again.
    pub fn tell_change(&self) {
        self.changes.send_replace(());
    }
}

impl Handle {
    /// `None` when the BMS has ended.
    async fn look(&self) -> Option<State> {
        let (answer, answered) = oneshot::channel();
        self.orders.send(Order::Look(answer)).await.ok()?;
        answered.await.ok()
    }

    async fn carry_out(&self, command: Command) -> Result<Answer, String> {
        let (answer, answered) = oneshot::channel();
        let ended = "the BMS has ended";
        let sent = self.orders.send(Order::Do(Box::new(command), answer)).await;
        sent.map_err(|_| ended)?;
        answered.await.map_err(|_| ended)?
    }
}

/// Listens on a free port of 127.0.0.1, for clients that know `key`, and returns the
/// port. `project` is the first thing that each of them is told. It needs a runtime,
/// and goes on until that ends.
///
/// # Errors
/// If the computer has no port to give.
pub async fn listen(project: protocol::Project, handle: Handle, key: Key) -> io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let project = Arc::new(ServerMessage::Project(Box::new(project)));
    let serve = move |socket| client::serve(socket, Arc::clone(&project), handle.clone());
    tokio::spawn(accept(listener, key, SUBPROTOCOL, serve));
    Ok(port)
}

/// The content of `app/src/shared/bms-api.ts`.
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
