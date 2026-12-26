//! Finds the devices on a network, and what the BMS can read and write in each.

use std::collections::BTreeSet;
use std::net::SocketAddr;

use bacnet_client::client::Station;
use bacnet_types::constructed::{PropertyReference, ReadAccessSpecification};
use bacnet_types::enums::{ObjectType as Raw, PropertyIdentifier as P};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use futures_util::future::join_all;

use super::network::{Connection, Network};
use super::values;
use crate::config::{Access, AddressList, Kind, PointAddress, Protocol};

/// The limits of a number whose device does not say any.
const LARGEST: f64 = 1e6;

/// Asks who is there, and then each device for its points. It takes at least as long as the
/// network gives a device to answer.
///
/// # Errors
/// Why nobody could be asked.
pub async fn find(network: &Network) -> Result<Vec<AddressList>, String> {
    let connection = network.connect(None).await?;
    let found = network.search(&connection).await?;
    let devices = found.iter().map(|(number, station)| Device {
        connection: &connection,
        station,
        router: network.router(),
        number: *number,
    });
    let lists = join_all(devices.map(async |it| it.list().await)).await;
    let mut ids = BTreeSet::new();
    let lists = lists.into_iter().flatten().map(|mut list| {
        // The standard says that there are no two with the same name, but that is not certain.
        if !ids.insert(list.device.clone()) {
            list.device = format!("{}-{}", list.device, list.device_number.unwrap_or_default());
        }
        list
    });
    Ok(lists.collect())
}

/// One that has said that it is there.
struct Device<'a> {
    connection: &'a Connection,
    station: &'a Station,
    router: SocketAddr,
    number: u32,
}

impl Device<'_> {
    /// `None` when it does not answer any more.
    async fn list(&self) -> Option<AddressList> {
        let device = ObjectIdentifier::new(Raw::DEVICE, self.number).ok()?;
        let [name, description] = self
            .read(device, [P::OBJECT_NAME, P::DESCRIPTION])
            .await
            .ok()?;
        let name = text(name);
        let objects = self.read_one(device, P::OBJECT_LIST).await.ok()?;
        let mut points: Vec<PointAddress> = Vec::new();
        for object in objects {
            let PropertyValue::ObjectIdentifier(object) = object else {
                continue;
            };
            let Some(mut point) = self.point(object).await else {
                continue;
            };
            if points.iter().any(|it| it.point == point.point) {
                let (object_type, instance) = (object.object_type(), object.instance_number());
                point.point = id(
                    &format!("{}-{object_type}-{instance}", point.point),
                    "point",
                );
            }
            points.push(point);
        }
        let id = id(
            name.as_deref().unwrap_or_default(),
            &format!("device-{}", self.number),
        );
        Some(AddressList {
            name: text(description).or(name).unwrap_or_else(|| id.clone()),
            device: id,
            protocol: Protocol::BacnetIp,
            host: self.router.ip(),
            port: self.router.port(),
            device_number: Some(self.number),
            unit_number: None,
            points,
        })
    }

    /// `None` when the BMS has no use for this object, for example a trend log.
    async fn point(&self, object: ObjectIdentifier) -> Option<PointAddress> {
        let object_type = values::object_type(object)?;
        let instance = object.instance_number();
        let asked = [
            P::OBJECT_NAME,
            P::DESCRIPTION,
            P::UNITS,
            P::MIN_PRES_VALUE,
            P::MAX_PRES_VALUE,
            P::NUMBER_OF_STATES,
            // Whoever has it has priorities, and those are for writing.
            P::RELINQUISH_DEFAULT,
        ];
        let [name, description, unit, min, max, states, default] =
            self.read(object, asked).await.ok()?;
        let kind = object_type.kind();
        let number = |it: Option<PropertyValue>| it.as_ref().and_then(values::number);
        // Some devices answer for states also where there are none.
        let (min, max) = match (kind, states) {
            (Kind::Switch, _) => (0.0, 1.0),
            (_, Some(PropertyValue::Unsigned(states))) if object_type.is_choice() => {
                (1.0, states as f64)
            }
            _ => (
                number(min).unwrap_or(-LARGEST),
                number(max).unwrap_or(LARGEST),
            ),
        };
        let unit = match unit {
            Some(PropertyValue::Enumerated(raw)) => values::unit(raw).map(str::to_owned),
            _ => None,
        };
        // The simulator writes a unit there that BACnet has no number for.
        let written_out = text(description).and_then(|it| Some(it.strip_prefix("In ")?.to_owned()));
        let unit = unit.or(written_out).filter(|it| !it.is_empty());
        Some(PointAddress {
            point: id(
                text(name).as_deref().unwrap_or_default(),
                &format!("{object_type}-{instance}"),
            ),
            access: if default.is_some() && !object_type.is_input() {
                Access::ReadWrite
            } else {
                Access::Read
            },
            table: None,
            address: None,
            data_type: None,
            scale: None,
            object_type: Some(object_type),
            instance: Some(instance),
            kind,
            unit: unit.filter(|_| kind == Kind::Number),
            min,
            max: max.max(min),
        })
    }

    /// These properties of one object. `None` for one that it does not have.
    async fn read<const N: usize>(
        &self,
        object: ObjectIdentifier,
        properties: [P; N],
    ) -> Result<[Option<PropertyValue>; N], Error> {
        let asked = ReadAccessSpecification {
            object_identifier: object,
            list_of_property_references: properties
                .map(|it| PropertyReference {
                    property_identifier: it,
                    property_array_index: None,
                })
                .to_vec(),
        };
        let client = &self.connection.client;
        let answer = client.read_property_multiple(self.station, vec![asked]);
        match answer.await {
            Ok(answer) => {
                let results = answer.list_of_read_access_results.into_iter();
                let mut results: Vec<_> = results.flat_map(|it| it.list_of_results).collect();
                Ok(properties.map(|property| {
                    let at = results
                        .iter()
                        .position(|it| it.property_identifier == property)?;
                    let encoded = results.swap_remove(at).property_value?;
                    values::decode(&encoded).ok()?.into_iter().next()
                }))
            }
            // A small device may only know the simple request.
            Err(Error::Remote(_)) => {
                let mut values = properties.map(|_| None);
                for (value, property) in values.iter_mut().zip(properties) {
                    let read = self.read_one(object, property).await;
                    *value = read.ok().and_then(|it| it.into_iter().next());
                }
                Ok(values)
            }
            Err(error) => Err(error),
        }
    }

    /// All values of one property.
    async fn read_one(
        &self,
        object: ObjectIdentifier,
        property: P,
    ) -> Result<Vec<PropertyValue>, Error> {
        let client = &self.connection.client;
        let answer = client.read_property(self.station, object, property, None);
        values::decode(&answer.await?.property_value)
    }
}

fn text(value: Option<PropertyValue>) -> Option<String> {
    match value {
        Some(PropertyValue::CharacterString(text)) if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

/// A name as an id of the project: small letters and digits with `-` between them. It is
/// `otherwise` when nothing is left.
fn id(name: &str, otherwise: &str) -> String {
    let mut id = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    match id.trim_end_matches('-') {
        "" => otherwise.to_owned(),
        id => id.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::id;

    #[test]
    fn a_name_becomes_an_id() {
        assert_eq!(id("room-unit-1", "x"), "room-unit-1");
        assert_eq!(id("Zone 3 / Temp (°C)", "x"), "zone-3-temp-c");
        assert_eq!(id("--", "device-7"), "device-7");
    }
}
