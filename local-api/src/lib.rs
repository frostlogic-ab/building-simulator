//! What the local API of the core and that of the BMS have in common: who may
//! connect, how messages are sent, and how their types get to the app.
//!
//! Both are WebSocket servers on 127.0.0.1 with JSON messages. Each has messages,
//! a subprotocol and a key of its own.
//!
//! Whoever is on this computer can reach the port, also a web page in a browser.
//! So a client must know the [`Key`], which is made anew for each start. It
//! offers two subprotocols: that of the server, and the key. Those can also be set
//! from a page, and unlike an address they do not end up in error messages.
//!
//! A browser says with an `Origin` header which page connects, and no page can
//! prevent that. A connection with that header is refused, whatever it says and
//! even with the right key. The app has to connect without it.

mod typescript;

use std::time::Duration;

use futures_util::SinkExt;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::time;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{
    ErrorResponse, Request as Handshake, Response,
};
use tokio_tungstenite::tungstenite::http::header::{ORIGIN, SEC_WEBSOCKET_PROTOCOL};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error, Message};

pub use typescript::typescript;

/// A connected client.
pub type Socket = WebSocketStream<TcpStream>;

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
    pub fn is(&self, text: &str) -> bool {
        let pairs = self.0.bytes().zip(text.bytes());
        let difference = pairs.fold(0, |difference, (a, b)| difference | (a ^ b));
        self.0.len() == text.len() && difference == 0
    }
}

/// Lets in the clients that know `key`, and calls `serve` for each. It never ends.
pub async fn accept<S, F>(listener: TcpListener, key: Key, subprotocol: &'static str, serve: S)
where
    S: Fn(Socket) -> F + Clone + Send + 'static,
    F: Future<Output = Result<(), Error>> + Send,
{
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let (serve, key) = (serve.clone(), key.clone());
                tokio::spawn(async move {
                    if let Some(socket) = admit(stream, &key, subprotocol).await {
                        // An error means that the client is gone. It can come back.
                        let _ = serve(socket).await;
                    }
                });
            }
            // One client that failed, or too many at once. Do not spin on it.
            Err(_) => time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// `None` when the client may not connect.
async fn admit(stream: TcpStream, key: &Key, subprotocol: &'static str) -> Option<Socket> {
    // Small messages must not wait for more to send.
    stream.set_nodelay(true).ok()?;
    let check = |request: &Handshake, response| check(request, response, key, subprotocol);
    let handshake = accept_hdr_async(stream, check);
    time::timeout(HANDSHAKE_TIME, handshake).await.ok()?.ok()
}

fn check(
    request: &Handshake,
    mut response: Response,
    key: &Key,
    subprotocol: &'static str,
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
        HeaderValue::from_static(subprotocol),
    );
    Ok(response)
}

fn refusal(status: StatusCode, reason: &str) -> ErrorResponse {
    let mut response = ErrorResponse::new(Some(reason.to_owned()));
    *response.status_mut() = status;
    response
}

/// Sends one message as JSON.
///
/// # Errors
/// If the client is gone.
///
/// # Panics
/// If the message does not fit in JSON, such as a map with keys that are not text.
pub async fn send(socket: &mut Socket, message: &impl Serialize) -> Result<(), Error> {
    let text = serde_json::to_string(message).expect("every message fits in JSON");
    socket.send(Message::text(text)).await
}

/// Ends the connection with a client that does not follow the protocol.
///
/// # Errors
/// If the client is gone already.
pub async fn close(socket: &mut Socket, reason: &'static str) -> Result<(), Error> {
    let frame = CloseFrame {
        code: CloseCode::Policy,
        reason: reason.into(),
    };
    socket.close(Some(frame)).await
}

/// The id of a message, also when its command makes no sense. Without one there
/// is nothing to answer to.
pub fn id_of(text: &str) -> Option<u32> {
    #[derive(Deserialize)]
    struct AnyMessage {
        id: u32,
        #[serde(rename = "command")]
        _command: IgnoredAny,
    }
    let message: AnyMessage = serde_json::from_str(text).ok()?;
    Some(message.id)
}
