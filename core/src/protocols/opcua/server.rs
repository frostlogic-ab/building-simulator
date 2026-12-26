//! The server of the library behind an address of a device.
//!
//! Each has the whole model of the standard in memory, which is 12 MB. So there is only one while
//! somebody is connected, and for a while after that. See docs/trials/opcua-memory.md.

use std::env;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use opcua::server::node_manager::memory::{InMemoryNodeManager, InMemoryNodeManagerBuilder};
use opcua::server::{
    ANONYMOUS_USER_TOKEN_ID, Server as LibraryServer, ServerBuilder, ServerEndpoint, ServerHandle,
    ServerUserToken,
};
use opcua::types::{BuildInfo, DateTime};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, watch};
use tokio::{task, time};

use super::nodes::{self, Clients, Nodes};
use super::secrets::{APPLICATION_URI, Secrets};
use crate::protocols::{Device, Network, NoAnswer};

/// How often a device with clients looks whether something has changed, in real time. A client
/// cannot ask for a shorter time.
const LOOK: Duration = Duration::from_millis(100);

/// How long the server is kept without a client, in real time. A client that has lost its
/// connection finds its subscriptions again until then.
const KEPT: Duration = Duration::from_secs(60);

/// Who can reach a server.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reach {
    /// Programs on this computer. They need to say nothing.
    Here,
    /// Those on the local network. They need a password, and a connection that nobody can
    /// change.
    Network,
}

/// One address of a device. The server of the library starts when somebody connects.
pub struct Server {
    pub device: Arc<Device>,
    pub network: Network,
    pub secrets: Arc<Secrets>,
    /// Where clients find it.
    pub address: SocketAddrV4,
    pub reach: Reach,
    pub running: Mutex<Option<Arc<Running>>>,
}

impl Server {
    /// The server for one more client, which says that it is there for as long as it has the
    /// second one of these. `None` when the device must not answer.
    pub async fn enter(self: &Arc<Self>) -> Option<(Arc<Running>, Arc<()>)> {
        let mut running = self.running.lock().await;
        // Also before anything starts: a silent device looks like one that is not there.
        let values = nodes::look(&self.device, &self.network).await.ok()?;
        let there = match &*running {
            Some(it) if !*it.over.borrow() => Arc::clone(it),
            _ => match self.start().await {
                Ok(started) => {
                    let started = Arc::new(started);
                    started.show(values);
                    let look = look_after(Arc::downgrade(self), Arc::downgrade(&started));
                    task::spawn(look);
                    *running = Some(Arc::clone(&started));
                    started
                }
                Err(error) => {
                    eprintln!("cannot serve {} over OPC UA: {error}", self.device.id);
                    return None;
                }
            },
        };
        let entered = Arc::clone(&there.clients_there);
        Some((there, entered))
    }

    async fn start(self: &Arc<Self>) -> Result<Running, String> {
        let told = |error: std::io::Error| error.to_string();
        // Only who passes on the messages connects here.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await;
        let listener = listener.map_err(told)?;
        let inside = listener.local_addr().map_err(told)?;
        let clients = Arc::new(Clients::default());
        let (over, _) = watch::channel(false);
        let nodes = Nodes {
            device: Arc::clone(&self.device),
            network: self.network.clone(),
            clients: Arc::clone(&clients),
            over: over.clone(),
        };
        let this = Arc::clone(self);
        let built = task::spawn_blocking(move || this.build(nodes)).await;
        let (server, handle) = built.map_err(|error| error.to_string())??;
        let nodes = handle.node_managers().get_of_type();
        let nodes = nodes.ok_or("the library has lost the device")?;
        let serving = task::spawn(server.run_with(listener));
        // The library takes the port of its listener for the one that clients know. It has done
        // so when it is ready.
        let port = &handle.info().port;
        while port.load(Ordering::Relaxed) == 0 {
            if serving.is_finished() {
                let ended = serving.await.map_err(|error| error.to_string())?;
                return Err(ended.err().unwrap_or_else(|| "it has ended".to_owned()));
            }
            time::sleep(Duration::from_millis(1)).await;
        }
        port.store(self.address.port(), Ordering::Relaxed);
        Ok(Running {
            inside,
            clients,
            over,
            clients_there: Arc::new(()),
            handle,
            nodes,
            looking: Mutex::new(()),
        })
    }

