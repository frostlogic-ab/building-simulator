//! The way to all devices behind one router.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use bacnet_client::client::{BACnetClient, Broadcast, Station};
use bacnet_client::discovery::DiscoveredDevice;
use bacnet_services::who_is::DeviceInstanceRange;
use bacnet_transport::bip::{BipMode, BipTransport, ForeignDeviceConfig};
use bacnet_types::enums::AbortReason;
use bacnet_types::error::{Error, RemoteError};
use tokio::sync::Mutex;
use tokio::time;

/// For how many seconds the router keeps the BMS in its list. The library asks again in time.
const REGISTERED: u16 = 60;

/// How many notices are kept from one poll to the next. When there are more, everything is read
/// again.
const NOTICES: usize = 8192;

/// How often to look for something that the library does not tell about.
const LOOK: Duration = Duration::from_millis(2);

/// How many times to ask who is there, within the time limit. A device may leave out an answer: those
/// of the library do when the same program has asked the same less than 0.2 s ago.
const QUESTIONS: u32 = 2;

/// A router, and one connection to it that all its devices share.
///
/// Programs on one computer cannot hear each other's broadcasts. The BMS therefore registers with
/// the router as a foreign device, which is the normal way to use BACnet across networks.
pub struct Network {
    router: SocketAddr,
    timeout: Duration,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    connection: Option<Arc<Connection>>,
    /// The last poll that asked for it, and what was wrong then.
    last: Option<(SystemTime, Option<String>)>,
    /// The port of the BMS. It stays the same, so that the router does not take a new connection
    /// for another program.
    port: u16,
}

/// One start of the library.
pub struct Connection {
    pub client: BACnetClient<BipTransport>,
    pub from: Option<SocketAddr>,
    /// If any device has answered, or not answered, since the last poll began.
    has_answered: AtomicBool,
    has_failed: AtomicBool,
}

/// Why a request was not done.
#[derive(Debug)]
pub enum Failed {
    /// The device did not answer in time, or could not be asked.
    NoAnswer(String),
    /// The device answered that it cannot do this.
    Refused(String),
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer(why) | Self::Refused(why) => f.write_str(why),
        }
    }
}

impl Network {
    pub fn new(router: SocketAddr, timeout: Duration) -> Arc<Self> {
        Arc::new(Self {
            router,
            timeout,
            state: Mutex::default(),
        })
    }

