use std::borrow::Cow;
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use bacnet_objects::command_source::CommandOrigin;
use bacnet_objects::property_metadata::{
    PropertyConformance, PropertyMetadata, PropertyWriteCapability, check_read_array_index,
    read_property_list,
};
use bacnet_objects::traits::BACnetObject;
use bacnet_types::enums::{
    EngineeringUnits, ErrorClass, ErrorCode, EventState, ObjectType, Polarity,
    PropertyIdentifier as P,
};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue, StatusFlags};
use tokio::task;

use super::device::Door;
use super::units::engineering_units;
use crate::model::values::{Value, ValueKind};
use crate::points::{Access, Refused};
use crate::protocols::{Device, DevicePoint, NotWritten, Place, PointAddress};

/// Which object a point is.
#[derive(Clone, Debug)]
pub struct Object {
    pub point: DevicePoint,
    object_type: ObjectType,
    instance: u32,
}

impl Object {
    /// One for each point, with numbers from 1 for each type, in the order of the points.
    pub fn all(device: &Device) -> Vec<Self> {
        let mut counts = BTreeMap::new();
        let objects = device.points.iter().map(|point| {
            let object_type = type_of(point);
            let count = counts.entry(object_type.to_raw()).or_insert(0);
            *count += 1;
            Self {
                point: point.clone(),
                object_type,
                instance: *count,
            }
        });
        objects.collect()
    }

    pub fn address(&self) -> PointAddress {
        let object_type = match self.object_type {
            ObjectType::ANALOG_INPUT => "analog-input",
            ObjectType::ANALOG_VALUE => "analog-value",
            ObjectType::BINARY_INPUT => "binary-input",
            ObjectType::BINARY_VALUE => "binary-value",
            ObjectType::MULTI_STATE_INPUT => "multi-state-input",
            _ => "multi-state-value",
        };
        let instance = self.instance;
        let place = Place::Object {
            object_type,
            instance,
        };
        let DevicePoint { id, kind, access } = &self.point;
        PointAddress::new(&id.point, *access, kind, place)
    }
}

fn type_of(point: &DevicePoint) -> ObjectType {
    let can_be_written = point.access == Access::ReadWrite;
    let (input, value) = match &point.kind {
        ValueKind::Switch => (ObjectType::BINARY_INPUT, ObjectType::BINARY_VALUE),
        ValueKind::Number { states, .. } if !states.is_empty() => {
            (ObjectType::MULTI_STATE_INPUT, ObjectType::MULTI_STATE_VALUE)
        }
        ValueKind::Number { .. } => (ObjectType::ANALOG_INPUT, ObjectType::ANALOG_VALUE),
    };
    if can_be_written { value } else { input }
}

/// An object as the library asks for it. It has no value of its own: it shows what its
/// [`Door`] has read, and passes writes on.
pub struct ServedObject {
    object: Object,
    id: ObjectIdentifier,
    /// Its place among the points of the device.
    index: usize,
    door: Arc<Door>,
    rows: Vec<PropertyMetadata>,
}

impl ServedObject {
    pub fn new(object: Object, index: usize, door: Arc<Door>) -> Result<Self, Error> {
        Ok(Self {
            id: ObjectIdentifier::new(object.object_type, object.instance)?,
            rows: rows(&object),
            object,
            index,
            door,
        })
    }

    fn write(&self, value: &PropertyValue, client: SocketAddr) -> Result<(), Error> {
        let kind = &self.object.point.kind;
        let value = match (kind, value) {
            (ValueKind::Switch, &PropertyValue::Enumerated(number @ (0 | 1))) => {
                Value::Switch(number == 1)
            }
            (ValueKind::Switch, PropertyValue::Enumerated(_)) => {
                return Err(refused(ErrorCode::VALUE_OUT_OF_RANGE));
            }
            (ValueKind::Number { states, .. }, &PropertyValue::Unsigned(number))
                if !states.is_empty() =>
            {
                Value::Number(number as f64)
            }
            (ValueKind::Number { states, .. }, &PropertyValue::Real(number))
                if states.is_empty() =>
            {
                Value::Number(as_written(number))
            }
            _ => return Err(refused(ErrorCode::INVALID_DATA_TYPE)),
        };
        if kind.problem_with(value).is_some() {
            return Err(refused(ErrorCode::VALUE_OUT_OF_RANGE));
        }
        let point = self.object.point.id.clone();
        // The library writes while it holds this device and nothing else. Its runtime goes on
        // with another thread in the meantime.
        let written = task::block_in_place(|| self.door.write(client, point, value));
        written.map_err(|error| match error {
            NotWritten::Refused(Refused::BadValue(_)) => refused(ErrorCode::VALUE_OUT_OF_RANGE),
            NotWritten::Refused(Refused::ReadOnly) => refused(ErrorCode::WRITE_ACCESS_DENIED),
            // When the device is silent, nobody gets to see this.
            NotWritten::Refused(_) | NotWritten::Ended => out_of_order(),
        })
    }
}

