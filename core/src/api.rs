//! The local API: commands in, state out.
//!
//! A WebSocket server on 127.0.0.1 with JSON messages, for the app and later
//! for scripts. [`protocol`] has the messages.
//!
//! Whoever is on this computer can reach the port, also a web page in a browser.
//! So a client must know the [`Key`], which is made anew for each start. It
//! offers two subprotocols: [`SUBPROTOCOL`] and the key. Those can also be set
//! from a page, and unlike an address they do not end up in error messages.
//!
//! A browser says with an `Origin` header which page connects, and no page can
//! prevent that. A connection with that header is refused, whatever it says and
//! even with the right key. The app has to connect without it.

mod client;
pub mod protocol;
mod typescript;

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::{self, Runtime};
use tokio::time;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{
    ErrorResponse, Request as Handshake, Response,
};
use tokio_tungstenite::tungstenite::http::header::{ORIGIN, SEC_WEBSOCKET_PROTOCOL};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};

pub use typescript::typescript;

use crate::clock::Control;
use crate::simulation::Request;

/// The subprotocol that the server speaks.
pub const SUBPROTOCOL: &str = "building-simulator";

/// A client that has not said who it is after this time is cut off.
const HANDSHAKE_TIME: Duration = Duration::from_secs(5);

/// What a client must know to connect.
#[derive(Clone)]
pub struct Key(String);

impl Key {
    const SHORTEST: usize = 32;

    /// # Errors
    /// Why `text` cannot be a key. It must be hard to guess, and fit in a header.
    pub fn new(text: &str) -> Result<Self, String> {
        let fits = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if text.len() < Self::SHORTEST {
            Err(format!(
                "the key must have at least {} characters",
                Self::SHORTEST
            ))
        } else if !text.chars().all(fits) {
            Err("the key can only have letters, digits, \"-\" and \"_\"".to_owned())
        } else {
            Ok(Self(text.to_owned()))
        }
    }

    /// Takes the same time wherever the first difference is, so that a key cannot
    /// be guessed bit by bit.
    pub(crate) fn is(&self, text: &str) -> bool {
        let pairs = self.0.bytes().zip(text.bytes());
        let difference = pairs.fold(0, |difference, (a, b)| difference | (a ^ b));
        self.0.len() == text.len() && difference == 0
    }
}

/// The server. It stops when this is dropped.
pub struct Server {
    port: u16,
    _runtime: Runtime,
}

impl Server {
    /// Listens on a free port of 127.0.0.1, for clients that know `key`.
    ///
    /// # Errors
    /// If the computer has no port or thread to give.
    pub fn start(control: Control<Request>, key: Key) -> io::Result<Self> {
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
        runtime.spawn(accept(listener, control, key));
        Ok(Self {
            port,
            _runtime: runtime,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

async fn accept(listener: TcpListener, control: Control<Request>, key: Key) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let (control, key) = (control.clone(), key.clone());
                tokio::spawn(async move {
                    if let Some(socket) = admit(stream, &key).await {
                        // An error means that the client is gone. It can come back.
                        let _ = client::serve(socket, control).await;
                    }
                });
            }
            // One client that failed, or too many at once. Do not spin on it.
            Err(_) => time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// `None` when the client may not connect.
async fn admit(stream: TcpStream, key: &Key) -> Option<WebSocketStream<TcpStream>> {
    // Small messages must not wait for more to send.
    stream.set_nodelay(true).ok()?;
    let check = |request: &Handshake, response| check(request, response, key);
    let handshake = accept_hdr_async(stream, check);
    time::timeout(HANDSHAKE_TIME, handshake).await.ok()?.ok()
}

fn check(
    request: &Handshake,
    mut response: Response,
    key: &Key,
) -> Result<Response, ErrorResponse> {
    if request.headers().contains_key(ORIGIN) {
        return Err(refusal(
            StatusCode::FORBIDDEN,
            "a web page cannot connect to the simulator",
        ));
    }
    let offers = request.headers().get_all(SEC_WEBSOCKET_PROTOCOL);
    let mut offers = offers
        .iter()
        .filter_map(|it| it.to_str().ok())
        .flat_map(|it| it.split(',').map(str::trim));
    if !offers.any(|it| key.is(it)) {
        return Err(refusal(
            StatusCode::UNAUTHORIZED,
            "the key is missing or wrong",
        ));
    }
    response.headers_mut().insert(
        SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static(SUBPROTOCOL),
    );
    Ok(response)
}

fn refusal(status: StatusCode, reason: &str) -> ErrorResponse {
    let mut response = ErrorResponse::new(Some(reason.to_owned()));
    *response.status_mut() = status;
    response
}