    pub fn router(&self) -> SocketAddr {
        self.router
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// The connection for the poll at `now`, or for something else. The devices ask for it at the
    /// same time, and only the first one that does has to wait for the router.
    ///
    /// # Errors
    /// Why there is none.
    pub async fn connect(&self, now: Option<SystemTime>) -> Result<Arc<Connection>, String> {
        let mut state = self.state.lock().await;
        let is_same_poll = |last: &&(SystemTime, _)| Some(last.0) == now;
        if let Some((_, Some(problem))) = state.last.as_ref().filter(is_same_poll) {
            return Err(problem.clone());
        }
        let is_new_poll = now.is_some() && state.last.as_ref().filter(is_same_poll).is_none();
        if is_new_poll && let Some(connection) = &state.connection {
            // The router may have been started again. Then it does not know the BMS any more.
            let has_answered = connection.has_answered.swap(false, Ordering::Relaxed);
            let has_failed = connection.has_failed.swap(false, Ordering::Relaxed);
            if has_failed && !has_answered {
                let connection = state.connection.take().and_then(Arc::into_inner);
                if let Some(mut connection) = connection {
                    // It is gone in any case.
                    let _ = connection.client.stop().await;
                } else {
                    // Someone still has it, and its port.
                    state.port = 0;
                }
            }
        }
        let connected = match &state.connection {
            Some(connection) => Ok(Arc::clone(connection)),
            None => self.start(&mut state.port).await.map(Arc::new),
        };
        if let Some(now) = now {
            state.last = Some((now, connected.as_ref().err().cloned()));
        }
        state.connection = connected.as_ref().ok().cloned();
        connected
    }

    async fn start(&self, port: &mut u16) -> Result<Connection, String> {
        let SocketAddr::V4(router) = self.router else {
            return Err("BACnet/IP needs an address with four numbers".to_owned());
        };
        let client = match self.client(router, *port).await {
            Err(_) if *port != 0 => self.client(router, 0).await,
            client => client,
        };
        let mut client = client.map_err(|error| format!("cannot use BACnet: {error}"))?;
        let until = Instant::now() + self.timeout;
        let is_registered = |client: &BACnetClient<BipTransport>| {
            let registration = client.foreign_registration();
            registration.is_ok_and(|it| it.registered)
        };
        while !is_registered(&client) {
            if Instant::now() >= until {
                let _ = client.stop().await;
                let seconds = self.timeout.as_secs_f64();
                return Err(format!("no router at {router} within {seconds} s"));
            }
            time::sleep(LOOK).await;
        }
        let from = match *client.local_mac() {
            [a, b, c, d, high, low] => {
                let port = u16::from_be_bytes([high, low]);
                Some(SocketAddr::from((Ipv4Addr::new(a, b, c, d), port)))
            }
            _ => None,
        };
        *port = from.map_or(0, |it| it.port());
        Ok(Connection {
            client,
            from,
            has_answered: AtomicBool::new(false),
            has_failed: AtomicBool::new(false),
        })
    }

    async fn client(
        &self,
        router: SocketAddrV4,
        port: u16,
    ) -> Result<BACnetClient<BipTransport>, Error> {
        // A router on this computer is reached from this computer only.
        let interface = if router.ip().is_loopback() {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        let timeout = u64::try_from(self.timeout.as_millis()).unwrap_or(u64::MAX);
        let client = BACnetClient::bip_builder()
            .interface(interface)
            .port(port)
            .broadcast_address(*router.ip())
            .mode(BipMode::Foreign(ForeignDeviceConfig {
                bbmd: router.into(),
                ttl: REGISTERED,
                renewal_interval: None,
            }))
            .apdu_timeout_ms(timeout)
            // The next poll is the next try.
            .apdu_retries(0)
            .cov_channel_capacity(NOTICES);
        client.build().await
    }

    /// Finds the device with this `number`. With `is_new`, what is known from an earlier search
    /// does not count, because the device can have moved.
    pub async fn find(
        &self,
        connection: &Connection,
        number: u32,
        is_new: bool,
    ) -> Result<Station, Failed> {
        let since = Instant::now();
        let find = async || {
            let known = connection.client.discovered_devices().await;
            known.into_iter().find(|it| {
                let has_said = it.last_announced.is_some_and(|at| !is_new || at >= since);
                it.object_identifier.instance_number() == number && has_said
            })
        };
        if let Some(device) = find().await {
            return Ok(station(&device));
        }
        let range = DeviceInstanceRange::new(number, number);
        let range = range.map_err(|error| Failed::NoAnswer(error.to_string()))?;
        for part in 1..=QUESTIONS {
            let asked = connection.client.who_is(Broadcast::Global, Some(range));
            asked.await.map_err(|error| self.failed(&error))?;
            while since.elapsed() < self.timeout * part / QUESTIONS {
                time::sleep(LOOK).await;
                if let Some(device) = find().await {
                    return Ok(station(&device));
                }
            }
        }
        connection.note(false);
        Err(self.no_answer())
    }

    /// Everyone who answers within the time limit, in the order of their numbers.
    pub async fn search(&self, connection: &Connection) -> Result<Vec<(u32, Station)>, String> {
        let since = Instant::now();
        for _ in 0..QUESTIONS {
            let asked = connection.client.who_is(Broadcast::Global, None).await;
            asked.map_err(|error| self.failed(&error).to_string())?;
            time::sleep(self.timeout / QUESTIONS).await;
        }
        let known = connection.client.discovered_devices().await;
        let answered = known
            .iter()
            .filter(|it| it.last_announced.is_some_and(|at| at >= since));
        let mut found: Vec<_> = answered
            .map(|it| (it.object_identifier.instance_number(), station(it)))
            .collect();
        found.sort_by_key(|(number, _)| *number);
        Ok(found)
    }

    pub fn failed(&self, error: &Error) -> Failed {
        match error {
            Error::Remote(RemoteError::Abort { reason }) if *reason == AbortReason::TSM_TIMEOUT => {
                self.no_answer()
            }
            Error::Timeout(_) | Error::RouterBusyTimeout(_) => self.no_answer(),
            Error::Remote(_) | Error::Structured { .. } => Failed::Refused(error.to_string()),
            error => Failed::NoAnswer(error.to_string()),
        }
    }

    fn no_answer(&self) -> Failed {
        let seconds = self.timeout.as_secs_f64();
        Failed::NoAnswer(format!("no answer within {seconds} s"))
    }
}

impl Connection {
    /// Notes if a device has answered.
    pub fn note(&self, has_answered: bool) {
        let noted = if has_answered {
            &self.has_answered
        } else {
            &self.has_failed
        };
        noted.store(true, Ordering::Relaxed);
    }
}

/// Where to send requests for a device.
fn station(device: &DiscoveredDevice) -> Station {
    match (device.source_network, &device.source_address) {
        // The library sends one request at a time to everything behind a router, so one silent
        // device would hold up all others. It does not when the request leaves out the router,
        // which hears it anyway.
        (Some(network), Some(address)) => Station::routed_via_local_broadcast(network, address),
        _ => Station::from(device),
    }
}
