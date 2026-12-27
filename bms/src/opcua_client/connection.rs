//! The way to the devices: a session with each, over a connection that nobody else can read or
//! change when the device can do that.

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use opcua::client::transport::{
    Connector, RequestRecv, StreamConnection, StreamConnector, TcpTransport, TransportConfiguration,
};
use opcua::client::{Client, ClientBuilder, ConnectionSource, Session};
use opcua::core::comms::tcp_codec::TcpCodec;
use opcua::crypto::{
    ApplicationCertificateKind, CertificateStore, CertificateStoreConfig,
    CertificateValidationContext, SecurityPolicy, X509,
};
use opcua::types::{EndpointDescription, Error, MessageSecurityMode, StatusCode, UserTokenType};
use tokio::io::split;
use tokio::net::TcpStream;
use tokio::sync::OnceCell;
use tokio::task::JoinHandle;
use tokio::time;
use tokio_util::codec::FramedRead;

use super::security::{APPLICATION_URI, Certificate, Security};
use super::values::words;

/// How long a device keeps a session that nobody uses, in milliseconds.
const SESSION: u32 = 30_000;

/// Connects to devices.
pub struct Caller {
    security: Arc<Security>,
    timeout: Duration,
    client: OnceCell<Client>,
}

/// A session with one device. It ends when this is dropped.
pub(super) struct Connection {
    pub session: Arc<Session>,
    /// This end of it.
    pub from: Option<SocketAddr>,
    events: JoinHandle<StatusCode>,
}

/// Why something was not done.
#[derive(Debug)]
pub(super) enum Failed {
    /// The device did not answer in time, or could not be asked.
    NoAnswer(String),
    /// A connection that worked is gone.
    Broken(String),
    /// The device has a certificate that nobody has said yes to.
    Untrusted(Box<Certificate>),
    /// The device answered that it cannot do this.
    Refused(String),
}

/// One address, and what is learnt when someone connects to it.
#[derive(Clone)]
struct Line {
    address: SocketAddr,
    timeout: Duration,
    heard: Arc<Mutex<Heard>>,
}

#[derive(Clone, Default)]
struct Heard {
    from: Option<SocketAddr>,
    problem: Option<String>,
}

impl Caller {
    pub fn new(security: Arc<Security>, timeout: Duration) -> Self {
        Self {
            security,
            timeout,
            client: OnceCell::new(),
        }
    }

    pub(super) fn timeout(&self) -> Duration {
        self.timeout
    }

    pub fn security(&self) -> &Arc<Security> {
        &self.security
    }

