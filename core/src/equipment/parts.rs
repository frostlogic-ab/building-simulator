//! The parts that a body can be made of. This is the one list of them: each has
//! its paths, its sizes and the physics that it becomes.

use std::fmt;

use schemars::JsonSchema;
use serde::Deserialize;

use super::description::Part;
use crate::model::Id;
use crate::model::connection::Medium;
use crate::model::equipment::Equipment;
use crate::model::values::{Value, ValueSpec};
use crate::physics::air_network::{
    Damper, Fan, FanSize, Filter, LITRE_PER_SECOND, Part as AirPart, Resistance,
};
use crate::physics::coil::{Coil, CoilSize};
use crate::physics::heat_source::HeatSource;
use crate::physics::heater::ElectricHeater;
use crate::physics::media::WATER_DENSITY;
use crate::physics::radiator::{Radiator, RadiatorSize};
use crate::physics::valve::{BalancingValve, ControlValve, FlowCoefficient, ShutOffValve};
use crate::physics::water_network::{
    self, Exchanger, ExpansionVessel, Part as WaterPart, Pump, PumpSize, Valve, ValveKind,
    VesselSize,
};
use crate::physics::wheel::{Wheel, WheelSize};

/// Which part of which piece of equipment. It reads `ahu-1/coil`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PartId {
    pub equipment: Id,
    pub part: Id,
}

impl fmt::Display for PartId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.equipment, self.part)
    }
}

/// The physics behind a part.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum PartType {
    /// Moves air. Path: `air`. Sizes: `air-flow` in l/s, and at that flow and full
    /// speed `pressure` in Pa and `efficiency` in % from electricity to pressure.
    Fan,
    /// Path: `air`. Sizes: `air-flow` in l/s, and the `velocity` in m/s that it has
    /// in the open damper.
    Damper,
    /// Path: `air`. Sizes: `air-flow` in l/s and the `pressure-drop` in Pa at it.
    Filter,
    /// Turns between two air streams and moves heat from the warm to the cold one.
    /// Paths: `supply` and `extract`. Sizes: `air-flow` in l/s, and with that in
    /// both paths `heat-recovery` in % and `pressure-drop` in Pa.
    HeatRecoveryWheel,
    /// Heats air with water. Paths: `air` and `water`. Sizes: `power` in kW at
    /// `air-flow` in l/s, `air-in`, `water-in` and `water-out` in °C;
    /// `air-pressure-drop` in Pa and `water-pressure-drop` in kPa at those flows;
    /// `water-volume` in l and `metal-mass` in kg.
    HeatingCoil,
    /// Moves water. Path: `water`. Sizes: `water-flow` in l/s, and at that flow and
    /// full speed `pressure` in kPa and `efficiency` in % from electricity to
    /// pressure.
    Pump,
    /// Sets a water flow. Path: `water`. Size: `kvs`, the flow in m³/h through the
    /// open valve at 1 bar.
    ControlValve,
    /// Meant to be open or shut, such as a hand valve. Path: `water`. Size: `kvs`,
    /// as for `control-valve`.
    ShutOffValve,
    /// Set once by hand, so that each part of a network gets its share. Path:
    /// `water`. Size: `kvs`, as for `control-valve`.
    BalancingValve,
    /// Gives the water of a circuit room to expand, and holds the pressure where it
    /// is joined. Path: `water`, from there to a place inside the vessel, which no
    /// other part meets. Sizes: `volume` in l, and above the air outside it
    /// `pre-charge` in kPa of the gas before there is any water in it, and
    /// `pressure` in kPa when all water has 20 °C.
    ExpansionVessel,
    /// Heating water from outside the building. Path: `water`, from the return to
    /// the supply. Sizes: `temperature` in °C of the supply, and `pressure` in kPa
    /// between supply and return.
    HeatSource,
    /// Gives heat from water to the room that the equipment stands in. Path: `water`.
    /// Sizes: `power` in kW at `water-in` and `water-out` in a room at `room`, all in
    /// °C; `water-pressure-drop` in kPa at the flow that follows from those;
    /// `exponent`, the power that the heat grows with when the water is warmer;
    /// `radiation`, the share of the heat in % that leaves as radiation; and
    /// `water-content` in l/kW and `metal-content` in kg/kW, for each kW at 75/65 °C
    /// in a room at 20 °C, as catalogues give it.
    Radiator,
    /// Gives heat to the room that the equipment stands in. No paths. Size: `power`
    /// in kW when it is fully on.
    ElectricHeater,
}

