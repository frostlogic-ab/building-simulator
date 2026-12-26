//! A small BACnet device that is made here, with standard objects of the library.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bacnet_client::client::{BACnetClient, Station};
use bacnet_encoding::primitives::encode_property_value;
use bacnet_objects::DeviceIdentity;
use bacnet_objects::analog::{AnalogInputObject, AnalogValueObject};
use bacnet_objects::binary::{BinaryInputObject, BinaryValueObject};
use bacnet_objects::database::ObjectDatabase;
use bacnet_objects::device::{DeviceConfig, DeviceObject};
use bacnet_objects::multistate::MultiStateInputObject;
use bacnet_server::mutation::MutationTarget;
use bacnet_server::policy::FnPolicy;
use bacnet_server::server::{BACnetServer, ServerConfig};
use bacnet_transport::bbmd::ForeignDevicePolicy;
use bacnet_transport::bip::{BbmdOptions, BipMode, BipTransport};
use bacnet_types::enums::{EngineeringUnits, ObjectType, PropertyIdentifier as P};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bytes::BytesMut;
use serde_json::{Value as Json, json};

pub const NUMBER: u32 = 2001;

pub const TEMPERATURE: (ObjectType, u32) = (ObjectType::ANALOG_INPUT, 1);
pub const SETPOINT: (ObjectType, u32) = (ObjectType::ANALOG_VALUE, 1);
pub const FROST: (ObjectType, u32) = (ObjectType::BINARY_INPUT, 1);
pub const AUTO: (ObjectType, u32) = (ObjectType::BINARY_VALUE, 1);
pub const ACKNOWLEDGE: (ObjectType, u32) = (ObjectType::BINARY_VALUE, 2);
pub const MODE: (ObjectType, u32) = (ObjectType::MULTI_STATE_INPUT, 1);

/// A device with a router of its own. It is gone when this is dropped.
pub struct BacnetDevice {
    pub address: SocketAddr,
    /// Whether it agrees to send notices.
    pub sends_notices: Arc<AtomicBool>,
    server: BACnetServer<BipTransport>,
}

impl BacnetDevice {
    pub async fn start() -> Self {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let address = socket.local_addr().expect("an address");
        drop(socket);
        Self::start_at(address, true).await
    }

    pub async fn start_at(address: SocketAddr, sends_notices: bool) -> Self {
        let sends_notices = Arc::new(AtomicBool::new(sends_notices));
        let agrees = Arc::clone(&sends_notices);
        let policy = FnPolicy::new()
            .inline()
            .mutation(move |it| match it.target {
                MutationTarget::SubscribeCov(_) | MutationTarget::SubscribeCovProperty(_) => {
                    agrees.load(Ordering::Relaxed)
                }
                _ => true,
            });
        let identity = DeviceIdentity::new(NUMBER, 0).expect("a number");
        let identity = identity.with_name("Zone Unit 1");
        let about = DeviceObject::new(DeviceConfig {
            identity: identity.clone(),
            ..DeviceConfig::default()
        });
        let mut objects = objects();
        let added = objects.add(Box::new(about.expect("a device")));
        added.expect("room for it");
        let config = ServerConfig {
            device: identity,
            policy: Some(Arc::new(policy)),
            ..ServerConfig::default()
        };
        let mut transport =
            BipTransport::new(Ipv4Addr::LOCALHOST, address.port(), Ipv4Addr::LOCALHOST);
        transport.set_share_port_by_address(true);
        transport.set_mode(BipMode::Bbmd(BbmdOptions {
            foreign_device_policy: Some(ForeignDevicePolicy::default()),
            alone_on_subnet: true,
            ..BbmdOptions::default()
        }));
        let server = BACnetServer::start_clockless(config, objects, transport).await;
        let server = server.unwrap_or_else(|error| panic!("{}", error.into_parts().0));
        Self {
            address,
            sends_notices,
            server,
        }
    }

    pub async fn stop(mut self) {
        self.server.stop().await.expect("it stops");
    }

    /// Changes what an input measures.
    pub async fn measure(&self, object: (ObjectType, u32), value: PropertyValue) {
        let object = identifier(object);
        let changed = self.server.set_present_value_local(&object, value).await;
        changed.expect("it is an input");
    }

