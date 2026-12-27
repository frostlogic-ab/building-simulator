//! A small OPC UA device that is made here, with the server of the library.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bsim_bms::opcua_client::Security;
use opcua::core::sync::Mutex;
use opcua::nodes::{AccessLevel, ObjectBuilder, VariableBuilder};
use opcua::server::diagnostics::NamespaceMetadata;
use opcua::server::node_manager::memory::{SimpleNodeManager, simple_node_manager};
use opcua::server::{
    ANONYMOUS_USER_TOKEN_ID, ServerBuilder, ServerEndpoint, ServerHandle, ServerUserToken,
};
use opcua::types::{
    DataTypeId, DataValue, DateTime, EUInformation, EnumValueType, ExtensionObject, LocalizedText,
    NodeId, ObjectId, ObjectTypeId, Range, StatusCode, VariableTypeId, Variant,
};
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub const TEMPERATURE: &str = "room-temperature";
pub const SETPOINT: &str = "setpoint";
pub const FROST: &str = "frost-alarm";
pub const AUTO: &str = "auto";
pub const ACKNOWLEDGE: &str = "acknowledge";
pub const MODE: &str = "mode";

const APPLICATION: &str = "urn:test-device";
/// The first namespace is that of the standard, and the second that of the application.
const NAMESPACE: &str = "urn:test-device:points";

/// Which ways to connect the device offers, besides what it always does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Signed and encrypted, and also without that.
    Signed,
    /// It has no certificate.
    Plain,
    /// Only for those who have a name and a password.
    WithPassword,
}

/// A device with a server of its own. It is gone when this is dropped.
pub struct OpcuaDevice {
    pub address: SocketAddr,
    handle: ServerHandle,
    nodes: Arc<SimpleNodeManager>,
    serving: JoinHandle<()>,
    written: Arc<Mutex<Vec<(&'static str, Variant)>>>,
    namespace: u16,
}

/// Where these tests keep certificates, so that each is made only once.
fn certificates() -> &'static Path {
    static FOLDER: OnceLock<TempDir> = OnceLock::new();
    FOLDER
        .get_or_init(|| tempfile::tempdir().expect("a folder"))
        .path()
}

/// The certificate of the device that calls itself so.
pub fn certificate(name: &str) -> PathBuf {
    certificates().join(name).join("own/cert.der")
}

/// A BMS that has said yes to nobody. The next one with the same folder knows whom it trusted.
pub fn stranger(folder: &Path) -> Arc<Security> {
    Arc::new(Security::new(Some(folder.join("security")), Vec::new()))
}

/// A BMS that trusts the device of the tests.
pub fn friend() -> Arc<Security> {
    let folder = certificates().join("bms");
    Arc::new(Security::new(Some(folder), vec![certificate("device")]))
}

impl OpcuaDevice {
    pub async fn start() -> Self {
        let anywhere = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        Self::start_at(anywhere, "device", Way::Signed).await
    }

    /// `name` says which certificate it has.
    pub async fn start_at(address: SocketAddr, name: &'static str, way: Way) -> Self {
        let listener = TcpListener::bind(address).await.expect("the port");
        let address = listener.local_addr().expect("an address");
        // It makes a key, and all nodes of the standard.
        let built = tokio::task::spawn_blocking(move || {
            static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _alone = ALONE.lock().expect("nothing panics here");
            let anonymous = ANONYMOUS_USER_TOKEN_ID.to_owned();
            let mut builder = ServerBuilder::new()
                .application_name("Test device")
                .application_uri(APPLICATION)
                .product_uri(APPLICATION)
                .host("127.0.0.1")
                .port(address.port())
                .discovery_urls(vec![format!("opc.tcp://{address}/")])
                .create_sample_keypair(way != Way::Plain)
                .pki_dir(certificates().join(name))
                .trust_client_certs(true)
                .with_node_manager(simple_node_manager(
                    NamespaceMetadata {
                        namespace_uri: NAMESPACE.to_owned(),
                        ..NamespaceMetadata::default()
                    },
                    "test",
                ));
            let users = if way == Way::WithPassword {
                let token = ServerUserToken::user_pass("operator", "secret");
                builder = builder.add_user_token("operator", token);
                vec!["operator".to_owned()]
            } else {
                let plain = ServerEndpoint::new_none("/", std::slice::from_ref(&anonymous));
                builder = builder.add_endpoint("plain", plain);
                vec![anonymous]
            };
            if way != Way::Plain {
                let signed = ServerEndpoint::new_basic256sha256_sign_encrypt("/", &users);
                builder = builder.add_endpoint("signed", signed);
            }
            builder.build().expect("a server")
        });
        let (server, handle) = built.await.expect("no panic");
        let nodes = handle.node_managers().get_of_type::<SimpleNodeManager>();
        let nodes = nodes.expect("the nodes");
        let namespace = handle.get_namespace_index(NAMESPACE).expect("a number");
        let serving = tokio::spawn(async move {
            // An error means that it has ended.
            let _ = server.run_with(listener).await;
        });
        let device = Self {
            address,
            handle,
            nodes,
            serving,
            written: Arc::default(),
            namespace,
        };
        device.add_nodes();
        device
    }

    fn node(&self, name: &str) -> NodeId {
        NodeId::new(self.namespace, name)
    }

