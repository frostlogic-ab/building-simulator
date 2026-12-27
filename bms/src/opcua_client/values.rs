//! How values are written in OPC UA.

use opcua::types::{DataValue, StatusCode, Variant};

use crate::config::{Kind, VariableType};
use crate::points::Value;

/// The value that was read, or why there is none.
pub fn read(kind: Kind, read: &DataValue) -> Result<Value, String> {
    let status = read.status.unwrap_or(StatusCode::Good);
    if status.is_bad() {
        return Err(words(status));
    }
    let given = read.value.as_ref().ok_or("it has no value")?;
    let value = value(given).filter(|it| match it {
        Value::Switch(_) => kind == Kind::Switch,
        Value::Number(number) => kind == Kind::Number && number.is_finite(),
    });
    value.ok_or_else(|| "it gave a value of another kind".to_owned())
}

fn value(variant: &Variant) -> Option<Value> {
    Some(Value::Number(match variant {
        Variant::Boolean(on) => return Some(Value::Switch(*on)),
        Variant::SByte(it) => (*it).into(),
        Variant::Byte(it) => (*it).into(),
        Variant::Int16(it) => (*it).into(),
        Variant::UInt16(it) => (*it).into(),
        Variant::Int32(it) => (*it).into(),
        Variant::UInt32(it) => (*it).into(),
        Variant::Int64(it) => *it as f64,
        Variant::UInt64(it) => *it as f64,
        // 21.3 in 32 bits is 21.299999237060547 in 64, but the shortest text for it is 21.3.
        Variant::Float(it) => it.to_string().parse().ok()?,
        Variant::Double(it) => *it,
        _ => return None,
    }))
}

/// What to write to a variable of this type. A switch as a number is 0 or 1.
pub fn written(data_type: VariableType, value: Value) -> Variant {
    use VariableType as T;

    let number = match value {
        Value::Switch(on) => f64::from(u8::from(on)),
        Value::Number(number) => number,
    };
    match data_type {
        T::Boolean => Variant::Boolean(number != 0.0),
        T::SByte => Variant::SByte(number as i8),
        T::Byte => Variant::Byte(number as u8),
        T::Int16 => Variant::Int16(number as i16),
        T::UInt16 => Variant::UInt16(number as u16),
        T::Int32 => Variant::Int32(number as i32),
        T::UInt32 => Variant::UInt32(number as u32),
        T::Int64 => Variant::Int64(number as i64),
        T::UInt64 => Variant::UInt64(number as u64),
        T::Float => Variant::Float(number as f32),
        T::Double => Variant::Double(number),
    }
}

/// The type of a value. `None` when the BMS has no use for it, for example a text or a list.
pub fn type_of(variant: &Variant) -> Option<VariableType> {
    use VariableType as T;

    Some(match variant {
        Variant::Boolean(_) => T::Boolean,
        Variant::SByte(_) => T::SByte,
        Variant::Byte(_) => T::Byte,
        Variant::Int16(_) => T::Int16,
        Variant::UInt16(_) => T::UInt16,
        Variant::Int32(_) => T::Int32,
        Variant::UInt32(_) => T::UInt32,
        Variant::Int64(_) => T::Int64,
        Variant::UInt64(_) => T::UInt64,
        Variant::Float(_) => T::Float,
        Variant::Double(_) => T::Double,
        _ => return None,
    })
}

/// What went wrong, with the name that the standard has for it.
pub fn words(status: StatusCode) -> String {
    // Without the details that it can have in its lower half.
    let status = StatusCode::from(status.bits() & 0xFFFF_0000);
    let words = match status {
        StatusCode::BadWaitingForInitialData => "it has no value yet",
        StatusCode::BadNodeIdUnknown | StatusCode::BadNodeIdInvalid => "there is no such node",
        StatusCode::BadNotReadable => "it cannot be read",
        StatusCode::BadNotWritable => "it can only be read",
        StatusCode::BadUserAccessDenied => "it needs a user who may do this",
        StatusCode::BadOutOfRange => "the value is out of range",
        StatusCode::BadTypeMismatch => "it has another data type",
        _ => return status.to_string(),
    };
    format!("{words} ({status})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back_as_they_were_written() {
        use VariableType as T;

        for data_type in [T::Float, T::Double] {
            for tenths in -500..=1000 {
                let number = Value::Number(f64::from(tenths) / 10.0);
                let given = DataValue::value_only(written(data_type, number));
                assert_eq!(read(Kind::Number, &given), Ok(number), "{data_type:?}");
            }
        }
        for data_type in [
            T::SByte,
            T::Byte,
            T::Int16,
            T::UInt16,
            T::Int32,
            T::UInt32,
            T::Int64,
            T::UInt64,
        ] {
            let variant = written(data_type, Value::Number(7.0));
            assert_eq!(type_of(&variant), Some(data_type));
            let given = DataValue::value_only(variant);
            assert_eq!(read(Kind::Number, &given), Ok(Value::Number(7.0)));
        }
        let on = DataValue::value_only(written(T::Boolean, Value::Switch(true)));
        assert_eq!(read(Kind::Switch, &on), Ok(Value::Switch(true)));
    }

    #[test]
    fn a_value_that_is_no_value_says_why() {
        let given = |value: Variant| DataValue::value_only(value);
        assert!(read(Kind::Switch, &given(1.0.into())).is_err());
        assert!(read(Kind::Number, &given(true.into())).is_err());
        assert!(read(Kind::Number, &given(f64::NAN.into())).is_err());
        assert!(read(Kind::Number, &given("21".into())).is_err());
        let nothing = DataValue {
            status: Some(StatusCode::BadWaitingForInitialData),
            ..DataValue::default()
        };
        let why = "it has no value yet (BadWaitingForInitialData)".to_owned();
        assert_eq!(read(Kind::Number, &nothing), Err(why));
        // Someone at the device has decided it. It is a value all the same.
        let by_hand = DataValue {
            status: Some(StatusCode::GoodLocalOverride),
            ..given(1.0.into())
        };
        assert_eq!(read(Kind::Number, &by_hand), Ok(Value::Number(1.0)));
    }
}
