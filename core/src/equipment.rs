//! The built-in library and the common equipment format.

use crate::model::Id;
use crate::model::connection::{Direction, Medium, Port};
use crate::model::equipment::{EquipmentType, Library};
use crate::model::values::ValueSpec;

/// The built-in equipment types, as far as the building model needs them.
///
/// They are written here until equipment types are loaded from folders.
pub fn library() -> Library {
    let power = || Port::new("power", Medium::Electricity, Direction::In).optional();
    let network = || Port::new("network", Medium::Network, Direction::Both).optional();

    let air_handling_unit = EquipmentType {
        needs_room: false,
        ports: vec![
            Port::new("outdoor-air", Medium::Air, Direction::In),
            Port::new("supply-air", Medium::Air, Direction::Out),
            Port::new("extract-air", Medium::Air, Direction::In),
            Port::new("exhaust-air", Medium::Air, Direction::Out),
            Port::new("heating-supply", Medium::Water, Direction::In),
            Port::new("heating-return", Medium::Water, Direction::Out),
            power(),
            network(),
        ],
        sizes: vec![
            ValueSpec::number("air-flow", "l/s", 50.0, 5000.0),
            ValueSpec::number("heat-recovery", "%", 0.0, 95.0),
            ValueSpec::number("coil-power", "kW", 0.5, 500.0),
            ValueSpec::number("coil-air-in", "°C", -40.0, 40.0),
            ValueSpec::number("coil-water-in", "°C", 20.0, 120.0),
            ValueSpec::number("coil-water-out", "°C", 5.0, 110.0),
            ValueSpec::number("coil-water-volume", "l", 0.1, 200.0),
            ValueSpec::number("coil-metal-mass", "kg", 0.5, 1000.0),
        ],
        settings: vec![ValueSpec::number("supply-air-setpoint", "°C", 10.0, 40.0)],
    };
    let room_unit = EquipmentType {
        needs_room: true,
        ports: vec![power(), network()],
        sizes: vec![],
        settings: vec![ValueSpec::number("setpoint", "°C", 5.0, 35.0)],
    };
    let heat_source = EquipmentType {
        needs_room: false,
        ports: vec![
            Port::new("supply", Medium::Water, Direction::Out),
            Port::new("return", Medium::Water, Direction::In),
        ],
        sizes: vec![],
        settings: vec![ValueSpec::number("supply-temperature", "°C", 20.0, 120.0)],
    };
    let shut_off_valve = EquipmentType {
        needs_room: false,
        ports: vec![
            Port::new("inlet", Medium::Water, Direction::In),
            Port::new("outlet", Medium::Water, Direction::Out),
        ],
        sizes: vec![ValueSpec::number("diameter", "mm", 6.0, 1000.0)],
        settings: vec![ValueSpec::switch("open")],
    };

    [
        ("ahu", air_handling_unit),
        ("room-unit", room_unit),
        ("heat-source", heat_source),
        ("shut-off-valve", shut_off_valve),
    ]
    .into_iter()
    .map(|(id, it)| (Id::try_from(id.to_owned()).expect("a valid id"), it))
    .collect()
}
