//! Parts whose physics a program calculates: what the program is told and can ask
//! for, and the parts at work.
//!
//! What a part is told is what truly reaches it, and not what a sensor measures: here
//! the program is a piece of the physics, and no controller. This is the only place where
//! a program gets a true value.

use std::collections::BTreeMap;

use super::description::{EquipmentType, Part};
use super::parts::{PartId, PartType};
use crate::model::Id;
use crate::model::equipment::Equipment;
use crate::model::values::{Value, ValueSpec};
use crate::physics::custom::{Asked, CustomPart};
use crate::physics::network::BranchId;

/// J in a kWh.
pub const KILOWATT_HOUR: f64 = 3.6e6;

const POWER: &str = "power";
const AIR_HEAT: &str = "air-heat";
const AIR_FLOW: &str = "air-flow";
const AIR_TEMPERATURE: &str = "air-temperature";
const WATER_HEAT: &str = "water-heat";
const WATER_FLOW: &str = "water-flow";
const WATER_TEMPERATURE: &str = "water-temperature";
const STORED: &str = "stored";
const ROOM_HEAT: &str = "room-heat";
const ROOM_TEMPERATURE: &str = "room-temperature";

/// What a program and one of its parts have to do with each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Interface {
    pub part: Id,
    /// What the program is told, with the unit.
    pub inputs: Vec<(Id, &'static str)>,
    /// What it can ask for, with the limits.
    pub outputs: Vec<ValueSpec>,
}

/// Values of one part, by the ids of its [`Interface`].
pub type PartValues = BTreeMap<Id, f64>;

/// Every part of `equipment` that a program calculates.
pub fn interfaces(equipment: &Equipment, equipment_type: &EquipmentType) -> Vec<Interface> {
    let parts = equipment_type.body.iter();
    let custom = parts.filter(|it| it.part_type == PartType::Custom);
    let interface = |part: &Part| {
        let size = |id: &str| size_of(part, equipment, id);
        let mut inputs = Vec::new();
        let mut outputs = vec![ValueSpec::number(POWER, "kW", 0.0, size("power"))];
        let heat = |id| {
            let most = size("heat");
            ValueSpec::number(id, "kW", -most, most)
        };
        if part.paths.contains_key("air") {
            inputs.extend([(AIR_TEMPERATURE, "°C"), (AIR_FLOW, "l/s")]);
            let flow = ValueSpec::number(AIR_FLOW, "l/s", 0.0, size("air-flow"));
            outputs.extend([heat(AIR_HEAT), flow]);
        }
        if part.paths.contains_key("water") {
            inputs.extend([(WATER_TEMPERATURE, "°C"), (WATER_FLOW, "l/s")]);
            let flow = ValueSpec::number(WATER_FLOW, "l/s", 0.0, size("water-flow"));
            outputs.extend([heat(WATER_HEAT), flow]);
        }
        if equipment_type.needs_room {
            inputs.push((ROOM_TEMPERATURE, "°C"));
            outputs.push(heat(ROOM_HEAT));
        }
        if size("storage") > 0.0 {
            inputs.push((STORED, "kWh"));
        }
        Interface {
            part: part.id.clone(),
            inputs: inputs
                .into_iter()
                .map(|(it, unit)| (id(it), unit))
                .collect(),
            outputs,
        }
    };
    custom.map(interface).collect()
}

fn size_of(part: &Part, equipment: &Equipment, id: &str) -> f64 {
    match part.sizes[id].value(equipment) {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the type is checked"),
    }
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

/// A part in a building whose physics a program calculates.
pub struct CustomAtWork {
    pub id: PartId,
    pub part: CustomPart,
    /// Its ways in the networks of air and water.
    pub air: Option<BranchId>,
    pub water: Option<BranchId>,
    /// The room that it gives heat to, by its place in the list of the plant.
    pub room: Option<usize>,
}

/// The flows that a program asks for, in l/s. `None` where it has not asked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AskedFlows {
    pub air: Option<f64>,
    pub water: Option<f64>,
}

/// What reaches a part.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reaching {
    /// °C and l/s.
    pub air: Option<(f64, f64)>,
    /// °C and l/s.
    pub water: Option<(f64, f64)>,
    /// °C.
    pub room: Option<f64>,
    /// What it holds, in kWh. `None` for a part that cannot hold any heat.
    pub stored: Option<f64>,
}

impl Reaching {
    pub fn values(self) -> PartValues {
        let mut values = PartValues::new();
        let mut add = |name, value| {
            values.insert(id(name), value);
        };
        if let Some((temperature, flow)) = self.air {
            add(AIR_TEMPERATURE, temperature);
            add(AIR_FLOW, flow);
        }
        if let Some((temperature, flow)) = self.water {
            add(WATER_TEMPERATURE, temperature);
            add(WATER_FLOW, flow);
        }
        if let Some(temperature) = self.room {
            add(ROOM_TEMPERATURE, temperature);
        }
        if let Some(stored) = self.stored {
            add(STORED, stored);
        }
        values
    }
}

impl CustomAtWork {
    /// Does what the program asks for. Without `asked`, nobody asks for anything.
    pub fn ask(&mut self, asked: Option<&PartValues>) -> AskedFlows {
        let get = |id: &str| asked.and_then(|it| it.get(id)).copied();
        let watts = |id: &str| get(id).unwrap_or_default() * 1000.0;
        self.part.ask(Asked {
            power: watts(POWER),
            to_air: watts(AIR_HEAT),
            to_water: watts(WATER_HEAT),
            to_room: watts(ROOM_HEAT),
        });
        AskedFlows {
            air: get(AIR_FLOW),
            water: get(WATER_FLOW),
        }
    }
}