    async fn client(&self) -> Result<&Client, String> {
        let make = || async {
            let security = Arc::clone(&self.security);
            let trusts = move |certificate: &X509, _: &CertificateValidationContext<'_>| {
                if security.trusts(certificate) {
                    return Ok(());
                }
                let status = StatusCode::BadCertificateUntrusted;
                Err(Error::new(status, "nobody has said yes to it"))
            };
            let config = CertificateStoreConfig::default().certificate_validator(Arc::new(trusts));
            // The library writes none of this to a disk.
            let store = CertificateStore::new_in_memory(config);
            let config = ClientBuilder::new()
                .application_name("Building Simulator BMS")
                .application_uri(APPLICATION_URI)
                .product_uri(APPLICATION_URI)
                .session_name("BMS")
                .session_timeout(SESSION)
                // The next poll is the next try.
                .session_retry_limit(0)
                .recreate_subscriptions(false)
                .request_timeout(self.timeout)
                .into_config();
            Ok(Client::new_with_certificate_store(config, store))
        };
        self.client.get_or_try_init(make).await
    }

    /// Asks the device at `address` which ways to connect it has, and chooses the safest that the
    /// BMS can use. Gives this end of the connection too, which may be known when nothing else is.
    pub(super) async fn choose(
        &self,
        address: SocketAddr,
    ) -> (Option<SocketAddr>, Result<EndpointDescription, Failed>) {
        let line = self.line(address);
        let asked = async {
            let client = self.client().await.map_err(Failed::NoAnswer)?;
            let asked = client.get_endpoints(line.clone(), &[], &[]);
            match time::timeout(self.timeout, asked).await {
                Ok(Ok(endpoints)) => Ok(endpoints),
                Ok(Err(error)) => Err(self.not_connected(&line, error.status())),
                Err(_) => Err(self.no_answer()),
            }
        };
        let chosen = match asked.await {
            Ok(endpoints) => self.safest(endpoints).await,
            Err(why) => Err(why),
        };
        (line.heard().from, chosen)
    }

    /// Gives the client the certificate of the BMS. The library panics when it has to sign without.
    async fn be_known(&self) -> Result<(), String> {
        let kind = ApplicationCertificateKind::RSA;
        let (certificate, private_key) = self.security.own().await?;
        let store = self.client().await?.certificate_store();
        store.set_own_key_pair(kind, certificate.clone(), private_key.clone())
    }

    async fn safest(
        &self,
        endpoints: Vec<EndpointDescription>,
    ) -> Result<EndpointDescription, Failed> {
        let is_open = |it: &EndpointDescription| {
            let tokens = it.user_identity_tokens.as_ref();
            let mut tokens = tokens.into_iter().flatten();
            tokens.any(|it| it.token_type == UserTokenType::Anonymous)
        };
        let mut open: Vec<_> = endpoints.into_iter().filter(is_open).collect();
        if open.is_empty() {
            let why = "it only lets in those who have a name and a password";
            return Err(Failed::NoAnswer(why.to_owned()));
        }
        let policy =
            |it: &EndpointDescription| SecurityPolicy::from_uri(it.security_policy_uri.as_ref());
        let is_signed = |it: &EndpointDescription| match it.security_mode {
            MessageSecurityMode::Sign | MessageSecurityMode::SignAndEncrypt => {
                !matches!(policy(it), SecurityPolicy::None | SecurityPolicy::Unknown)
            }
            _ => false,
        };
        let is_plain = |it: &EndpointDescription| {
            it.security_mode == MessageSecurityMode::None && policy(it) == SecurityPolicy::None
        };
        // The device itself says how safe each is.
        let signed = open.iter().enumerate().filter(|(_, it)| is_signed(it));
        let best = signed.max_by_key(|(_, it)| {
            let is_secret = it.security_mode == MessageSecurityMode::SignAndEncrypt;
            (it.security_level, is_secret)
        });
        let Some((best, endpoint)) = best else {
            // Without a signature there is nothing to trust.
            let plain = open.into_iter().find(is_plain);
            let why = "the BMS knows none of the ways in which it signs";
            return plain.ok_or_else(|| Failed::NoAnswer(why.to_owned()));
        };
        let certificate = X509::from_byte_string(&endpoint.server_certificate);
        let certificate = certificate
            .map_err(|_| Failed::NoAnswer("its certificate cannot be read".to_owned()))?;
        if !self.security.trusts(&certificate) {
            let about = self.security.ask_about(&certificate);
            return Err(Failed::Untrusted(Box::new(about)));
        }
        self.be_known().await.map_err(Failed::NoAnswer)?;
        Ok(open.swap_remove(best))
    }

    /// Begins a session at `address`, in the way that was chosen.
    pub(super) async fn connect(
        &self,
        address: SocketAddr,
        mut endpoint: EndpointDescription,
    ) -> (Option<SocketAddr>, Result<Connection, Failed>) {
        let line = self.line(address);
        // A device can call itself by a name that is not known here.
        endpoint.endpoint_url = line.url().into();
        let begun = async {
            let client = self.client().await.map_err(Failed::NoAnswer)?;
            let store = Arc::clone(client.certificate_store());
            let builder = client.session_builder().with_connector(line.clone());
            let built = builder.connect_to_endpoint_directly(endpoint);
            let built = built.and_then(|it| it.build(store));
            let (session, events) = built.map_err(|it| Failed::NoAnswer(it.to_string()))?;
            let mut connection = Connection {
                session,
                from: None,
                events: tokio::spawn(events.run()),
            };
            // It connects, and then asks for a channel, a session and to come in.
            let connected = connection.session.wait_for_connection();
            match time::timeout(self.timeout * 2, connected).await {
                Ok(true) => Ok(connection),
                Ok(false) => {
                    let status = (&mut connection.events).await;
                    let status = status.unwrap_or(StatusCode::BadUnexpectedError);
                    Err(self.not_connected(&line, status))
                }
                Err(_) => Err(self.no_answer()),
            }
        };
        let begun = begun.await;
        let from = line.heard().from;
        let begun = begun.map(|mut connection| {
            connection.from = from;
            connection
        });
        (from, begun)
    }

    fn line(&self, address: SocketAddr) -> Line {
        Line {
            address,
            timeout: self.timeout,
            heard: Arc::default(),
        }
    }

    fn not_connected(&self, line: &Line, status: StatusCode) -> Failed {
        if let Some(problem) = line.heard().problem.take() {
            return Failed::NoAnswer(problem);
        }
        match self.failed(status) {
            Failed::Broken(why) | Failed::Refused(why) => {
                Failed::NoAnswer(format!("cannot connect: {why}"))
            }
            failed => failed,
        }
    }

    /// Why a request with this answer was not done.
    pub(super) fn failed(&self, status: StatusCode) -> Failed {
        use StatusCode as S;

        match status {
            S::BadTimeout | S::BadRequestTimeout => self.no_answer(),
            S::BadConnectionClosed
            | S::BadConnectionRejected
            | S::BadCommunicationError
            | S::BadNotConnected
            | S::BadServerNotConnected
            | S::BadDisconnect
            | S::BadSecureChannelClosed
            | S::BadSecureChannelIdInvalid
            | S::BadSecurityChecksFailed
            | S::BadSessionClosed
            | S::BadSessionIdInvalid
            | S::BadSessionNotActivated
            | S::BadServerHalted
            | S::BadShutdown => Failed::Broken(format!("the connection broke: {}", words(status))),
            _ => Failed::Refused(words(status)),
        }
    }

    fn no_answer(&self) -> Failed {
        let seconds = self.timeout.as_secs_f64();
        Failed::NoAnswer(format!("no answer within {seconds} s"))
    }
}

