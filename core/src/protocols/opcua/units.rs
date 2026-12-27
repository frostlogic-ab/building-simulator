use opcua::types::{EUInformation, LocalizedText};

/// Where the numbers of the units come from.
const UNECE: &str = "http://www.opcfoundation.org/UA/units/un/cefact";

/// What OPC UA says of a unit. One that has no number in its list still has its name.
pub fn engineering_unit(unit: &str) -> EUInformation {
    let (code, description) = match unece(unit) {
        Some((code, description)) => (Some(code), description),
        None => (None, unit),
    };
    let text = |it: &str| LocalizedText::new("", it);
    EUInformation {
        namespace_uri: UNECE.into(),
        unit_id: code.map_or(-1, unit_id),
        display_name: text(unit),
        description: text(description),
    }
}

/// The common code of the United Nations for a unit, and its name there. `None` when it has
/// none, or we do not know it.
fn unece(unit: &str) -> Option<(&'static str, &'static str)> {
    Some(match unit {
        "" | "doors" => ("C62", "one"),
        "°C" => ("CEL", "degree Celsius"),
        "K" => ("KEL", "kelvin"),
        "%" => ("P1", "percent"),
        "ppm" => ("59", "part per million"),
        "l/s" => ("G51", "litre per second"),
        "l/min" => ("L2", "litre per minute"),
        "l/h" => ("E32", "litre per hour"),
        "m³/s" => ("MQS", "cubic metre per second"),
        "m³/h" => ("MQH", "cubic metre per hour"),
        "l" => ("LTR", "litre"),
        "m³" => ("MTQ", "cubic metre"),
        "m/s" => ("MTS", "metre per second"),
        "Pa" => ("PAL", "pascal"),
        "kPa" => ("KPA", "kilopascal"),
        "bar" => ("BAR", "bar [unit of pressure]"),
        "W" => ("WTT", "watt"),
        "kW" => ("KWT", "kilowatt"),
        "MW" => ("MAW", "megawatt"),
        "Wh" => ("WHR", "watt hour"),
        "kWh" => ("KWH", "kilowatt hour"),
        "MWh" => ("MWH", "megawatt hour (1000 kW.h)"),
        "W/m²" => ("D54", "watt per square metre"),
        "V" => ("VLT", "volt"),
        "A" => ("AMP", "ampere"),
        "Hz" => ("HTZ", "hertz"),
        "rpm" => ("RPM", "revolutions per minute"),
        "s" => ("SEC", "second [unit of time]"),
        "min" => ("MIN", "minute [unit of time]"),
        "h" => ("HUR", "hour"),
        "mm" => ("MMT", "millimetre"),
        "m" => ("MTR", "metre"),
        "lx" => ("LUX", "lux"),
        _ => return None,
    })
}

/// A code is its own number: one byte for each character.
fn unit_id(code: &str) -> i32 {
    let bytes = code.bytes();
    bytes.fold(0, |number, byte| number << 8 | i32::from(byte))
}

#[cfg(test)]
mod tests {
    use super::{unece, unit_id};
    use crate::equipment::library;

    #[test]
    fn a_unit_has_the_number_that_the_standard_gives_it() {
        // Those of UNECE_to_OPCUA.csv, which the OPC Foundation publishes.
        assert_eq!(unit_id("CEL"), 4_408_652);
        assert_eq!(unit_id("P1"), 20_529);
        assert_eq!(unit_id("59"), 13_625);
    }

    #[test]
    fn every_built_in_point_has_a_unit_that_opc_ua_knows() {
        for equipment_type in library().values() {
            for sensor in &equipment_type.sensors {
                let unit = &sensor.range.unit;
                assert!(unece(unit).is_some(), "{unit}");
            }
        }
    }
}