impl BACnetObject for ServedObject {
    fn object_identifier(&self) -> ObjectIdentifier {
        self.id
    }

    fn object_name(&self) -> &str {
        self.object.point.id.point.as_str()
    }

    fn read_property(&self, property: P, index: Option<u32>) -> Result<PropertyValue, Error> {
        check_read_array_index(self, property, index)?;
        let kind = &self.object.point.kind;
        let text = |text: &str| PropertyValue::CharacterString(text.to_owned());
        Ok(match (property, kind) {
            (P::OBJECT_IDENTIFIER, _) => PropertyValue::ObjectIdentifier(self.id),
            (P::OBJECT_NAME, _) => text(self.object_name()),
            (P::OBJECT_TYPE, _) => PropertyValue::Enumerated(self.id.object_type().to_raw()),
            (P::PROPERTY_LIST, _) => return read_property_list(&self.rows, index),
            (P::PRESENT_VALUE, _) => {
                let value = self.door.shown(self.index).ok_or_else(out_of_order)?.value;
                match value {
                    Value::Switch(on) => PropertyValue::Enumerated(on.into()),
                    Value::Number(number) if !kind.states().is_empty() => {
                        PropertyValue::Unsigned(number as u64)
                    }
                    Value::Number(number) => PropertyValue::Real(number as f32),
                }
            }
            (P::STATUS_FLAGS, _) => {
                let shown = self.door.shown(self.index).ok_or_else(out_of_order)?;
                let mut flags = StatusFlags::empty();
                flags.set(StatusFlags::OVERRIDDEN, shown.is_overridden);
                PropertyValue::BitString {
                    unused_bits: 4,
                    data: vec![flags.bits() << 4],
                }
            }
            // An alarm is a point of its own here, so no object is ever in alarm itself.
            (P::EVENT_STATE, _) => PropertyValue::Enumerated(EventState::NORMAL.to_raw()),
            (P::OUT_OF_SERVICE, _) => PropertyValue::Boolean(false),
            (P::POLARITY, _) => PropertyValue::Enumerated(Polarity::NORMAL.to_raw()),
            (P::DESCRIPTION, ValueKind::Number { unit, .. }) => text(&format!("In {unit}")),
            (P::UNITS, ValueKind::Number { unit, .. }) => {
                let units = engineering_units(unit).unwrap_or(EngineeringUnits::NO_UNITS);
                PropertyValue::Enumerated(units.to_raw())
            }
            (P::MIN_PRES_VALUE, ValueKind::Number { min, .. }) => PropertyValue::Real(*min as f32),
            (P::MAX_PRES_VALUE, ValueKind::Number { max, .. }) => PropertyValue::Real(*max as f32),
            (P::NUMBER_OF_STATES, _) => PropertyValue::Unsigned(kind.states().len() as u64),
            (P::STATE_TEXT, _) => {
                let states = kind.states();
                match index {
                    None => PropertyValue::List(states.iter().map(|it| text(it)).collect()),
                    Some(0) => PropertyValue::Unsigned(states.len() as u64),
                    Some(number) => {
                        let state = states.get(number as usize - 1);
                        text(state.ok_or_else(|| refused(ErrorCode::INVALID_ARRAY_INDEX))?)
                    }
                }
            }
            _ => return Err(refused(ErrorCode::UNKNOWN_PROPERTY)),
        })
    }

    fn write_property(
        &mut self,
        _: P,
        _: Option<u32>,
        _: PropertyValue,
        _: Option<u8>,
    ) -> Result<(), Error> {
        // Everything that comes from the network says from whom.
        Err(refused(ErrorCode::WRITE_ACCESS_DENIED))
    }

