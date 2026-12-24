//! The parts that air passes in the air handling unit of `buildings/one-room`.

use std::path::Path;

use bsim_core::equipment::{air_parts, library};
use bsim_core::model::Id;
use bsim_core::model::file::load;
use bsim_core::physics::air_network::{AirNetwork, BranchId, Part};

const UNIT: &str = "ahu-1";

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

/// The path of the air through a part of the unit, for example `supply-fan`.
pub fn part_id(part: &str) -> BranchId {
    BranchId::Inside {
        equipment: id(UNIT),
        part: id(part),
        path: id("air"),
    }
}

/// The parts of the unit without any ducts, standing still and with open dampers.
///
/// The pressures of the fans add up to what the unit and the ducts of `one-room`
/// take at the rated flow.
pub fn air_handling_unit() -> AirNetwork {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    let building = load(&folder, &library()).expect("one-room should be valid");
    air_parts(&building)
}

/// Sets both fans, as a share of full speed.
pub fn set_fans(network: &mut AirNetwork, speed: f64) {
    for name in ["supply-fan", "extract-fan"] {
        match network.part_mut(&part_id(name)) {
            Some(Part::Fan(fan)) => fan.set_speed(speed),
            other => panic!("{name} is {other:?}"),
        }
    }
}

/// Sets both dampers, from 0, closed, to 1, open.
pub fn set_dampers(network: &mut AirNetwork, position: f64) {
    for name in ["outdoor-damper", "exhaust-damper"] {
        match network.part_mut(&part_id(name)) {
            Some(Part::Damper(damper)) => damper.set_position(position),
            other => panic!("{name} is {other:?}"),
        }
    }
}
