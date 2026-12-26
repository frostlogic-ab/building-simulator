//! The parts that a body can be made of. This is the one list of them: each has
//! its paths, its sizes and the physics that it becomes.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::Deserialize;

use super::custom::KILOWATT_HOUR;
use super::description::{Part, Path};
use super::refrigeration::Sized;
use crate::model::Id;
use crate::model::connection::Medium;
use crate::model::equipment::Equipment;
use crate::model::moment::Owner;
use crate::model::values::{Value, ValueSpec};
use crate::physics::air_network::{
    Damper, Drive, Fan, FanSize, Filter, LITRE_PER_SECOND, Part as AirPart, Resistance,
};
use crate::physics::coil::{Coil, CoilSize};
use crate::physics::custom::{CustomPart, CustomSize};
use crate::physics::heat_source::{HeatSource, SupplyCurve};
use crate::physics::heater::ElectricHeater;
use crate::physics::media::{AIR_HEAT_CAPACITY, WATER_DENSITY, WATER_HEAT_CAPACITY};
use crate::physics::plate_exchanger::{PlateExchanger, PlateExchangerSize};
use crate::physics::radiator::{Radiator, RadiatorSize};
use crate::physics::refrigerant::{Around, CompressorSize, HeatExchangerSize, Receiver, Width};
use crate::physics::tank::{Tank, TankSize};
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

impl<'a> From<&'a PartId> for Owner<'a> {
    fn from(id: &'a PartId) -> Self {
        Self::Place(&id.equipment)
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
    /// Heating water from a district heating network, which is hotter the colder it is
    /// outdoors. Path: `water`, from the return to the supply. Sizes:
    /// `highest-temperature` in °C of the supply when it is `coldest-outdoor` in °C
    /// or colder, and `lowest-temperature` in °C when it is `mildest-outdoor` in °C
    /// or milder, with a straight line between them; and `pressure` in kPa between
    /// supply and return.
    DistrictHeating,
    /// Moves heat from one water to another through thin plates, without mixing
    /// them. Paths: `primary`, which gives the heat, and `secondary`. Sizes: `power`
    /// in kW at `primary-in`, `primary-out`, `secondary-in` and `secondary-out` in
    /// °C; `primary-pressure-drop` and `secondary-pressure-drop` in kPa at the flows
    /// that follow from those; `primary-volume` and `secondary-volume` in l of water,
    /// and `metal-mass` in kg.
    PlateHeatExchanger,
    /// Lets a sensor measure the flow, and takes a little pressure. Path: `water`.
    /// Size: `kvs`, as for `control-valve`.
    FlowMeter,
    /// Gives heat from water to the room that the equipment stands in. Path: `water`.
    /// Sizes: `power` in kW at `water-in` and `water-out` in a room at `room`, all in
    /// °C; `water-pressure-drop` in kPa at the flow that follows from those;
    /// `exponent`, the power that the heat grows with when the water is warmer;
    /// `radiation`, the share of the heat in % that leaves as radiation; and
    /// `water-content` in l/kW and `metal-content` in kg/kW, for each kW at 75/65 °C
    /// in a room at 20 °C, as catalogues give it.
    Radiator,
    /// A plate under the ceiling that heating water warms, and that gives its heat to the
    /// room mostly by radiation. Path: `water`. Sizes: `length` in m; for each metre of it
    /// `power` in W/m at `water-in` and `water-out` in a room at `room`, all in °C,
    /// `water-content` in l/m and `metal-content` in kg/m; `water-pressure-drop` in kPa at the
    /// flow that follows from those, and `exponent` and `radiation` as for `radiator`.
    CeilingPanel,
    /// Gives heat to the room that the equipment stands in. No paths. Size: `power`
    /// in kW when it is fully on.
    ElectricHeater,
    /// Raises the pressure of a refrigerant. Path: `refrigerant`. Sizes:
    /// `displacement` in m³/h, the volume that its pistons move at full speed;
    /// `clearance` in % of that, which stays behind in the cylinders; and
    /// `efficiency` in % from electricity to an ideal compression.
    Compressor,
    /// Lets liquid refrigerant into an evaporator. Path: `refrigerant`. Size: `kvs`,
    /// the flow of water in m³/h through the open valve at 1 bar.
    ExpansionValve,
    /// Cools air with a refrigerant that boils. Paths: `refrigerant` and `air`. Sizes:
    /// `power` in kW at `air-flow` in l/s, `air-in` in °C and `refrigerant-temperature`
    /// in °C where it boils; `air-pressure-drop` in Pa and `refrigerant-pressure-drop`
    /// in kPa at those flows; `refrigerant-volume` in l and `metal-mass` in kg.
    AirEvaporator,
    /// Heats air with a refrigerant that condenses. Paths and sizes as for
    /// `air-evaporator`, with the temperature at which the refrigerant condenses.
    AirCondenser,
    /// Cools water with a refrigerant that boils. Paths: `refrigerant` and `water`.
    /// Sizes: `power` in kW at `water-flow` in l/s, `water-in` in °C and
    /// `refrigerant-temperature` in °C where it boils; `water-pressure-drop` and
    /// `refrigerant-pressure-drop` in kPa at those flows; `water-volume` and
    /// `refrigerant-volume` in l, and `metal-mass` in kg.
    WaterEvaporator,
    /// Heats water with a refrigerant that condenses. Paths and sizes as for
    /// `water-evaporator`, with the temperature at which the refrigerant condenses.
    WaterCondenser,
    /// Holds the refrigerant that the rest of its circuit does not need now, and gives
    /// it on as liquid. Every circuit has one, which also says its `refrigerant`. Path:
    /// `refrigerant`. Sizes: `volume` in l and `charge` in kg, what the circuit is
    /// filled with.
    Receiver,
    /// Holds water that is mixed, so that all of it has one temperature. Paths: `water`,
    /// and `second` if another circuit passes the same water, for example to take out the
    /// heat that the first one brings. Sizes: `volume` in l; `heat-loss` in W/K through the
    /// insulation, to the room that the equipment stands in or else to 20 °C; and
    /// `water-pressure-drop` in kPa at `water-flow` in l/s, the same for each path.
    Tank,
    /// Physics of your own, which the program in the controller calculates: see
    /// `docs/new-equipment.md`. Paths: `air`, `water`, both or none. With `needs_room` it
    /// can also give heat to the room. Sizes: `power` in kW, the most electricity that it can
    /// use; `heat` in kW, the most heat that it can give to each of air, water and room, or
    /// take from them; `coldest` and `warmest` in °C, the limits for the air and the water that
    /// leave it; `storage` in kWh, the most heat that it can hold, and `stored` in kWh, what it
    /// holds when it is new. With the path `air` also `air-flow` in l/s, the most that the
    /// program can ask for, and `air-pressure` in Pa, which the part can give for that. While
    /// the program asks for no flow, the air loses that pressure at that flow. With the path
    /// `water` the same in `water-flow` in l/s and `water-pressure` in kPa.
    Custom,
}