impl Connection {
    pub fn is_open(&self) -> bool {
        !self.events.is_finished()
    }

    /// Tells the device that the BMS goes, so that it forgets the session at once.
    pub async fn close(self, timeout: Duration) {
        // It is gone in any case.
        let _ = time::timeout(timeout, self.session.disconnect()).await;
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.events.abort();
    }
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer(why) | Self::Broken(why) | Self::Refused(why) => f.write_str(why),
            Self::Untrusted(_) => f.write_str("nobody has said yet that its certificate is right"),
        }
    }
}

impl Line {
    fn url(&self) -> String {
        format!("opc.tcp://{}/", self.address)
    }

    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn open(&self) -> Result<TcpStream, String> {
        let opened = time::timeout(self.timeout, TcpStream::connect(self.address)).await;
        let opened = opened.map_err(|_| {
            let seconds = self.timeout.as_secs_f64();
            format!("no answer within {seconds} s")
        })?;
        let stream = opened.map_err(|error| format!("cannot connect: {error}"))?;
        // The requests are small, and must not wait for each other.
        let _ = stream.set_nodelay(true);
        self.heard().from = stream.local_addr().ok();
        Ok(stream)
    }
}

impl ConnectionSource for Line {
    type Builder = Self;

    fn get_connector(&self, _: &EndpointDescription) -> Result<Self, Error> {
        Ok(self.clone())
    }
}

/// As that of the library, but it remembers where the connection comes from, and why there is
/// none.
impl Connector for Line {
    type Transport = TcpTransport;

    async fn connect(
        &self,
        channel: Arc<opcua::client::transport::SecureChannelState>,
        requests: RequestRecv,
        config: TransportConfiguration,
    ) -> Result<TcpTransport, Error> {
        let connect = |url: String, options| async move {
            let stream = self.open().await.map_err(|problem| {
                self.heard().problem = Some(problem.clone());
                Error::new(StatusCode::BadConnectionRejected, problem)
            })?;
            let (reader, writer) = split(stream);
            let reader = FramedRead::new(reader, TcpCodec::new(options));
            Ok(StreamConnection::new(reader, writer, url))
        };
        let connector = StreamConnector::new(connect, self.url());
        connector.connect(channel, requests, config).await
    }

    fn default_endpoint(&self) -> EndpointDescription {
        EndpointDescription::from(self.url().as_str())
    }
}
