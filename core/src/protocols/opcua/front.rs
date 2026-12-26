//! Passes on the messages between clients and the server of a device.
//!
//! The library knows neither from where a client connects nor that a device can be silent. So
//! clients connect here. Each message in OPC UA TCP comes in chunks, and each chunk says first
//! what it is and how long it is, also when the rest is encrypted. That is all that is read here.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, BufWriter, copy_buf};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::{select, time};

use super::nodes::Clients;
use super::server::{Running, Server};

/// The start of a chunk: three letters for what it is, one for whether more follow, and its
/// length.
const HEADER: usize = 8;

/// More clients than this do not get in at the same time.
const MOST: usize = 100;

/// Who is served at a port now. `None` when nobody may answer there.
pub type Offered = watch::Receiver<Option<Arc<Server>>>;

/// Serves all who connect. Their connections end with this, and when another server is offered.
pub async fn listen(listener: TcpListener, offered: Offered) {
    let mut connections = JoinSet::new();
    loop {
        select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, client)) if connections.len() < MOST => {
                    connections.spawn(connect(stream, client, offered.clone()));
                }
                Ok(_) => {}
                // The computer has no more room for one. Do not spin on that.
                Err(_) => time::sleep(Duration::from_millis(100)).await,
            },
            Some(_) = connections.join_next() => {}
        }
    }
}

async fn connect(stream: TcpStream, client: SocketAddr, mut offered: Offered) {
    let Some(server) = offered.borrow_and_update().clone() else {
        return;
    };
    select! {
        biased;
        _ = offered.changed() => {}
        // Either side can leave at any time.
        _ = pass_on(stream, client, &server) => {}
    }
}

/// Passes on everything until one of the two is gone, or the device becomes silent.
async fn pass_on(stream: TcpStream, client: SocketAddr, server: &Arc<Server>) -> io::Result<()> {
    let Some((running, _entered)) = server.enter().await else {
        return Ok(());
    };
    let inside = TcpStream::connect(running.inside).await?;
    // Small messages must not wait for more to send.
    stream.set_nodelay(true)?;
    inside.set_nodelay(true)?;
    let (from_client, to_client) = stream.into_split();
    let (from_server, to_server) = inside.into_split();
    let channels = Channels {
        clients: Arc::clone(&running.clients),
        client,
        numbers: Vec::new(),
    };
    let mut over = running.over.subscribe();
    select! {
        biased;
        _ = over.wait_for(|it| *it) => Ok(()),
        ended = to_the_client(from_server, to_client, channels) => ended,
        ended = to_the_server(from_client, to_server, &running) => ended,
    }
}

/// The device looks before it sees each chunk, so that every answer is about now.
async fn to_the_server(
    from: OwnedReadHalf,
    to: OwnedWriteHalf,
    running: &Running,
) -> io::Result<()> {
    let (mut from, mut to) = (BufReader::new(from), BufWriter::new(to));
    loop {
        let (header, rest) = read_header(&mut from).await?;
        if running.look().await.is_err() {
            return Ok(());
        }
        to.write_all(&header).await?;
        copy_rest(&mut from, &mut to, rest).await?;
    }
}

async fn to_the_client(
    from: OwnedReadHalf,
    to: OwnedWriteHalf,
    mut channels: Channels,
) -> io::Result<()> {
    let (mut from, mut to) = (BufReader::new(from), BufWriter::new(to));
    loop {
        let (header, mut rest) = read_header(&mut from).await?;
        to.write_all(&header).await?;
        // The answer to a client that opens a secure channel has the number of that first.
        if header.starts_with(b"OPN") && rest >= 4 {
            let number = from.read_u32_le().await?;
            channels.add(number);
            to.write_u32_le(number).await?;
            rest -= 4;
        }
        copy_rest(&mut from, &mut to, rest).await?;
    }
}

/// The start of the next chunk, and how much follows it.
async fn read_header(from: &mut BufReader<OwnedReadHalf>) -> io::Result<([u8; HEADER], u64)> {
    let mut header = [0; HEADER];
    from.read_exact(&mut header).await?;
    let [.., a, b, c, d] = header;
    let length = u64::from(u32::from_le_bytes([a, b, c, d]));
    let rest = length.checked_sub(HEADER as u64);
    // It is no OPC UA.
    Ok((header, rest.ok_or(io::ErrorKind::InvalidData)?))
}

async fn copy_rest(
    from: &mut BufReader<OwnedReadHalf>,
    to: &mut (impl AsyncWrite + Unpin),
    rest: u64,
) -> io::Result<()> {
    if copy_buf(&mut from.take(rest), to).await? < rest {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    to.flush().await
}

/// The secure channels of one connection. The server must not take the next client for this one.
struct Channels {
    clients: Arc<Clients>,
    client: SocketAddr,
    numbers: Vec<u32>,
}

impl Channels {
    fn add(&mut self, number: u32) {
        // It comes again each time that the client renews its keys.
        if !self.numbers.contains(&number) {
            self.numbers.push(number);
            self.clients.set(number, self.client);
        }
    }
}

impl Drop for Channels {
    fn drop(&mut self) {
        for &number in &self.numbers {
            self.clients.forget(number);
        }
    }
}