    fn write_property_from(
        &mut self,
        property: P,
        _: Option<u32>,
        value: PropertyValue,
        _: Option<u8>,
        origin: &CommandOrigin,
    ) -> Result<(), Error> {
        let has = |row: &&PropertyMetadata| row.property_identifier == property;
        let Some(row) = self.rows.iter().find(has) else {
            return Err(refused(ErrorCode::UNKNOWN_PROPERTY));
        };
        if !row.write_capability.is_writable() {
            return Err(refused(ErrorCode::WRITE_ACCESS_DENIED));
        }
        // Only the present value can be written.
        self.write(&value, address_of(origin))
    }

    fn property_metadata(&self) -> Cow<'_, [PropertyMetadata]> {
        Cow::Borrowed(&self.rows)
    }
}

/// The properties that an object has.
fn rows(object: &Object) -> Vec<PropertyMetadata> {
    use PropertyConformance::{Optional, RequiredRead};
    use PropertyWriteCapability::{Always, ReadOnly};

    let mut properties = vec![
        (P::OBJECT_IDENTIFIER, RequiredRead),
        (P::OBJECT_NAME, RequiredRead),
        (P::OBJECT_TYPE, RequiredRead),
        (P::PRESENT_VALUE, RequiredRead),
        (P::STATUS_FLAGS, RequiredRead),
        (P::EVENT_STATE, RequiredRead),
        (P::OUT_OF_SERVICE, RequiredRead),
    ];
    match &object.point.kind {
        ValueKind::Switch if object.point.access == Access::Read => {
            properties.push((P::POLARITY, RequiredRead));
        }
        ValueKind::Switch => {}
        ValueKind::Number { states, .. } if !states.is_empty() => {
            properties.push((P::NUMBER_OF_STATES, RequiredRead));
            properties.push((P::STATE_TEXT, Optional));
        }
        ValueKind::Number { unit, .. } => {
            properties.push((P::UNITS, RequiredRead));
            properties.push((P::MIN_PRES_VALUE, Optional));
            properties.push((P::MAX_PRES_VALUE, Optional));
            if engineering_units(unit).is_none() {
                properties.push((P::DESCRIPTION, Optional));
            }
        }
    }
    properties.push((P::PROPERTY_LIST, RequiredRead));
    let can_be_written = object.point.access == Access::ReadWrite;
    let rows = properties.into_iter().map(|(property, conformance)| {
        let is_writable = property == P::PRESENT_VALUE && can_be_written;
        let write = if is_writable { Always } else { ReadOnly };
        PropertyMetadata::new(property, conformance, None, write)
    });
    rows.collect()
}

/// Who wrote, as the router saw it: four bytes of address and two of port.
fn address_of(origin: &CommandOrigin) -> SocketAddr {
    let mac = match origin {
        CommandOrigin::Remote { actual_address, .. } => actual_address.mac_address.as_slice(),
        CommandOrigin::Local { .. } => &[],
    };
    match *mac {
        [a, b, c, d, high, low] => {
            let port = u16::from_be_bytes([high, low]);
            SocketAddr::from((Ipv4Addr::new(a, b, c, d), port))
        }
        // Someone behind another router, which has other addresses there.
        _ => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
    }
}

/// The number that someone meant. 21.3 in 32 bits is 21.299999237060547 in 64, but the
/// shortest text for it is 21.3.
fn as_written(number: f32) -> f64 {
    let text = number.to_string();
    text.parse().unwrap_or_else(|_| f64::from(number))
}

fn refused(code: ErrorCode) -> Error {
    Error::protocol(ErrorClass::PROPERTY, code)
}

fn out_of_order() -> Error {
    Error::protocol(ErrorClass::DEVICE, ErrorCode::OPERATIONAL_PROBLEM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_as_they_were_written() {
        for (written, meant) in [(21.3, 21.3), (-0.1, -0.1), (3000.0, 3000.0), (0.05, 0.05)] {
            assert_eq!(as_written(written), meant);
        }
        assert!(as_written(f32::NAN).is_nan());
        assert_eq!(as_written(f32::INFINITY), f64::INFINITY);
    }
}
