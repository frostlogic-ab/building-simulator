use bacnet_types::enums::EngineeringUnits;

/// The number that BACnet has for a unit. `None` when it has none, or we do not know it.
pub fn engineering_units(unit: &str) -> Option<EngineeringUnits> {
    Some(match unit {
        "" | "doors" => EngineeringUnits::NO_UNITS,
        "°C" => EngineeringUnits::DEGREES_CELSIUS,
        "K" => EngineeringUnits::DEGREES_KELVIN,
        "%" => EngineeringUnits::PERCENT,
        "ppm" => EngineeringUnits::PARTS_PER_MILLION,
        "l/s" => EngineeringUnits::LITERS_PER_SECOND,
        "l/min" => EngineeringUnits::LITERS_PER_MINUTE,
        "l/h" => EngineeringUnits::LITERS_PER_HOUR,
        "m³/s" => EngineeringUnits::CUBIC_METERS_PER_SECOND,
        "m³/h" => EngineeringUnits::CUBIC_METERS_PER_HOUR,
        "l" => EngineeringUnits::LITERS,
        "m³" => EngineeringUnits::CUBIC_METERS,
        "m/s" => EngineeringUnits::METERS_PER_SECOND,
        "Pa" => EngineeringUnits::PASCALS,
        "kPa" => EngineeringUnits::KILOPASCALS,
        "bar" => EngineeringUnits::BARS,
        "W" => EngineeringUnits::WATTS,
        "kW" => EngineeringUnits::KILOWATTS,
        "MW" => EngineeringUnits::MEGAWATTS,
        "Wh" => EngineeringUnits::WATT_HOURS,
        "kWh" => EngineeringUnits::KILOWATT_HOURS,
        "MWh" => EngineeringUnits::MEGAWATT_HOURS,
        "W/m²" => EngineeringUnits::WATTS_PER_SQUARE_METER,
        "V" => EngineeringUnits::VOLTS,
        "A" => EngineeringUnits::AMPERES,
        "Hz" => EngineeringUnits::HERTZ,
        "rpm" => EngineeringUnits::REVOLUTIONS_PER_MINUTE,
        "s" => EngineeringUnits::SECONDS,
        "min" => EngineeringUnits::MINUTES,
        "h" => EngineeringUnits::HOURS,
        "mm" => EngineeringUnits::MILLIMETERS,
        "m" => EngineeringUnits::METERS,
        "lx" => EngineeringUnits::LUXES,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::engineering_units;
    use crate::equipment::library;

    #[test]
    fn every_built_in_point_has_a_unit_that_bacnet_knows() {
        let library = library();
        for equipment_type in library.values() {
            let sensors = equipment_type.sensors.iter();
            for sensor in sensors {
                let unit = &sensor.range.unit;
                assert!(engineering_units(unit).is_some(), "{unit}");
            }
        }
    }
}