/// A part as it stands in a building, before anything has moved.
pub struct Built {
    /// What each path does to the flow of the air.
    pub air: Vec<(&'static str, AirPart)>,
    /// What each path does to the flow of the water.
    pub water: Vec<(&'static str, WaterPart)>,
    pub works: Works,
}

/// What a part does that the networks of air and water do not know of.
pub enum Works {
    Nothing,
    Wheel(Wheel),
    Coil(Coil),
    Radiator(Radiator),
    Heater(ElectricHeater),
}

impl PartType {
    /// The paths that it must have.
    pub fn paths(self) -> &'static [(&'static str, Medium)] {
        match self {
            Self::Fan | Self::Damper | Self::Filter => &[("air", Medium::Air)],
            Self::HeatRecoveryWheel => &[("supply", Medium::Air), ("extract", Medium::Air)],
            Self::HeatingCoil => &[("air", Medium::Air), ("water", Medium::Water)],
            Self::Pump
            | Self::ControlValve
            | Self::ShutOffValve
            | Self::BalancingValve
            | Self::ExpansionVessel
            | Self::HeatSource
            | Self::Radiator => &[("water", Medium::Water)],
            Self::ElectricHeater => &[],
        }
    }

    /// The sizes that it must have.
    pub fn sizes(self) -> Vec<ValueSpec> {
        let air_flow = || ValueSpec::number("air-flow", "l/s", 1.0, 100_000.0);
        let pressure_drop = |id| ValueSpec::number(id, "Pa", 0.1, 5000.0);
        let celsius = |id| ValueSpec::number(id, "°C", -50.0, 200.0);
        match self {
            Self::Fan => vec![
                air_flow(),
                ValueSpec::number("pressure", "Pa", 1.0, 10_000.0),
                ValueSpec::number("efficiency", "%", 1.0, 100.0),
            ],
            Self::Damper => vec![air_flow(), ValueSpec::number("velocity", "m/s", 0.1, 30.0)],
            Self::Filter => vec![air_flow(), pressure_drop("pressure-drop")],
            Self::HeatRecoveryWheel => vec![
                air_flow(),
                ValueSpec::number("heat-recovery", "%", 0.0, 95.0),
                pressure_drop("pressure-drop"),
            ],
            Self::HeatingCoil => vec![
                ValueSpec::number("power", "kW", 0.01, 10_000.0),
                air_flow(),
                celsius("air-in"),
                celsius("water-in"),
                celsius("water-out"),
                pressure_drop("air-pressure-drop"),
                ValueSpec::number("water-pressure-drop", "kPa", 0.01, 1000.0),
                ValueSpec::number("water-volume", "l", 0.01, 10_000.0),
                ValueSpec::number("metal-mass", "kg", 0.01, 100_000.0),
            ],
            Self::Pump => vec![
                ValueSpec::number("water-flow", "l/s", 0.001, 10_000.0),
                ValueSpec::number("pressure", "kPa", 0.1, 5000.0),
                ValueSpec::number("efficiency", "%", 1.0, 100.0),
            ],
            Self::ControlValve | Self::ShutOffValve | Self::BalancingValve => {
                vec![ValueSpec::number("kvs", "m³/h", 0.01, 10_000.0)]
            }
            Self::ExpansionVessel => vec![
                ValueSpec::number("volume", "l", 0.1, 100_000.0),
                ValueSpec::number("pre-charge", "kPa", 0.0, 2000.0),
                ValueSpec::number("pressure", "kPa", 0.0, 2000.0),
            ],
            Self::HeatSource => vec![
                celsius("temperature"),
                ValueSpec::number("pressure", "kPa", 0.1, 1000.0),
            ],
            Self::Radiator => vec![
                ValueSpec::number("power", "kW", 0.01, 1000.0),
                celsius("water-in"),
                celsius("water-out"),
                celsius("room"),
                ValueSpec::number("water-pressure-drop", "kPa", 0.01, 1000.0),
                ValueSpec::number("exponent", "1", 1.0, 2.0),
                ValueSpec::number("radiation", "%", 0.0, 100.0),
                ValueSpec::number("water-content", "l/kW", 0.01, 100.0),
                ValueSpec::number("metal-content", "kg/kW", 0.01, 1000.0),
            ],
            Self::ElectricHeater => vec![ValueSpec::number("power", "kW", 0.01, 1000.0)],
        }
    }

    /// Whether it only works inside a room.
    pub fn needs_room(self) -> bool {
        matches!(self, Self::Radiator | Self::ElectricHeater)
    }

    /// Whether it has a speed, a position or a power that something must set.
    pub fn is_moved(self) -> bool {
        match self {
            Self::Fan
            | Self::Damper
            | Self::HeatRecoveryWheel
            | Self::Pump
            | Self::ControlValve
            | Self::ShutOffValve
            | Self::BalancingValve
            | Self::ElectricHeater => true,
            Self::Filter
            | Self::HeatingCoil
            | Self::ExpansionVessel
            | Self::HeatSource
            | Self::Radiator => false,
        }
    }

    /// Whether its paths end inside it, where no other part needs to go on.
    pub fn is_dead_end(self) -> bool {
        self == Self::ExpansionVessel
    }
}