    fn add_nodes(&self) {
        let mut space = self.nodes.address_space().write();
        let object = NodeId::new(self.namespace, 1);
        ObjectBuilder::new(&object, "Zone Unit 1", "The unit of zone 1")
            .has_type_definition(ObjectTypeId::BaseObjectType)
            .organized_by(ObjectId::ObjectsFolder)
            .insert(&mut *space);
        let range = |low, high| {
            let range = ExtensionObject::from_message(Range { low, high });
            ("EURange", DataTypeId::Range, Variant::from(range))
        };
        let celsius = || {
            let unit = EUInformation {
                display_name: LocalizedText::new("", "°C"),
                ..EUInformation::default()
            };
            let unit = ExtensionObject::from_message(unit);
            let name = "EngineeringUnits";
            (name, DataTypeId::EUInformation, Variant::from(unit))
        };
        let states: Vec<_> = (1..=3)
            .map(|value| {
                ExtensionObject::from_message(EnumValueType {
                    value,
                    ..EnumValueType::default()
                })
            })
            .collect();
        let states = ("EnumValues", DataTypeId::EnumValueType, states.into());
        let read = AccessLevel::CURRENT_READ;
        let write = AccessLevel::CURRENT_READ | AccessLevel::CURRENT_WRITE;
        let points: [(&str, Variant, DataTypeId, AccessLevel, Vec<_>); 7] = [
            (
                TEMPERATURE,
                21.0.into(),
                DataTypeId::Double,
                read,
                vec![range(-50.0, 100.0), celsius()],
            ),
            (
                SETPOINT,
                21_f32.into(),
                DataTypeId::Float,
                write,
                vec![range(5.0, 35.0), celsius()],
            ),
            (FROST, false.into(), DataTypeId::Boolean, read, vec![]),
            (AUTO, false.into(), DataTypeId::Boolean, write, vec![]),
            (
                ACKNOWLEDGE,
                false.into(),
                DataTypeId::Boolean,
                write,
                vec![],
            ),
            (MODE, 1_u32.into(), DataTypeId::UInt32, read, vec![states]),
            // The BMS has no use for a text.
            ("label", "Zone 1".into(), DataTypeId::String, read, vec![]),
        ];
        for (name, value, data_type, access, properties) in points {
            let node = self.node(name);
            VariableBuilder::new(&node, name, name)
                .has_type_definition(VariableTypeId::BaseDataVariableType)
                .data_type(data_type)
                .value_rank(-1)
                .value(value)
                .access_level(access)
                .user_access_level(access)
                .component_of(object.clone())
                .insert(&mut *space);
            for (property, data_type, value) in properties {
                let rank = if matches!(value, Variant::Array(_)) {
                    1
                } else {
                    -1
                };
                let id = self.node(&format!("{name}/{property}"));
                VariableBuilder::new(&id, property, property)
                    .has_type_definition(VariableTypeId::PropertyType)
                    .data_type(data_type)
                    .value_rank(rank)
                    .value(value)
                    .property_of(node.clone())
                    .insert(&mut *space);
            }
        }
        drop(space);
        for name in [SETPOINT, AUTO, ACKNOWLEDGE] {
            let written = Arc::clone(&self.written);
            let store = move |value: DataValue, _: &_| {
                let value = value.value.unwrap_or_default();
                if matches!(value, Variant::Float(it) if it > 35.0) {
                    return StatusCode::BadOutOfRange;
                }
                written.lock().push((name, value));
                StatusCode::Good
            };
            self.nodes
                .inner()
                .add_write_callback(self.node(name), store);
        }
    }

    /// Changes what a node says, as the device itself or another client would.
    pub fn set(&self, name: &str, value: impl Into<Variant>) {
        self.say(name, DataValue::new_now(value));
    }

    /// The node has no value any more.
    pub fn lose(&self, name: &str) {
        self.say(
            name,
            DataValue {
                status: Some(StatusCode::BadSensorFailure),
                source_timestamp: Some(DateTime::now()),
                server_timestamp: Some(DateTime::now()),
                ..DataValue::default()
            },
        );
    }

    fn say(&self, name: &str, value: DataValue) {
        let node = self.node(name);
        let subscriptions = self.handle.subscriptions();
        let said = self.nodes.set_value(subscriptions, &node, None, value);
        said.expect("there is such a node");
    }

    /// What clients have written since the last time.
    pub fn writes(&self) -> Vec<(&'static str, Variant)> {
        std::mem::take(&mut self.written.lock())
    }

    /// Returns when nobody listens at the address any more.
    pub async fn stop(mut self) {
        self.handle.cancel();
        // It says goodbye, unless it takes too long.
        let _ = tokio::time::timeout(super::common::PATIENCE, &mut self.serving).await;
    }
}

impl Drop for OpcuaDevice {
    fn drop(&mut self) {
        self.handle.cancel();
        self.serving.abort();
    }
}

/// The address list of the device, as the core would write it.
pub fn list(id: &str, address: SocketAddr) -> Json {
    let point = |id: &str, access: &str, node: &str, data_type: &str| {
        let is_switch = data_type == "Boolean";
        let unit = if is_switch { Json::Null } else { json!("°C") };
        let (min, max) = if is_switch { (0, 1) } else { (-50, 100) };
        json!({
            "point": id, "access": access, "node_id": format!("ns=2;s={node}"),
            "data_type": data_type, "kind": if is_switch { "switch" } else { "number" },
            "unit": unit, "min": min, "max": max,
        })
    };
    json!({
        "device": id, "name": format!("Device {id}"), "protocol": "opc-ua",
        "host": address.ip(), "port": address.port(),
        "points": [
            point("temperature", "read", TEMPERATURE, "Double"),
            point("setpoint", "read-write", SETPOINT, "Float"),
            point("frost-alarm", "read", FROST, "Boolean"),
            point("auto", "read-write", AUTO, "Boolean"),
            point("acknowledge", "read-write", ACKNOWLEDGE, "Boolean"),
        ],
    })
}