    /// Writes as someone else at this priority.
    pub async fn write(&self, object: (ObjectType, u32), priority: u8, value: PropertyValue) {
        let client = BACnetClient::bip_builder()
            .interface(Ipv4Addr::LOCALHOST)
            .port(0)
            .broadcast_address(Ipv4Addr::LOCALHOST);
        let mut client = client.build().await.expect("a client");
        let mut encoded = BytesMut::new();
        encode_property_value(&mut encoded, &value).expect("a value");
        let [high, low] = self.address.port().to_be_bytes();
        let station = Station::local(&[127, 0, 0, 1, high, low]);
        let (object, encoded) = (identifier(object), encoded.to_vec());
        let written = client.write_property(
            &station,
            object,
            P::PRESENT_VALUE,
            None,
            encoded,
            Some(priority),
        );
        written.await.expect("it can be written");
        client.stop().await.expect("it stops");
    }

    pub async fn value(&self, object: (ObjectType, u32)) -> PropertyValue {
        self.read(object, P::PRESENT_VALUE, None).await
    }

    /// What is written at this priority.
    pub async fn at(&self, object: (ObjectType, u32), priority: u8) -> PropertyValue {
        self.read(object, P::PRIORITY_ARRAY, Some(priority.into()))
            .await
    }

    async fn read(
        &self,
        object: (ObjectType, u32),
        property: P,
        index: Option<u32>,
    ) -> PropertyValue {
        let objects = self.server.database().read().await;
        let object = objects.get(&identifier(object)).expect("an object");
        object.read_property(property, index).expect("a value")
    }
}

fn identifier((object_type, instance): (ObjectType, u32)) -> ObjectIdentifier {
    ObjectIdentifier::new(object_type, instance).expect("an object")
}

fn objects() -> ObjectDatabase {
    let celsius = EngineeringUnits::DEGREES_CELSIUS;
    let mut objects = ObjectDatabase::new();
    let mut temperature = AnalogInputObject::new(1, "Room Temperature", celsius).expect("one");
    temperature.set_min_pres_value(-50.0);
    temperature.set_max_pres_value(100.0);
    temperature.set_present_value(21.0);
    let mut setpoint = AnalogValueObject::new(1, "setpoint", celsius).expect("one");
    setpoint.set_min_pres_value(5.0);
    setpoint.set_max_pres_value(35.0);
    setpoint.set_relinquish_default(21.0).expect("a value");
    let frost = BinaryInputObject::new(1, "frost-alarm").expect("one");
    let auto = BinaryValueObject::new(1, "auto").expect("one");
    let acknowledge = BinaryValueObject::new(2, "acknowledge").expect("one");
    let mode = MultiStateInputObject::new(1, "mode", 3).expect("one");
    objects.add(Box::new(temperature)).expect("room for it");
    objects.add(Box::new(setpoint)).expect("room for it");
    objects.add(Box::new(frost)).expect("room for it");
    objects.add(Box::new(auto)).expect("room for it");
    objects.add(Box::new(acknowledge)).expect("room for it");
    objects.add(Box::new(mode)).expect("room for it");
    objects
}

/// The address list of the device, as the core would write it.
pub fn list(id: &str, address: SocketAddr) -> Json {
    let point = |id: &str, access: &str, object_type: &str, instance: u32| {
        let is_switch = object_type.starts_with("binary");
        let unit = if is_switch { Json::Null } else { json!("°C") };
        let (min, max) = if is_switch { (0, 1) } else { (-50, 100) };
        json!({
            "point": id, "access": access, "object_type": object_type, "instance": instance,
            "kind": if is_switch { "switch" } else { "number" },
            "unit": unit, "min": min, "max": max,
        })
    };
    json!({
        "device": id, "name": format!("Device {id}"), "protocol": "bacnet-ip",
        "host": address.ip(), "port": address.port(), "device_number": NUMBER,
        "points": [
            point("temperature", "read", "analog-input", 1),
            point("setpoint", "read-write", "analog-value", 1),
            point("frost-alarm", "read", "binary-input", 1),
            point("auto", "read-write", "binary-value", 1),
            point("acknowledge", "read-write", "binary-value", 2),
        ],
    })
}
