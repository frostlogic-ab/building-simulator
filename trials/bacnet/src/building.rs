//! The router and the devices behind it.

use std::net::Ipv4Addr;
use std::sync::Arc;

use bacnet_network::router::{BACnetRouter, RouterOptions, RouterPort, StartedRouter};
use bacnet_objects::DeviceIdentity;
use bacnet_objects::analog::{AnalogInputObject, AnalogValueObject};
use bacnet_objects::database::ObjectDatabase;
use bacnet_objects::device::{DeviceConfig, DeviceObject};
use bacnet_server::server::BACnetServer;
use bacnet_transport::bbmd::ForeignDevicePolicy;
use bacnet_transport::bip::{BbmdOptions, BipMode, BipTransport};
use bacnet_types::enums::{EngineeringUnits, ObjectType};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};

use crate::network::{RouterSide, VirtualNetwork, VirtualPort};
use crate::plan::{Plan, sleep_until_ms};

const IP_NETWORK: u16 = 1;
const DEVICE_NETWORK: u16 = 2;

pub struct Building {
    pub router: BACnetRouter,
    pub network: Arc<VirtualNetwork>,
    devices: Vec<Arc<BACnetServer<VirtualPort>>>,
}

impl Building {
    pub async fn start(plan: &Plan, drop_every: u64) -> Result<Self, Box<dyn std::error::Error>> {
        // Several programs on one computer cannot hear each other's broadcasts on 127.0.0.1. The
        // clients therefore register with the router as "foreign devices", which is the normal
        // way to use BACnet across networks, and it passes broadcasts on to them.
        let mut ip = BipTransport::new(Ipv4Addr::LOCALHOST, plan.router_port, Ipv4Addr::LOCALHOST);
        // Without this, the port is open on every network card, and the library only drops what
        // comes from elsewhere.
        ip.set_share_port_by_address(true);
        ip.set_mode(BipMode::Bbmd(BbmdOptions {
            foreign_device_policy: Some(ForeignDevicePolicy {
                allowed_sources: Some(vec![Ipv4Addr::LOCALHOST.octets()]),
                ..ForeignDevicePolicy::default()
            }),
            alone_on_subnet: true,
            ..BbmdOptions::default()
        }));

        let last = plan.first_device + plan.devices - 1;
        let network = VirtualNetwork::new(drop_every, &address(last));
        let ports = vec![
            RouterPort::new(RouterSide::Ip(Box::new(ip)), IP_NETWORK),
            RouterPort::new(
                RouterSide::Virtual(network.station(&[0, 0, 0])),
                DEVICE_NETWORK,
            ),
        ];
        let StartedRouter {
            router, mut apdus, ..
        } = BACnetRouter::start(ports, RouterOptions::new()).await?;
        // The router is not a device itself, so nothing reads what is sent to it.
        tokio::spawn(async move { while apdus.recv().await.is_some() {} });

        let mut devices = Vec::new();
        for instance in plan.device_instances() {
            devices.push(Arc::new(start_device(plan, instance, &network).await?));
        }
        Ok(Self {
            router,
            network,
            devices,
        })
    }

    /// Lets the counter of every device go up until the end of the trial.
    pub fn count(&self, plan: &Plan) {
        for (instance, device) in plan.device_instances().zip(&self.devices) {
            let (plan, device) = (plan.clone(), Arc::clone(device));
            tokio::spawn(async move {
                let counter =
                    ObjectIdentifier::new(ObjectType::ANALOG_INPUT, plan.counter).unwrap();
                for count in 1.. {
                    let due = plan.count_due_ms(instance, count);
                    if due > plan.end_ms {
                        break;
                    }
                    sleep_until_ms(due).await;
                    let value = PropertyValue::Real(count as f32);
                    if let Err(error) = device.set_present_value_local(&counter, value).await {
                        eprintln!("Device {instance} could not count to {count}: {error}");
                    }
                }
            });
        }
    }
}

/// The three octets of the instance are the address on the virtual network.
fn address(instance: u32) -> [u8; 3] {
    let [_, address @ ..] = instance.to_be_bytes();
    address
}

async fn start_device(
    plan: &Plan,
    instance: u32,
    network: &Arc<VirtualNetwork>,
) -> Result<BACnetServer<VirtualPort>, Box<dyn std::error::Error>> {
    // Vendor 0 is a placeholder.
    let identity = DeviceIdentity::new(instance, 0)?.with_name(format!("Room unit {instance}"));
    let mut database = ObjectDatabase::new();
    database.add(Box::new(DeviceObject::new(DeviceConfig {
        identity: identity.clone(),
        ..DeviceConfig::default()
    })?))?;
    for point in 1..=plan.points {
        let name = format!("Room unit {instance}, air temperature at sensor number {point:02}");
        let mut input = AnalogInputObject::new(point, name, EngineeringUnits::DEGREES_CELSIUS)?;
        input.set_present_value(plan.point_value(instance, point));
        database.add(Box::new(input))?;
    }
    let counter = AnalogInputObject::new(plan.counter, "Counter", EngineeringUnits::NO_UNITS)?;
    database.add(Box::new(counter))?;
    for client in 1..=3 {
        let name = format!("Setpoint of client {client}");
        let setpoint = AnalogValueObject::new(client, name, EngineeringUnits::DEGREES_CELSIUS)?;
        database.add(Box::new(setpoint))?;
    }

    let port = network.station(&address(instance));
    let server = BACnetServer::generic_builder()
        .device(identity)
        .transport(port)
        .database(database)
        .build()
        .await?;
    Ok(server)
}