/// A part as it stands in a building, before anything has moved.
pub struct Built {
    /// What each path does to the flow of the air.
    pub air: Vec<(&'static str, AirPart)>,
    /// What each path does to the flow of the water.
    pub water: Vec<(&'static str, WaterPart)>,
    /// What each path does to the refrigerant.
    pub refrigerant: Vec<(&'static str, Sized)>,
    pub works: Works,
}

/// What a part does that the networks of air, water and refrigerant do not know of.
pub enum Works {
    Nothing,
    Wheel(Wheel),
    Coil(Coil),
    PlateExchanger(Box<PlateExchanger>),
    /// A heat source whose temperature follows the weather.
    DistrictHeating(SupplyCurve),
    Radiator(Radiator),
    Heater(ElectricHeater),
    Tank(Tank),
    Custom(CustomPart),
    /// Between refrigerant, and air or water.
    Exchanger,
}

impl PartType {
    /// The paths that it can have. It must have those that are not
    /// [optional](Self::is_optional).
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
            | Self::DistrictHeating
            | Self::FlowMeter
            | Self::Radiator
            | Self::CeilingPanel => &[("water", Medium::Water)],
            Self::PlateHeatExchanger => &[("primary", Medium::Water), ("secondary", Medium::Water)],
            Self::ElectricHeater => &[],
            Self::Compressor | Self::ExpansionValve | Self::Receiver => {
                &[("refrigerant", Medium::Refrigerant)]
            }
            Self::AirEvaporator | Self::AirCondenser => {
                &[("refrigerant", Medium::Refrigerant), ("air", Medium::Air)]
            }
            Self::WaterEvaporator | Self::WaterCondenser => &[
                ("refrigerant", Medium::Refrigerant),
                ("water", Medium::Water),
            ],
            Self::Tank => &[("water", Medium::Water), ("second", Medium::Water)],
            Self::Custom => &[("air", Medium::Air), ("water", Medium::Water)],
        }
    }

    /// Whether it also works without this path.
    pub fn is_optional(self, path: &str) -> bool {
        match self {
            Self::Tank => path == "second",
            Self::Custom => true,
            _ => false,
        }
    }

    /// The sizes that it must have, with these paths.
    pub fn sizes(self, paths: &BTreeMap<Id, Path>) -> Vec<ValueSpec> {
        let air_flow = || ValueSpec::number("air-flow", "l/s", 1.0, 100_000.0);
        let pressure_drop = |id| ValueSpec::number(id, "Pa", 0.1, 5000.0);
        let celsius = |id| ValueSpec::number(id, "°C", -50.0, 200.0);
        let water_pressure_drop = |id| ValueSpec::number(id, "kPa", 0.01, 1000.0);
        let litres = |id| ValueSpec::number(id, "l", 0.01, 10_000.0);
        let refrigerant = || {
            [
                celsius("refrigerant-temperature"),
                ValueSpec::number("refrigerant-pressure-drop", "kPa", 0.01, 1000.0),
                ValueSpec::number("refrigerant-volume", "l", 0.01, 10_000.0),
                ValueSpec::number("metal-mass", "kg", 0.01, 100_000.0),
            ]
        };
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
                water_pressure_drop("water-pressure-drop"),
                litres("water-volume"),
                ValueSpec::number("metal-mass", "kg", 0.01, 100_000.0),
            ],
            Self::Pump => vec![
                ValueSpec::number("water-flow", "l/s", 0.001, 10_000.0),
                ValueSpec::number("pressure", "kPa", 0.1, 5000.0),
                ValueSpec::number("efficiency", "%", 1.0, 100.0),
            ],
            Self::ControlValve | Self::ShutOffValve | Self::BalancingValve | Self::FlowMeter => {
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
            Self::DistrictHeating => vec![
                celsius("highest-temperature"),
                celsius("coldest-outdoor"),
                celsius("lowest-temperature"),
                celsius("mildest-outdoor"),
                ValueSpec::number("pressure", "kPa", 0.1, 1000.0),
            ],
            Self::PlateHeatExchanger => vec![
                ValueSpec::number("power", "kW", 0.01, 10_000.0),
                celsius("primary-in"),
                celsius("primary-out"),
                celsius("secondary-in"),
                celsius("secondary-out"),
                water_pressure_drop("primary-pressure-drop"),
                water_pressure_drop("secondary-pressure-drop"),
                litres("primary-volume"),
                litres("secondary-volume"),
                ValueSpec::number("metal-mass", "kg", 0.01, 100_000.0),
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
            Self::CeilingPanel => vec![
                ValueSpec::number("length", "m", 0.1, 100.0),
                ValueSpec::number("power", "W/m", 1.0, 10_000.0),
                celsius("water-in"),
                celsius("water-out"),
                celsius("room"),
                water_pressure_drop("water-pressure-drop"),
                ValueSpec::number("exponent", "1", 1.0, 2.0),
                ValueSpec::number("radiation", "%", 0.0, 100.0),
                ValueSpec::number("water-content", "l/m", 0.01, 100.0),
                ValueSpec::number("metal-content", "kg/m", 0.01, 1000.0),
            ],
            Self::ElectricHeater => vec![ValueSpec::number("power", "kW", 0.01, 1000.0)],
            Self::Compressor => vec![
                ValueSpec::number("displacement", "m³/h", 0.01, 10_000.0),
                ValueSpec::number("clearance", "%", 0.0, 20.0),
                ValueSpec::number("efficiency", "%", 1.0, 100.0),
            ],
            Self::ExpansionValve => vec![ValueSpec::number("kvs", "m³/h", 0.0001, 100.0)],
            Self::AirEvaporator | Self::AirCondenser => [
                ValueSpec::number("power", "kW", 0.01, 10_000.0),
                air_flow(),
                celsius("air-in"),
                pressure_drop("air-pressure-drop"),
            ]
            .into_iter()
            .chain(refrigerant())
            .collect(),
            Self::WaterEvaporator | Self::WaterCondenser => [
                ValueSpec::number("power", "kW", 0.01, 10_000.0),
                ValueSpec::number("water-flow", "l/s", 0.001, 10_000.0),
                celsius("water-in"),
                ValueSpec::number("water-pressure-drop", "kPa", 0.01, 1000.0),
                ValueSpec::number("water-volume", "l", 0.01, 10_000.0),
            ]
            .into_iter()
            .chain(refrigerant())
            .collect(),
            Self::Receiver => vec![
                ValueSpec::number("volume", "l", 0.1, 100_000.0),
                ValueSpec::number("charge", "kg", 0.01, 10_000.0),
            ],
            Self::Tank => vec![
                ValueSpec::number("volume", "l", 0.1, 1_000_000.0),
                ValueSpec::number("heat-loss", "W/K", 0.0, 10_000.0),
                ValueSpec::number("water-flow", "l/s", 0.001, 10_000.0),
                water_pressure_drop("water-pressure-drop"),
            ],
            Self::Custom => {
                let mut sizes = vec![
                    ValueSpec::number("power", "kW", 0.0, 10_000.0),
                    ValueSpec::number("heat", "kW", 0.0, 10_000.0),
                    celsius("coldest"),
                    celsius("warmest"),
                    ValueSpec::number("storage", "kWh", 0.0, 1_000_000.0),
                    ValueSpec::number("stored", "kWh", 0.0, 1_000_000.0),
                ];
                if paths.contains_key("air") {
                    sizes.extend([air_flow(), pressure_drop("air-pressure")]);
                }
                if paths.contains_key("water") {
                    sizes.extend([
                        ValueSpec::number("water-flow", "l/s", 0.001, 10_000.0),
                        water_pressure_drop("water-pressure"),
                    ]);
                }
                sizes
            }
        }
    }

    /// Whether it is metal that water keeps warm, and that gives its heat to the room.
    pub fn is_warmed_by_water(self) -> bool {
        matches!(self, Self::Radiator | Self::CeilingPanel)
    }

    /// Whether it only works inside a room.
    pub fn needs_room(self) -> bool {
        self.is_warmed_by_water() || self == Self::ElectricHeater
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
            | Self::ElectricHeater
            | Self::Compressor
            | Self::ExpansionValve => true,
            Self::Filter
            | Self::HeatingCoil
            | Self::ExpansionVessel
            | Self::HeatSource
            | Self::DistrictHeating
            | Self::PlateHeatExchanger
            | Self::FlowMeter
            | Self::Radiator
            | Self::CeilingPanel
            | Self::AirEvaporator
            | Self::AirCondenser
            | Self::WaterEvaporator
            | Self::WaterCondenser
            | Self::Receiver
            | Self::Tank
            | Self::Custom => false,
        }
    }