    fn build(&self, nodes: Nodes) -> Result<(LibraryServer, ServerHandle), String> {
        let certificate = self.secrets.certificate(*self.address.ip());
        let user = self.secrets.user();
        if self.reach == Reach::Network {
            certificate.as_ref().map_err(Clone::clone)?;
            user.as_ref().map_err(Clone::clone)?;
        }
        let mut users = Vec::new();
        let mut builder = ServerBuilder::new();
        if self.reach == Reach::Here {
            let anonymous = ANONYMOUS_USER_TOKEN_ID.to_owned();
            // Without a password, because nothing here would hide it.
            let open = ServerEndpoint::new_none("/", std::slice::from_ref(&anonymous));
            builder = builder.add_endpoint("open", open);
            users.push(anonymous);
        }
        if let Ok(user) = user {
            // The activity list has the name of the token.
            let token = ServerUserToken::user_pass(user.name.clone(), user.password);
            builder = builder.add_user_token(user.name.clone(), token);
            users.push(user.name);
        }
        match certificate {
            Ok(files) => {
                builder = builder
                    .certificate_path(files.certificate)
                    .private_key_path(files.private_key);
                type Secured = fn(&'static str, &[String]) -> ServerEndpoint;
                let secured: [(&str, Secured); 5] = [
                    // The library advises against only signing with this one.
                    ("encrypt-1", ServerEndpoint::new_basic256sha256_sign_encrypt),
                    ("sign-2", ServerEndpoint::new_aes128_sha256_rsaoaep_sign),
                    (
                        "encrypt-2",
                        ServerEndpoint::new_aes128_sha256_rsaoaep_sign_encrypt,
                    ),
                    ("sign-3", ServerEndpoint::new_aes256_sha256_rsapss_sign),
                    (
                        "encrypt-3",
                        ServerEndpoint::new_aes256_sha256_rsapss_sign_encrypt,
                    ),
                ];
                for (name, of) in secured {
                    builder = builder.add_endpoint(name, of("/", &users));
                }
            }
            // Programs on this computer can still connect without one.
            Err(error) => eprintln!("no signed connections over OPC UA: {error}"),
        }
        // It is only written to when there is a certificate.
        let clients = self.secrets.clients();
        let clients = clients.unwrap_or_else(|| env::temp_dir().join("building-simulator-opcua"));
        let address = self.address;
        let version = env!("CARGO_PKG_VERSION");
        builder
            .application_name(self.device.name.as_str())
            .application_uri(APPLICATION_URI)
            .product_uri("urn:building-simulator")
            .build_info(BuildInfo {
                product_uri: "urn:building-simulator".into(),
                manufacturer_name: "Building Simulator".into(),
                product_name: "Simulated device".into(),
                software_version: version.into(),
                build_number: version.into(),
                build_date: DateTime::null(),
            })
            .host(address.ip().to_string())
            .port(address.port())
            .discovery_urls(vec![format!("opc.tcp://{address}/")])
            .create_sample_keypair(false)
            .pki_dir(clients)
            // Those on the network have a password, and those on this computer need nothing.
            .trust_client_certs(true)
            .with_node_manager(InMemoryNodeManagerBuilder::new(nodes))
            .build()
    }
}

/// The server of the library, while it runs.
pub struct Running {
    /// Where it listens itself.
    pub inside: SocketAddr,
    pub clients: Arc<Clients>,
    /// Becomes true when nobody may hear anything more from it.
    pub over: watch::Sender<bool>,
    /// Each client has a copy.
    clients_there: Arc<()>,
    handle: ServerHandle,
    nodes: Arc<InMemoryNodeManager<Nodes>>,
    /// Two looks at the same time could show the older one last.
    looking: Mutex<()>,
}

impl Running {
    /// Shows what the device knows now, and tells those who have subscribed to it.
    ///
    /// # Errors
    /// If the device must not answer.
    pub async fn look(&self) -> Result<(), NoAnswer> {
        let _alone = self.looking.lock().await;
        let Nodes {
            device, network, ..
        } = self.nodes.inner();
        let values = nodes::look(device, network).await?;
        self.show(values);
        Ok(())
    }

    fn show(&self, values: Vec<(opcua::types::NodeId, opcua::types::DataValue)>) {
        let values = values.iter().map(|(id, value)| (id, None, value.clone()));
        let shown = self.nodes.set_values(self.handle.subscriptions(), values);
        debug_assert!(shown.is_ok(), "every point has a node");
    }

    fn has_clients(&self) -> bool {
        Arc::strong_count(&self.clients_there) > 1
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.handle.cancel();
    }
}

/// Looks for as long as there are clients. It ends the server when there have been none for a
/// while, or when the device is silent: what has no power forgets who was connected.
async fn look_after(server: Weak<Server>, running: Weak<Running>) {
    let mut unused = Duration::ZERO;
    loop {
        time::sleep(LOOK).await;
        let (Some(server), Some(running)) = (server.upgrade(), running.upgrade()) else {
            return;
        };
        if running.has_clients() {
            unused = Duration::ZERO;
            if running.look().await.is_err() {
                running.over.send_replace(true);
            }
        } else {
            unused += LOOK;
        }
        if unused < KEPT && !*running.over.borrow() {
            continue;
        }
        let mut there = server.running.lock().await;
        // Somebody can have come in the meantime.
        if *running.over.borrow() || !running.has_clients() {
            if there.as_ref().is_some_and(|it| Arc::ptr_eq(it, &running)) {
                *there = None;
            }
            return;
        }
    }
}
