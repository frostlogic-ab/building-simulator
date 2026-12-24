//! Lets the BMS follow the simulated time, so that the clock waits for it.
//!
//! At high speed the BMS would otherwise react late and control badly. It gets
//! only the time this way. All values still travel over the network protocols.
//!
//! This is a TCP server on 127.0.0.1. Each message is a line of JSON:
//!
//! | From | Message | Meaning |
//! |---|---|---|
//! | Follower | `{"type":"hello","key":"..."}` | It wants to follow. The key is a [`Key`] |
//! | Core | `{"type":"time","time_ms":1768176000000}` | The clock stands still here, and waits for the follower |
//! | Follower | `{"type":"run_until","time_ms":1768176005000}` | It has done its work, and has nothing to do before this time |
//!
//! The last two repeat until one side closes the connection. A time is the
//! simulated date and time in milliseconds since 1970-01-01 00:00, both on the
//! clocks of the building. The core tells the first step at or after the time
//! that was asked for.
//!
//! The core lets go of a follower that does not answer within [`TIME_LIMIT`], or
//! that says anything else than the above. The building then runs on without it,
//! and it may connect again. Other programs are never waited for: they do not
//! have the key.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Control, Moment, STEP, wall_time};
use crate::api::Key;

/// How long the clock waits for an answer, in real time. A BMS needs a while when
/// a device is silent, because it waits for that device.
pub const TIME_LIMIT: Duration = Duration::from_secs(5);

/// What the clock is waiting for, in [`super::Status::held_by`].
const NAME: &str = "BMS";

/// The longest message that is read, in bytes.
const LONGEST: usize = 1024;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum FromFollower {
    Hello { key: String },
    RunUntil { time_ms: i64 },
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ToFollower {
    Time { time_ms: i64 },
}

/// The server. When it is dropped, it lets nobody new in.
pub struct Followers {
    address: SocketAddr,
    closed: Arc<AtomicBool>,
}

impl Followers {
    /// Listens on a free port of 127.0.0.1, for followers that know `key`.
    ///
    /// # Errors
    /// If the computer has no port or thread to give.
    pub fn start<C: Send + 'static>(control: Control<C>, key: Key) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let closed = Arc::new(AtomicBool::new(false));
        let is_closed = Arc::clone(&closed);
        thread::Builder::new()
            .name("followers".to_owned())
            .spawn(move || accept(&listener, &control, &key, &is_closed))?;
        Ok(Self { address, closed })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }
}

impl Drop for Followers {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        // It wakes the thread that listens, which then sees that it is over.
        let _ = TcpStream::connect(self.address);
    }
}

fn accept<C: Send + 'static>(
    listener: &TcpListener,
    control: &Control<C>,
    key: &Key,
    closed: &AtomicBool,
) {
    loop {
        let accepted = listener.accept();
        if closed.load(Ordering::Acquire) {
            return;
        }
        let started = accepted.and_then(|(stream, _)| {
            let (control, key) = (control.clone(), key.clone());
            let follower = thread::Builder::new().name("follower".to_owned());
            // An error means that the clock does not wait for it any more. It can
            // come back.
            follower.spawn(move || drop(serve(stream, &control, &key)))
        });
        if started.is_err() {
            // One that failed, or too many at once. Do not spin on it.
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Serves one follower until the clock ends. The clock runs freely again when
/// this returns, however that happens.
fn serve<C>(mut stream: TcpStream, control: &Control<C>, key: &Key) -> io::Result<()> {
    // Small messages must not wait for more to send.
    stream.set_nodelay(true)?;
    match receive(&mut stream)? {
        FromFollower::Hello { key: offered } if key.is(&offered) => {}
        _ => return Err(refused("it does not know the key")),
    }

    let hold = control.hold(NAME);
    while let Some(now) = hold.wait() {
        let time_ms = milliseconds(now);
        send(&mut stream, &ToFollower::Time { time_ms })?;
        let FromFollower::RunUntil { time_ms: asked } = receive(&mut stream)? else {
            return Err(refused("it already said hello"));
        };
        let ahead = u64::try_from(asked.saturating_sub(time_ms)).unwrap_or(0);
        if ahead == 0 {
            // The building would stand still for ever.
            return Err(refused("it must ask for a later time"));
        }
        let steps = ahead.div_ceil(STEP.as_millis() as u64);
        hold.run_until(now.step().saturating_add(steps));
    }
    Ok(())
}

fn milliseconds(moment: Moment) -> i64 {
    moment.date_time().and_utc().timestamp_millis()
}

fn send(stream: &mut TcpStream, message: &ToFollower) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)
}

/// Reads one message. The time limit is for all of it, so that sending it bit by
/// bit does not help. A follower only speaks when it is its turn, so nothing can
/// come after the message.
fn receive(stream: &mut TcpStream) -> io::Result<FromFollower> {
    let deadline = wall_time() + TIME_LIMIT;
    let mut message = [0; LONGEST];
    let mut length = 0;
    while !message[..length].ends_with(b"\n") {
        let left = deadline.saturating_duration_since(wall_time());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        // It reads nothing when the message is too long, or the follower is gone.
        match stream.read(&mut message[length..])? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            read => length += read,
        }
    }
    Ok(serde_json::from_slice(&message[..length])?)
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}