    /// Whether its paths end inside it, where no other part needs to go on.
    pub fn is_dead_end(self) -> bool {
        self == Self::ExpansionVessel
    }
}

/// A radiator or a ceiling panel. `pressure_drop` is in kPa at the flow that follows from
/// its size.
fn warmed_by_water(
    size: RadiatorSize,
    pressure_drop: f64,
    temperature: f64,
) -> Result<Built, String> {
    let radiator = Radiator::new(size, temperature).map_err(|error| error.to_string())?;
    let path = FlowCoefficient::at(size.water_flow(), pressure_drop * 1000.0);
    let water = Exchanger::new(path, size.water_mass(), temperature);
    Ok(Built {
        air: vec![],
        water: vec![("water", WaterPart::Exchanger(water))],
        refrigerant: vec![],
        works: Works::Radiator(radiator),
    })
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
        refrigerant: vec![],
        works: Works::Nothing,
    };
    let only_water = |water| Built {
        air: vec![],
        water: vec![("water", water)],
        refrigerant: vec![],
        works: Works::Nothing,
    };
    let only_refrigerant = |refrigerant| Built {
        air: vec![],
        water: vec![],
        refrigerant: vec![("refrigerant", refrigerant)],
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
                refrigerant: vec![],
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
                refrigerant: vec![],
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
        PartType::DistrictHeating => {
            let curve = SupplyCurve {
                highest: size("highest-temperature"),
                coldest_outdoor: size("coldest-outdoor"),
                lowest: size("lowest-temperature"),
                mildest_outdoor: size("mildest-outdoor"),
            };
            curve.check().map_err(|error| error.to_string())?;
            let source = HeatSource::new(curve.lowest, size("pressure") * 1000.0);
            Built {
                works: Works::DistrictHeating(curve),
                ..only_water(WaterPart::HeatSource(source))
            }
        }
        PartType::PlateHeatExchanger => {
            let kilograms = |id: &str| size(id) / 1000.0 * WATER_DENSITY;
            let plate_size = PlateExchangerSize {
                power: size("power") * 1000.0,
                primary_in: size("primary-in"),
                primary_out: size("primary-out"),
                secondary_in: size("secondary-in"),
                secondary_out: size("secondary-out"),
                primary_water: kilograms("primary-volume"),
                secondary_water: kilograms("secondary-volume"),
                metal_mass: size("metal-mass"),
            };
            let exchanger =
                PlateExchanger::new(plate_size, temperature).map_err(|error| error.to_string())?;
            let side = |flow: f64, pressure_drop: &str, water: f64| {
                let path = FlowCoefficient::at(flow, size(pressure_drop) * 1000.0);
                WaterPart::Exchanger(Exchanger::new(path, water, temperature))
            };
            let primary = side(
                plate_size.primary_flow(),
                "primary-pressure-drop",
                plate_size.primary_water,
            );
            let secondary = side(
                plate_size.secondary_flow(),
                "secondary-pressure-drop",
                plate_size.secondary_water,
            );
            Built {
                air: vec![],
                refrigerant: vec![],
                water: vec![("primary", primary), ("secondary", secondary)],
                works: Works::PlateExchanger(Box::new(exchanger)),
            }
        }
        // As a valve that always stays open.
        PartType::FlowMeter => valve(ValveKind::ShutOff(ShutOffValve {
            open: from_kvs(size("kvs")),
        })),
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
            warmed_by_water(radiator_size, size("water-pressure-drop"), temperature)?
        }
        PartType::CeilingPanel => {
            let length = size("length");
            let panel = RadiatorSize {
                power: size("power") * length,
                water_in: size("water-in"),
                water_out: size("water-out"),
                room: size("room"),
                exponent: size("exponent"),
                radiant_share: size("radiation") / 100.0,
                water_content: 0.0,
                metal_content: 0.0,
            };
            // A data sheet gives them for each metre, and a radiator has them for each W.
            let for_each_watt = length / panel.standard_power();
            let panel = RadiatorSize {
                water_content: size("water-content") / 1000.0 * WATER_DENSITY * for_each_watt,
                metal_content: size("metal-content") * for_each_watt,
                ..panel
            };
            warmed_by_water(panel, size("water-pressure-drop"), temperature)?
        }
        PartType::Tank => {
            let tank_size = TankSize {
                water_mass: size("volume") / 1000.0 * WATER_DENSITY,
                heat_loss: size("heat-loss"),
            };
            let flow = size("water-flow") * water_network::LITRE_PER_SECOND;
            let path = FlowCoefficient::at(flow, size("water-pressure-drop") * 1000.0);
            // All of its water counts in the first circuit, which must give it room to expand.
            let mut water = vec![("water", tank_size.water_mass)];
            if part.paths.contains_key("second") {
                water.push(("second", 0.0));
            }
            let water = water.into_iter().map(|(name, mass)| {
                let water = Exchanger::new(path, mass, temperature);
                (name, WaterPart::Exchanger(water))
            });
            Built {
                air: vec![],
                water: water.collect(),
                refrigerant: vec![],
                works: Works::Tank(Tank::new(tank_size, temperature)),
            }
        }
        PartType::Custom => {
            let custom = CustomPart::new(CustomSize {
                power: size("power") * 1000.0,
                heat: size("heat") * 1000.0,
                coldest: size("coldest"),
                warmest: size("warmest"),
                storage: size("storage") * KILOWATT_HOUR,
                stored: size("stored") * KILOWATT_HOUR,
            });
            let custom = custom.map_err(|error| error.to_string())?;
            let air = part.paths.contains_key("air").then(|| {
                let drive = Drive::new(air_flow(), size("air-pressure"));
                ("air", AirPart::Drive(drive))
            });
            let water = part.paths.contains_key("water").then(|| {
                let flow = size("water-flow") * water_network::LITRE_PER_SECOND;
                let drive = Drive::new(flow, size("water-pressure") * 1000.0);
                let water = Exchanger::driven(drive, temperature);
                ("water", WaterPart::Exchanger(water))
            });
            Built {
                air: air.into_iter().collect(),
                water: water.into_iter().collect(),
                refrigerant: vec![],
                works: Works::Custom(custom),
            }
        }
        PartType::ElectricHeater => Built {
            air: vec![],
            water: vec![],
            refrigerant: vec![],
            works: Works::Heater(ElectricHeater::new(size("power") * 1000.0)),
        },
        PartType::Compressor => only_refrigerant(Sized::Compressor(CompressorSize {
            displacement: size("displacement") / 3600.0,
            clearance: size("clearance") / 100.0,
            efficiency: size("efficiency") / 100.0,
        })),
        PartType::ExpansionValve => {
            only_refrigerant(Sized::ExpansionValve(Width::from_kvs(size("kvs"))))
        }
        PartType::Receiver => {
            let receiver = Receiver {
                volume: size("volume") / 1000.0,
                charge: size("charge"),
            };
            let name = part.refrigerant.expect("the type is checked");
            only_refrigerant(Sized::Receiver(receiver, name))
        }
        PartType::AirEvaporator | PartType::AirCondenser => {
            let fins = Resistance::new(air_flow(), size("air-pressure-drop"));
            let exchanger = HeatExchangerSize {
                around: Around::Air,
                capacity_flow: air_flow() * AIR_HEAT_CAPACITY,
                entering: size("air-in"),
                water_mass: 0.0,
                ..exchanger_size(&size)
            };
            check_direction(part.part_type == PartType::AirEvaporator, &exchanger)?;
            Built {
                air: vec![("air", AirPart::Resistance(fins))],
                water: vec![],
                refrigerant: vec![("refrigerant", Sized::HeatExchanger(exchanger))],
                works: Works::Exchanger,
            }
        }
        PartType::WaterEvaporator | PartType::WaterCondenser => {
            let flow = size("water-flow") * water_network::LITRE_PER_SECOND;
            let path = FlowCoefficient::at(flow, size("water-pressure-drop") * 1000.0);
            let water_mass = size("water-volume") / 1000.0 * WATER_DENSITY;
            let exchanger = HeatExchangerSize {
                around: Around::Water,
                capacity_flow: flow * WATER_HEAT_CAPACITY,
                entering: size("water-in"),
                water_mass,
                ..exchanger_size(&size)
            };
            check_direction(part.part_type == PartType::WaterEvaporator, &exchanger)?;
            let tubes = Exchanger::new(path, water_mass, temperature);
            Built {
                air: vec![],
                water: vec![("water", WaterPart::Exchanger(tubes))],
                refrigerant: vec![("refrigerant", Sized::HeatExchanger(exchanger))],
                works: Works::Exchanger,
            }
        }
    })
}

