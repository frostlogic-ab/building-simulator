//! The time of the BMS.
//!
//! With a simulated building, the BMS follows the time of the building, which
//! waits for it at every speed. With real equipment, or when the building does
//! not wait any more, the time comes from the clock of the computer.
//!
//! To follow, the BMS connects to the core on this computer. Each message is a
//! line of JSON:
//!
//! | From | Message | Meaning |
//! |---|---|---|
//! | BMS | `{"type":"hello","key":"..."}` | It wants to follow |
//! | Core | `{"type":"time","time_ms":1768176000000}` | It is this time, and the building waits for the BMS |
//! | BMS | `{"type":"run_until","time_ms":1768176005000}` | It has nothing to do before this time |
//!
//! The last two repeat. Nothing but the time comes this way: every value is read
//! and written over the network protocols. The core has its own description of
//! these messages, in `core/src/clock/followers.rs`.
//!
//! A followed time is the date and time that a clock on the wall of the building
//! shows, as if the building were in UTC.

use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time;

/// How long it may take to connect and hear the first time.
const CONNECT_TIME: Duration = Duration::from_secs(5);

/// The time between two attempts to follow the building again.
const RETRY: Duration = Duration::from_secs(1);

/// The longest message that is read, in bytes. Another program may have taken the
/// port when the building is gone.
const LONGEST: u64 = 1024;

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ToCore<'a> {
    Hello { key: &'a str },
    RunUntil { time_ms: i64 },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum FromCore {
    Time { time_ms: i64 },
}

/// Tells the time, and waits for it.
pub struct Clock {
    /// What time it was at `since`.
    known: SystemTime,
    since: Instant,
    /// `None` when the BMS was not told to follow anything.
    core: Option<Core>,
}

struct Core {
    address: SocketAddr,
    key: String,
    /// The reason when there is none: why the building does not wait any more.
    connection: Result<Connection, String>,
}

impl Clock {
    /// The time of the computer. It never goes back, also when someone sets that
    /// clock.
    pub fn of_computer() -> Self {
        Self {
            known: SystemTime::now(),
            since: Instant::now(),
            core: None,
        }
    }

    /// The time of the building that waits for followers on this port of
    /// 127.0.0.1. It waits from now on, until [`Self::wait_until`].
    ///
    /// # Errors
    /// Why it cannot be followed.
    pub async fn of_building(port: u16, key: String) -> io::Result<Self> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let (connection, now) = Connection::open(address, &key).await?;
        Ok(Self {
            known: now,
            since: Instant::now(),
            core: Some(Core {
                address,
                key,
                connection: Ok(connection),
            }),
        })
    }

    /// The time now. It stands still while the building waits for the BMS.
    pub fn now(&self) -> SystemTime {
        if self.is_following() {
            self.known
        } else {
            self.known + self.since.elapsed()
        }
    }

    fn is_following(&self) -> bool {
        self.core.as_ref().is_some_and(|it| it.connection.is_ok())
    }

    /// Waits until it is `time`, and returns the time that it is then.
    ///
    /// When the building does not wait any more, the time goes on from there with
    /// the clock of the computer, and the BMS tries to follow again. When that
    /// succeeds, this returns at once with the time of the building. That can be
    /// any time, also one that has already been.
    pub async fn wait_until(&mut self, time: SystemTime) -> SystemTime {
        let now = self.now();
        if time <= now {
            return now;
        }
        if let Some(core) = &mut self.core
            && let Ok(connection) = &mut core.connection
        {
            match connection.run_until(time).await {
                Ok(now) => {
                    self.known = now;
                    return now;
                }
                Err(error) => {
                    core.connection = Err(error.to_string());
                    self.since = Instant::now();
                }
            }
        }

        let wait = time.duration_since(self.now()).unwrap_or_default();
        let followed = match &mut self.core {
            Some(core) => time::timeout(wait, core.follow_again()).await.ok(),
            None => {
                time::sleep(wait).await;
                None
            }
        };
        if let Some(now) = followed {
            self.known = now;
        }
        self.now()
    }
}

/// Where the time comes from.
impl fmt::Display for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.core.as_ref().map(|it| &it.connection) {
            None => write!(f, "from this computer"),
            Some(Ok(_)) => write!(f, "from the building, which waits for the BMS"),
            Some(Err(why)) => write!(f, "from this computer, not the building ({why})"),
        }
    }
}

impl Core {
    /// Tries until it succeeds, and returns the time of the building.
    async fn follow_again(&mut self) -> SystemTime {
        loop {
            if let Ok((connection, now)) = Connection::open(self.address, &self.key).await {
                self.connection = Ok(connection);
                return now;
            }
            time::sleep(RETRY).await;
        }
    }
}

struct Connection {
    stream: BufReader<TcpStream>,
}

impl Connection {
    async fn open(address: SocketAddr, key: &str) -> io::Result<(Self, SystemTime)> {
        let open = async {
            let stream = TcpStream::connect(address).await?;
            // Small messages must not wait for more to send.
            stream.set_nodelay(true)?;
            let stream = BufReader::new(stream);
            let mut connection = Self { stream };
            connection.send(&ToCore::Hello { key }).await?;
            let now = connection.receive().await?;
            Ok((connection, now))
        };
        let opened = time::timeout(CONNECT_TIME, open).await;
        opened.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }

    /// There is no time limit, because the building may be paused.
    async fn run_until(&mut self, time: SystemTime) -> io::Result<SystemTime> {
        let time_ms = to_milliseconds(time);
        self.send(&ToCore::RunUntil { time_ms }).await?;
        self.receive().await
    }

    async fn send(&mut self, message: &ToCore<'_>) -> io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        self.stream.write_all(&line).await
    }

    async fn receive(&mut self) -> io::Result<SystemTime> {
        let mut line = String::new();
        let mut message = (&mut self.stream).take(LONGEST);
        if message.read_line(&mut line).await? == 0 {
            let why = "it closed the connection";
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, why));
        }
        let FromCore::Time { time_ms } = serde_json::from_str(&line)?;
        let time = from_milliseconds(time_ms);
        time.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "it gave an impossible time"))
    }
}

/// Since 1970. Part of a millisecond counts as a whole one, so that the BMS is
/// never told a time before the one it asked for.
fn to_milliseconds(time: SystemTime) -> i64 {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => {
            let milliseconds = after.as_nanos().div_ceil(1_000_000);
            i64::try_from(milliseconds).unwrap_or(i64::MAX)
        }
        Err(before) => {
            let milliseconds = before.duration().as_millis();
            i64::try_from(milliseconds).map_or(i64::MIN, |it| -it)
        }
    }
}

/// `None` when the computer cannot count that far.
fn from_milliseconds(milliseconds: i64) -> Option<SystemTime> {
    let distance = Duration::from_millis(milliseconds.unsigned_abs());
    if milliseconds < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(distance)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_whole_milliseconds_and_never_too_early() {
        for milliseconds in [-1500, -1, 0, 1, 1_768_176_005_000] {
            let time = from_milliseconds(milliseconds).expect("a time");
            assert_eq!(to_milliseconds(time), milliseconds);
            // The clock of Windows counts in units of 100 ns.
            let later = time + Duration::from_nanos(100);
            assert_eq!(to_milliseconds(later), milliseconds + 1);
        }
    }
}