/// Makes `part` with the sizes and settings of `equipment`, which must be checked
/// against its type. It is still, and has `temperature` everywhere, in °C.
///
/// # Errors
/// Why there can be no such part, although each size is in its range.
pub fn build(part: &Part, equipment: &Equipment, temperature: f64) -> Result<Built, String> {
    let size = |id: &str| match part.sizes[id].value(equipment) {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the type is checked"),
    };
    let air_flow = || size("air-flow") * LITRE_PER_SECOND;
    let only_air = |air| Built {
        air: vec![("air", air)],
        water: vec![],
        works: Works::Nothing,
    };
    let only_water = |water| Built {
        air: vec![],
        water: vec![("water", water)],
        works: Works::Nothing,
    };
    let valve = |kind| only_water(WaterPart::Valve(Valve::new(kind)));
    Ok(match part.part_type {
        PartType::Fan => {
            let size = FanSize {
                flow: air_flow(),
                pressure: size("pressure"),
                efficiency: size("efficiency") / 100.0,
            };
            only_air(AirPart::Fan(Fan::new(size, temperature)))
        }
        PartType::Damper => {
            let cubic_metres = size("air-flow") / 1000.0;
            only_air(AirPart::Damper(Damper::new(
                cubic_metres / size("velocity"),
            )))
        }
        PartType::Filter => only_air(AirPart::Filter(Filter::new(
            air_flow(),
            size("pressure-drop"),
        ))),
        PartType::HeatRecoveryWheel => {
            let wheel = WheelSize {
                efficiency: size("heat-recovery") / 100.0,
                air_flow: air_flow(),
            };
            let wheel = Wheel::new(wheel, temperature).map_err(|error| error.to_string())?;
            let matrix = AirPart::Resistance(Resistance::new(air_flow(), size("pressure-drop")));
            Built {
                air: vec![("supply", matrix.clone()), ("extract", matrix)],
                water: vec![],
                works: Works::Wheel(wheel),
            }
        }
        PartType::HeatingCoil => {
            let coil_size = CoilSize {
                power: size("power") * 1000.0,
                air_flow: air_flow(),
                air_in: size("air-in"),
                water_in: size("water-in"),
                water_out: size("water-out"),
                water_mass: size("water-volume") / 1000.0 * WATER_DENSITY,
                metal_mass: size("metal-mass"),
            };
            let coil = Coil::new(coil_size, temperature).map_err(|error| error.to_string())?;
            let pressure_drop = size("water-pressure-drop") * 1000.0;
            let path = FlowCoefficient::at(coil_size.water_flow(), pressure_drop);
            let tubes = Exchanger::new(path, coil_size.water_mass, temperature);
            let fins = Resistance::new(air_flow(), size("air-pressure-drop"));
            Built {
                air: vec![("air", AirPart::Resistance(fins))],
                water: vec![("water", WaterPart::Exchanger(tubes))],
                works: Works::Coil(coil),
            }
        }
        PartType::Pump => {
            let size = PumpSize {
                flow: size("water-flow") * water_network::LITRE_PER_SECOND,
                pressure: size("pressure") * 1000.0,
                efficiency: size("efficiency") / 100.0,
            };
            only_water(WaterPart::Pump(Pump::new(size, temperature)))
        }
        PartType::ControlValve => valve(ValveKind::Control(ControlValve {
            open: from_kvs(size("kvs")),
        })),
        PartType::ShutOffValve => valve(ValveKind::ShutOff(ShutOffValve {
            open: from_kvs(size("kvs")),
        })),
        PartType::BalancingValve => valve(ValveKind::Balancing(BalancingValve {
            open: from_kvs(size("kvs")),
        })),
        PartType::ExpansionVessel => {
            let size = VesselSize {
                volume: size("volume") / 1000.0,
                pre_charge: size("pre-charge") * 1000.0,
                pressure: size("pressure") * 1000.0,
            };
            let vessel = ExpansionVessel::new(size).map_err(|error| error.to_string())?;
            only_water(WaterPart::ExpansionVessel(vessel))
        }
        PartType::HeatSource => {
            let source = HeatSource::new(size("temperature"), size("pressure") * 1000.0);
            only_water(WaterPart::HeatSource(source))
        }
        PartType::Radiator => {
            let radiator_size = RadiatorSize {
                power: size("power") * 1000.0,
                water_in: size("water-in"),
                water_out: size("water-out"),
                room: size("room"),
                exponent: size("exponent"),
                radiant_share: size("radiation") / 100.0,
                // From l/kW and kg/kW.
                water_content: size("water-content") / 1000.0 * WATER_DENSITY / 1000.0,
                metal_content: size("metal-content") / 1000.0,
            };
            let radiator =
                Radiator::new(radiator_size, temperature).map_err(|error| error.to_string())?;
            let pressure_drop = size("water-pressure-drop") * 1000.0;
            let path = FlowCoefficient::at(radiator_size.water_flow(), pressure_drop);
            let water = Exchanger::new(path, radiator_size.water_mass(), temperature);
            Built {
                works: Works::Radiator(radiator),
                ..only_water(WaterPart::Exchanger(water))
            }
        }
        PartType::ElectricHeater => Built {
            air: vec![],
            water: vec![],
            works: Works::Heater(ElectricHeater::new(size("power") * 1000.0)),
        },
    })
}

/// From the flow in m³/h at 1 bar.
fn from_kvs(kvs: f64) -> FlowCoefficient {
    FlowCoefficient::at(kvs * WATER_DENSITY / 3600.0, 100_000.0)
}