/// What an evaporator or a condenser has on the side of the refrigerant. The rest is for
/// the caller to fill in.
fn exchanger_size(size: &impl Fn(&str) -> f64) -> HeatExchangerSize {
    HeatExchangerSize {
        around: Around::Air,
        power: size("power") * 1000.0,
        capacity_flow: 0.0,
        entering: 0.0,
        refrigerant: size("refrigerant-temperature"),
        pressure_drop: size("refrigerant-pressure-drop") * 1000.0,
        volume: size("refrigerant-volume") / 1000.0,
        metal_mass: size("metal-mass"),
        water_mass: 0.0,
    }
}

/// An evaporator cools what passes it, and a condenser warms it.
fn check_direction(is_evaporator: bool, size: &HeatExchangerSize) -> Result<(), String> {
    if is_evaporator && size.refrigerant >= size.entering {
        Err("the refrigerant must boil colder than what enters".to_owned())
    } else if !is_evaporator && size.refrigerant <= size.entering {
        Err("the refrigerant must condense warmer than what enters".to_owned())
    } else {
        Ok(())
    }
}

/// From the flow in m³/h at 1 bar.
fn from_kvs(kvs: f64) -> FlowCoefficient {
    FlowCoefficient::at(kvs * WATER_DENSITY / 3600.0, 100_000.0)
}
