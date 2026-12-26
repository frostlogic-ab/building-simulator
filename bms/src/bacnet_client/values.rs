//! How values and units are written in BACnet.

use bacnet_encoding::primitives::{decode_application_value, encode_property_value};
use bacnet_types::enums::{EngineeringUnits, ObjectType as Raw};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bytes::BytesMut;

use crate::config::ObjectType;
use crate::points::Value;

/// The types of objects that can be points.
const TYPES: [(ObjectType, Raw); 9] = [
    (ObjectType::AnalogInput, Raw::ANALOG_INPUT),
    (ObjectType::AnalogOutput, Raw::ANALOG_OUTPUT),
    (ObjectType::AnalogValue, Raw::ANALOG_VALUE),
    (ObjectType::BinaryInput, Raw::BINARY_INPUT),
    (ObjectType::BinaryOutput, Raw::BINARY_OUTPUT),
    (ObjectType::BinaryValue, Raw::BINARY_VALUE),
    (ObjectType::MultiStateInput, Raw::MULTI_STATE_INPUT),
    (ObjectType::MultiStateOutput, Raw::MULTI_STATE_OUTPUT),
    (ObjectType::MultiStateValue, Raw::MULTI_STATE_VALUE),
];

/// `None` when there can be no object with this number.
pub fn identifier(object_type: ObjectType, instance: u32) -> Option<ObjectIdentifier> {
    let (_, raw) = TYPES.into_iter().find(|(it, _)| *it == object_type)?;
    ObjectIdentifier::new(raw, instance).ok()
}

/// `None` when the BMS cannot use objects of this type.
pub fn object_type(object: ObjectIdentifier) -> Option<ObjectType> {
    let mut types = TYPES.into_iter();
    let (object_type, _) = types.find(|(_, raw)| *raw == object.object_type())?;
    Some(object_type)
}

/// `None` when it is not of the kind that an object of this type has.
pub fn value(object_type: ObjectType, value: &PropertyValue) -> Option<Value> {
    use ObjectType::{BinaryInput, BinaryOutput, BinaryValue};

    match (object_type, value) {
        (BinaryInput | BinaryOutput | BinaryValue, &PropertyValue::Enumerated(it)) => {
            Some(Value::Switch(it != 0))
        }
        (BinaryInput | BinaryOutput | BinaryValue, _) => None,
        (it, &PropertyValue::Unsigned(state)) if it.is_choice() => {
            Some(Value::Number(state as f64))
        }
        (it, value) if !it.is_choice() => number(value).map(Value::Number),
        _ => None,
    }
}

/// What to write to an object of this type.
pub fn written(object_type: ObjectType, value: Value) -> PropertyValue {
    match value {
        Value::Switch(on) => PropertyValue::Enumerated(on.into()),
        Value::Number(number) if object_type.is_choice() => PropertyValue::Unsigned(number as u64),
        Value::Number(number) => PropertyValue::Real(number as f32),
    }
}

/// The number that someone meant. 21.3 in 32 bits is 21.299999237060547 in 64, but the shortest
/// text for it is 21.3.
pub fn number(value: &PropertyValue) -> Option<f64> {
    match value {
        PropertyValue::Real(number) if number.is_finite() => number.to_string().parse().ok(),
        _ => None,
    }
}

pub fn encode(value: &PropertyValue) -> Result<Vec<u8>, Error> {
    let mut encoded = BytesMut::new();
    encode_property_value(&mut encoded, value)?;
    Ok(encoded.to_vec())
}

/// All values of a property. A list has several.
pub fn decode(encoded: &[u8]) -> Result<Vec<PropertyValue>, Error> {
    let mut values = Vec::new();
    let mut at = 0;
    while at < encoded.len() {
        let (value, next) = decode_application_value(encoded, at)?;
        values.push(value);
        at = next;
    }
    Ok(values)
}

/// How the BMS writes a unit. `None` when it does not know it.
pub fn unit(raw: u32) -> Option<&'static str> {
    let units = [
        ("°C", EngineeringUnits::DEGREES_CELSIUS),
        ("K", EngineeringUnits::DEGREES_KELVIN),
        ("%", EngineeringUnits::PERCENT),
        ("ppm", EngineeringUnits::PARTS_PER_MILLION),
        ("l/s", EngineeringUnits::LITERS_PER_SECOND),
        ("l/min", EngineeringUnits::LITERS_PER_MINUTE),
        ("l/h", EngineeringUnits::LITERS_PER_HOUR),
        ("m³/s", EngineeringUnits::CUBIC_METERS_PER_SECOND),
        ("m³/h", EngineeringUnits::CUBIC_METERS_PER_HOUR),
        ("l", EngineeringUnits::LITERS),
        ("m³", EngineeringUnits::CUBIC_METERS),
        ("m/s", EngineeringUnits::METERS_PER_SECOND),
        ("Pa", EngineeringUnits::PASCALS),
        ("kPa", EngineeringUnits::KILOPASCALS),
        ("bar", EngineeringUnits::BARS),
        ("W", EngineeringUnits::WATTS),
        ("kW", EngineeringUnits::KILOWATTS),
        ("MW", EngineeringUnits::MEGAWATTS),
        ("Wh", EngineeringUnits::WATT_HOURS),
        ("kWh", EngineeringUnits::KILOWATT_HOURS),
        ("MWh", EngineeringUnits::MEGAWATT_HOURS),
        ("W/m²", EngineeringUnits::WATTS_PER_SQUARE_METER),
        ("V", EngineeringUnits::VOLTS),
        ("A", EngineeringUnits::AMPERES),
        ("Hz", EngineeringUnits::HERTZ),
        ("rpm", EngineeringUnits::REVOLUTIONS_PER_MINUTE),
        ("s", EngineeringUnits::SECONDS),
        ("min", EngineeringUnits::MINUTES),
        ("h", EngineeringUnits::HOURS),
        ("mm", EngineeringUnits::MILLIMETERS),
        ("m", EngineeringUnits::METERS),
        ("lx", EngineeringUnits::LUXES),
    ];
    let mut units = units.into_iter();
    units.find(|(_, it)| it.to_raw() == raw).map(|(it, _)| it)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_back_as_they_were_written() {
        for tenths in -500..=1000 {
            let number = Value::Number(f64::from(tenths) / 10.0);
            let object_type = ObjectType::AnalogValue;
            let encoded = encode(&written(object_type, number)).expect("a value");
            let decoded = decode(&encoded).expect("a value");
            assert_eq!(value(object_type, &decoded[0]), Some(number));
        }
    }

    #[test]
    fn a_value_must_be_of_the_kind_of_its_object() {
        let real = PropertyValue::Real(1.0);
        let state = PropertyValue::Unsigned(2);
        assert_eq!(value(ObjectType::BinaryValue, &real), None);
        assert_eq!(value(ObjectType::AnalogInput, &state), None);
        assert_eq!(
            value(ObjectType::AnalogInput, &PropertyValue::Real(f32::NAN)),
            None
        );
        assert_eq!(value(ObjectType::MultiStateInput, &real), None);
        let state = value(ObjectType::MultiStateInput, &state);
        assert_eq!(state, Some(Value::Number(2.0)));
    }
}
