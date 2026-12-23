//! The parts that air passes in the air handling unit of `buildings/one-room`.
//!
//! They are written here until equipment is described in files.

use bsim_core::model::Id;
use bsim_core::model::connection::End;
use bsim_core::physics::air_network::{
    AirNetwork, Branch, BranchId, Damper, Fan, FanSize, Filter, LITRE_PER_SECOND, Part, Resistance,
};

const UNIT: &str = "ahu-1";
/// What the unit is built for, in kg/s: 150 l/s.
pub const RATED_FLOW: f64 = 150.0 * LITRE_PER_SECOND;

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

/// A part of the unit, for example `supply-fan`.
pub fn part_id(part: &str) -> BranchId {
    BranchId::Inside {
        equipment: id(UNIT),
        part: id(part),
    }
}

/// A port of the unit, or a place between two of its parts.
pub fn place(name: &str) -> End {
    End {
        id: id(UNIT),
        port: id(name),
    }
}

/// The unit without any ducts, standing still and with open dampers.
///
/// The pressures are assumptions. Those of the fans add up to what the unit and
/// the ducts of `one-room` take at the rated flow.
pub fn air_handling_unit() -> AirNetwork {
    let damper = || Part::Damper(Damper::new(0.05));
    let filter = || Part::Filter(Filter::new(RATED_FLOW, 80.0));
    let resistance = |pressure| Part::Resistance(Resistance::new(RATED_FLOW, pressure));
    let fan = |pressure| {
        let size = FanSize {
            flow: RATED_FLOW,
            pressure,
            efficiency: 0.5,
        };
        Part::Fan(Fan::new(size, 20.0))
    };
    let parts = [
        ("outdoor-damper", "outdoor-air", "outdoor-filter", damper()),
        ("supply-filter", "outdoor-filter", "cold-wheel", filter()),
        ("supply-wheel", "cold-wheel", "coil", resistance(100.0)),
        ("coil", "coil", "supply-fan", resistance(40.0)),
        ("supply-fan", "supply-fan", "supply-air", fan(286.0)),
        ("extract-filter", "extract-air", "warm-wheel", filter()),
        (
            "extract-wheel",
            "warm-wheel",
            "extract-fan",
            resistance(100.0),
        ),
        ("extract-fan", "extract-fan", "exhaust-damper", fan(246.0)),
        ("exhaust-damper", "exhaust-damper", "exhaust-air", damper()),
    ];
    let branches = parts.map(|(name, from, to, part)| Branch {
        id: part_id(name),
        from: place(from),
        to: place(to),
        part,
    });
    AirNetwork::new(branches.into())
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
