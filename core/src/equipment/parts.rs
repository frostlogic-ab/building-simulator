//! The parts that a body can be made of. This is the one list of them: each has
//! its paths, its sizes and the physics that it becomes.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::Deserialize;

use super::custom::KILOWATT_HOUR;
use super::description::{Part, Path};
use super::refrigeration::{Sized, absolute};
use crate::model::Id;
use crate::model::connection::Medium;
use crate::model::equipment::Equipment;
use crate::model::moment::Owner;
use crate::model::values::{Value, ValueKind, ValueSpec};
use crate::physics::air_network::{
    ClothDuct, Damper, Drive, Fan, FanSize, Filter, LITRE_PER_SECOND, Part as AirPart, Resistance,
};
use crate::physics::borehole::{BoreholeSize, Boreholes, Field, Rock};
use crate::physics::chilled_beam::{ChilledBeam, ChilledBeamSize};
use crate::physics::coil::{Coil, CoilSize};
use crate::physics::custom::{CustomPart, CustomSize};
use crate::physics::display_case::{Case, CaseSize, Front};
use crate::physics::electric_network::{Breaker, Curve, Meter, Part as ElectricPart};
use crate::physics::entrance::{Entrance, EntranceSize};
use crate::physics::goods::{GoodsKind, GoodsSize};
use crate::physics::heat_source::{HeatSource, SupplyCurve};
use crate::physics::heater::ElectricHeater;
use crate::physics::media::{AIR_HEAT_CAPACITY, WATER_DENSITY, WATER_HEAT_CAPACITY};
use crate::physics::plate_exchanger::{PlateExchanger, PlateExchangerSize};
use crate::physics::radiator::{Radiator, RadiatorSize};
use crate::physics::refrigerant::{
    Around, CompressorSize, HeatExchangerSize, Pipe, Receiver, SafetyValve, Width,
};
use crate::physics::tank::{LayeredTank, LayeredTankSize, Tank, TankSize};
use crate::physics::tap::{TapUse, Taps};
use crate::physics::valve::{
    BalancingValve, CheckValve, ControlValve, FlowCoefficient, ShutOffValve,
};
use crate::physics::water_network::{
    self, Exchanger, ExpansionVessel, Outlet, Part as WaterPart, Pump, PumpSize, Valve, ValveKind,
    VesselSize, WaterMain,
};
use crate::physics::wheel::{Wheel, WheelSize};

/// The paths of a tank with layers.
pub const UP: &str = "up";
pub const DOWN: &str = "down";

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
    /// A duct of cloth that hangs in the room and lets the air out along its whole length. Path:
    /// `air`, from where it begins to the place `room`. Sizes: `length` in m and `diameter` in mm;
    /// and the `pressure` in Pa inside it that presses `air-flow` in l/s out through the cloth.
    ClothDuct,
    /// Doors to the outdoors that open by themselves for everyone who passes, and let outdoor air
    /// in by wind and temperature. The people in the room use them, with those in all rooms that
    /// are open to it. No paths. Sizes: `width` and `height` in m of the opening; `uses` in 1/h,
    /// how often each of those people passes, for each hour that they are there; and `time` in s,
    /// how long the doors are open for each of them. An actuator can hold them open.
    EntranceDoors,
    /// The nozzle over the `entrance-doors` in the same equipment that blows air down across them.
    /// A fan must bring the air. Path: `air`, to the place `room`. Sizes: `air-flow` in l/s and
    /// `air-pressure-drop` in Pa at it; and `holds-back` in %, how much of the air through the
    /// doors it holds back with that flow. With less, it holds back as much less.
    AirCurtain,
    /// Turns between two air streams and moves heat from the warm to the cold one. Water from the
    /// warm one that settles on it goes over to the other one too.
    /// Paths: `supply` and `extract`. Sizes: `air-flow` in l/s, and with that in
    /// both paths `heat-recovery` in % and `pressure-drop` in Pa.
    HeatRecoveryWheel,
    /// Heats air with water. Paths: `air` and `water`. Sizes: `power` in kW at
    /// `air-flow` in l/s, `air-in`, `water-in` and `water-out` in °C;
    /// `air-pressure-drop` in Pa and `water-pressure-drop` in kPa at those flows;
    /// `water-volume` in l and `metal-mass` in kg.
    HeatingCoil,
    /// Cools air with water. Paths and sizes as for `heating-coil`, with water that enters
    /// colder than it leaves. Water from the air settles on it when it is colder than the dew
    /// point, and runs off.
    CoolingCoil,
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
    /// Lets water through in one direction only, from the start of its path to the end.
    /// Path: `water`. Size: `kvs`, as for `control-valve`.
    CheckValve,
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
    /// Cold water from the main in the street. Path: `water`, from a place in the street, which
    /// no other part meets, to where it comes in. Sizes: `temperature` in °C, and `pressure`
    /// in kPa above the air.
    WaterMain,
    /// Taps of one kind, for example basins, where water leaves the building. The people in
    /// the building use them: all taps whose parts have the same id share all the people. Paths:
    /// `cold`, and `hot` for taps that also have hot water, each to a place in the sink, which
    /// is in the open air. Sizes: `number` in taps, how many there are; `flow` in l/s, cold and hot
    /// together, through one open tap at `pressure` in kPa; `uses` in 1/h, how often one person
    /// uses such a tap, and the `time` in s that it then runs; and with the path `hot` also
    /// `hot-share`, how much of the flow is hot, in %. An actuator can hold the taps open.
    Tap,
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
    /// Takes heat from the air under the ceiling with cold water, and more of it when supply air
    /// comes out of its nozzles. Water from the air settles on it when it is colder than the
    /// dew point of the room, and drips from there. Paths: `water`, and `air` for the supply
    /// air, to the place `room`. Sizes: `length` in m; for each metre of it `power` in W/m at
    /// `water-in` and `water-out` in a room at `room`, all in °C, with `air-flow` in l/s per m,
    /// `water-content` in l/m and `metal-content` in kg/m; `still-share` in %, how much of the
    /// power is left without any supply air; and at those flows `water-pressure-drop` in kPa
    /// and `air-pressure-drop` in Pa.
    ChilledBeam,
    /// Gives heat to the room that the equipment stands in. No paths. Size: `power`
    /// in kW when it is fully on.
    ElectricHeater,
    /// Raises the pressure of a refrigerant. Path: `refrigerant`. Sizes:
    /// `displacement` in m³/h, the volume that its pistons move at full speed;
    /// `clearance` in % of that, which stays behind in the cylinders; and
    /// `efficiency` in % from electricity to an ideal compression.
    Compressor,
    /// Lets liquid refrigerant into an evaporator. It is also any other valve for refrigerant:
    /// one that holds the pressure in a cooler or a receiver, or one that a hand shuts. Path:
    /// `refrigerant`. Size: `kvs`, the flow of water in m³/h through the open valve at 1 bar.
    ExpansionValve,
    /// Cools air with a refrigerant that boils. Water from the air settles on it when it is
    /// cold enough, as dew or as frost. Paths: `refrigerant` and `air`. Sizes: `power` in kW
    /// of a dry coil at `air-flow` in l/s, `air-in` in °C and `refrigerant-temperature`
    /// in °C where it boils; `air-pressure-drop` in Pa and `refrigerant-pressure-drop`
    /// in kPa at those flows; `refrigerant-volume` in l and `metal-mass` in kg; and
    /// `fin-spacing` in mm, the way between two fins that frost fills from both sides.
    AirEvaporator,
    /// Melts the frost on the `air-evaporator` in the same equipment, which must have exactly
    /// one. It warms the metal of that. No paths. Size: `power` in kW when it is fully on.
    DefrostHeater,
    /// The inside of a refrigerated cabinet, with its goods and the front between them and the
    /// room. An `air-evaporator` and a `fan` in the same equipment cool it. Path: `air`, from
    /// behind the fan through the air curtain to a place inside, from where the evaporator takes
    /// it again. Equipment has at most one. An actuator can hold the doors open.
    ///
    /// Sizes: `length` and `front-height` in m, those of all doors together or of the opening
    /// without them; `front`, 1 for doors and 2 for only an air curtain; `front-heat-loss` in
    /// W/(m²·K) through doors that are shut; `air-exchange` in %, how much of the air that
    /// passes an upright front passes this one, for cold air lies still in a chest that opens at
    /// the top; `heat-loss` in W/K through all else; `air-volume` in l between the goods, and
    /// `metal-mass` in kg of the shelves; `air-flow` in l/s that the curtain is built for, and
    /// `air-pressure-drop` in Pa at that; and `frame-heating` in kW against dew on the frames of
    /// doors. For doors, `doors` in pcs, how many there are, `uses` in 1/h, how often each person
    /// in the room opens one, and `time` in s that it is then open. For the goods, `goods`, which
    /// says how warm they may be: 1 for fresh fish, 2 for minced meat and poultry, 3 for dairy
    /// and cold cuts and 4 for frozen; `goods-mass` in kg, `goods-water` in %, `goods-conductance`
    /// in W/K between them and the air, and `goods-start` in °C, how warm they are when they are
    /// put in, with all else inside.
    DisplayCase,
    /// The lighting of the `display-case` in the same equipment. No paths. Size: `power` in kW.
    CaseLighting,
    /// A blind before the `display-case` in the same equipment, which is down at 100%. It does
    /// nothing before doors. No paths and no sizes.
    NightBlind,
    /// Heats air with a refrigerant that condenses, or that only gets colder when its pressure
    /// is above the critical one. Paths and sizes as for `air-evaporator`, without
    /// `fin-spacing`, and with the temperature at which the refrigerant condenses.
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
    /// An outlet for gas at the top of the receiver in the same equipment that begins at the
    /// same place. Path: `refrigerant`, from there. No sizes.
    GasOutlet,
    /// A wide pipe inside the equipment, such as what joins several compressors, with an oil
    /// separator. Its volume keeps the pressure there from jumping. Path: `refrigerant`.
    /// Sizes: `length` in m, and `diameter` in mm inside.
    RefrigerantPipe,
    /// Lets refrigerant out of the building when the pressure is too high, by a spring that
    /// nothing can switch off. What leaves is lost. Path: `refrigerant`, to a place outdoors,
    /// which no other part meets. Sizes: `opens-at` in bar, and `kvs` as for
    /// `expansion-valve`. It is open when the pressure is 10% above that.
    SafetyValve,
    /// Holds water that is mixed, so that all of it has one temperature. Paths: `water`,
    /// and `second` if another circuit passes the same water, for example to take out the
    /// heat that the first one brings. Sizes: `volume` in l; `heat-loss` in W/K through the
    /// insulation, to the room that the equipment stands in or else to 20 °C; and
    /// `water-pressure-drop` in kPa at `water-flow` in l/s, the same for each path.
    Tank,
    /// Holds water that is cold at the bottom and warm at the top, in layers. Two circuits
    /// pass it: the path `up` enters at the bottom and leaves at the top, and `down` enters
    /// at the top and leaves at the bottom. A chiller takes the warm water with `up`, and the
    /// building the cold water with `down`. With heating water, it is the other way round.
    /// Sizes: `volume` in l and `height` in m of the water, and the others as for `tank`.
    LayeredTank,
    /// Boreholes in rock, each with a pipe down and up again. The water in it gives its heat to
    /// the rock, or takes heat from it, and the rock remembers that for years. Path: `water`.
    /// Sizes: how many there are as `boreholes`, and in how many `rows`; the `spacing` in m from
    /// one to the next; the `length` in m of each that gives heat, and how far below the
    /// ground that begins as `top` in m; the `diameter` of the hole in mm; the `resistance` in
    /// m·K/W from the water to the wall of the hole; `conductivity` in W/(m·K),
    /// `heat-capacity` in MJ/(m³·K) and `temperature` in °C of the rock before it was drilled;
    /// `water-volume` in l, in all of them; and `water-pressure-drop` in kPa at `water-flow` in
    /// l/s.
    Boreholes,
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
    /// The electricity that comes into the building, with three phases and neutral. A building
    /// has at most one. Path: `electricity`, from a place in the street, which no other part
    /// meets, to where it comes in. Size: `voltage` in V between a phase and neutral.
    ElectricitySupply,
    /// Lets electricity through while it is on, and switches itself off when the current is
    /// too high for too long. A hand must then switch it on again. Path: `electricity`. Sizes:
    /// `rating` in A, and the `curve` that says how soon it goes off: 1 is B, for lighting and
    /// sockets, 2 is C, for small motors, and 3 is D, for motors that are hard to start.
    Breaker,
    /// Measures the electricity that passes, and counts it. Path: `electricity`.
    ElectricityMeter,
    /// The lighting of the room that the equipment stands in. It uses what the settings of the
    /// room say, at the hours at which that is in use. Several in one room share it. No paths
    /// and no sizes.
    Lighting,
    /// The sockets of the room that the equipment stands in, with the computers and all else
    /// that is plugged in there. They use what the settings of the room say, as `lighting`
    /// does. Path: `electricity`, to where other equipment can be plugged in. No sizes.
    Sockets,
}

/// A part as it stands in a building, before anything has moved.
pub struct Built {
    /// What each path does to the flow of the air.
    pub air: Vec<(&'static str, AirPart)>,
    /// What each path does to the flow of the water.
    pub water: Vec<(&'static str, WaterPart)>,
    /// What each path does to the refrigerant.
    pub refrigerant: Vec<(&'static str, Sized)>,
    /// What each path does to the electricity.
    pub electricity: Vec<(&'static str, ElectricPart)>,
    pub works: Works,
}

/// What a part does that the networks of air, water and refrigerant do not know of.
pub enum Works {
    Nothing,
    Wheel(Box<Wheel>),
    Coil(Box<Coil>),
    PlateExchanger(Box<PlateExchanger>),
    /// A heat source whose temperature follows the weather.
    DistrictHeating(SupplyCurve),
    Radiator(Radiator),
    ChilledBeam(ChilledBeam),
    Heater(ElectricHeater),
    Tank(Tank),
    LayeredTank(Box<LayeredTank>),
    Boreholes(Box<Boreholes>),
    Taps(Taps),
    Custom(CustomPart),
    /// Between refrigerant, and air or water.
    Exchanger {
        /// Between two fins, in m. Only an evaporator in air has this.
        fin_spacing: Option<f64>,
    },
    Case {
        case: Box<Case>,
        /// What its air curtain is built for, in kg/s.
        air_flow: f64,
    },
    /// The lighting of a case, with its power in W.
    CaseLighting(f64),
    NightBlind,
    EntranceDoors(Entrance),
    /// The nozzle before the doors in the same equipment.
    AirCurtain {
        /// What it is built for, in kg/s.
        air_flow: f64,
        /// The share of the air that it holds back then.
        holds_back: f64,
    },
    /// It warms an evaporator, and not the room.
    DefrostHeater(ElectricHeater),
    /// Electricity from the street, with its voltage in V.
    ElectricitySupply(f64),
    Lighting,
    Sockets,
}

impl PartType {
    /// The paths that it can have. It must have those that are not
    /// [optional](Self::is_optional).
    pub fn paths(self) -> &'static [(&'static str, Medium)] {
        match self {
            Self::Fan
            | Self::Damper
            | Self::Filter
            | Self::ClothDuct
            | Self::AirCurtain
            | Self::DisplayCase => &[("air", Medium::Air)],
            Self::HeatRecoveryWheel => &[("supply", Medium::Air), ("extract", Medium::Air)],
            Self::HeatingCoil | Self::CoolingCoil | Self::ChilledBeam => {
                &[("air", Medium::Air), ("water", Medium::Water)]
            }
            Self::Pump
            | Self::ControlValve
            | Self::ShutOffValve
            | Self::BalancingValve
            | Self::CheckValve
            | Self::ExpansionVessel
            | Self::HeatSource
            | Self::DistrictHeating
            | Self::WaterMain
            | Self::FlowMeter
            | Self::Radiator
            | Self::CeilingPanel
            | Self::Boreholes => &[("water", Medium::Water)],
            Self::PlateHeatExchanger => &[("primary", Medium::Water), ("secondary", Medium::Water)],
            Self::ElectricHeater
            | Self::DefrostHeater
            | Self::EntranceDoors
            | Self::Lighting
            | Self::CaseLighting
            | Self::NightBlind => &[],
            Self::ElectricitySupply | Self::Breaker | Self::ElectricityMeter | Self::Sockets => {
                &[("electricity", Medium::Electricity)]
            }
            Self::Compressor
            | Self::ExpansionValve
            | Self::Receiver
            | Self::GasOutlet
            | Self::RefrigerantPipe
            | Self::SafetyValve => &[("refrigerant", Medium::Refrigerant)],
            Self::AirEvaporator | Self::AirCondenser => {
                &[("refrigerant", Medium::Refrigerant), ("air", Medium::Air)]
            }
            Self::WaterEvaporator | Self::WaterCondenser => &[
                ("refrigerant", Medium::Refrigerant),
                ("water", Medium::Water),
            ],
            Self::Tank => &[("water", Medium::Water), ("second", Medium::Water)],
            Self::LayeredTank => &[(UP, Medium::Water), (DOWN, Medium::Water)],
            Self::Tap => &[("cold", Medium::Water), ("hot", Medium::Water)],
            Self::Custom => &[("air", Medium::Air), ("water", Medium::Water)],
        }
    }

    /// Whether it also works without this path.
    pub fn is_optional(self, path: &str) -> bool {
        match self {
            Self::Tank => path == "second",
            Self::Tap => path == "hot",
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
            Self::ClothDuct => vec![
                ValueSpec::number("length", "m", 0.1, 200.0),
                ValueSpec::number("diameter", "mm", 50.0, 3000.0),
                air_flow(),
                ValueSpec::number("pressure", "Pa", 1.0, 5000.0),
            ],
            Self::EntranceDoors => vec![
                ValueSpec::number("width", "m", 0.1, 20.0),
                ValueSpec::number("height", "m", 0.1, 20.0),
                ValueSpec::number("uses", "1/h", 0.0, 1000.0),
                ValueSpec::number("time", "s", 0.5, 86400.0),
            ],
            Self::AirCurtain => vec![
                air_flow(),
                pressure_drop("air-pressure-drop"),
                ValueSpec::number("holds-back", "%", 0.0, 100.0),
            ],
            Self::HeatRecoveryWheel => vec![
                air_flow(),
                ValueSpec::number("heat-recovery", "%", 0.0, 95.0),
                pressure_drop("pressure-drop"),
            ],
            Self::HeatingCoil | Self::CoolingCoil => vec![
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
            Self::ControlValve
            | Self::ShutOffValve
            | Self::BalancingValve
            | Self::CheckValve
            | Self::FlowMeter => vec![ValueSpec::number("kvs", "m³/h", 0.01, 10_000.0)],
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
            Self::WaterMain => vec![
                celsius("temperature"),
                ValueSpec::number("pressure", "kPa", 0.0, 2000.0),
            ],
            Self::Tap => {
                let mut sizes = vec![
                    ValueSpec::number("number", "pcs", 0.0, 1000.0),
                    ValueSpec::number("flow", "l/s", 0.001, 100.0),
                    ValueSpec::number("pressure", "kPa", 1.0, 2000.0),
                    ValueSpec::number("uses", "1/h", 0.0, 1000.0),
                    ValueSpec::number("time", "s", 0.5, 86400.0),
                ];
                if paths.contains_key("hot") {
                    sizes.push(ValueSpec::number("hot-share", "%", 1.0, 99.0));
                }
                sizes
            }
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
            Self::ChilledBeam => vec![
                ValueSpec::number("length", "m", 0.1, 100.0),
                ValueSpec::number("power", "W/m", 1.0, 10_000.0),
                celsius("water-in"),
                celsius("water-out"),
                celsius("room"),
                ValueSpec::number("air-flow", "l/s per m", 0.1, 1000.0),
                ValueSpec::number("still-share", "%", 0.0, 100.0),
                water_pressure_drop("water-pressure-drop"),
                pressure_drop("air-pressure-drop"),
                ValueSpec::number("water-content", "l/m", 0.01, 100.0),
                ValueSpec::number("metal-content", "kg/m", 0.01, 1000.0),
            ],
            Self::ElectricHeater | Self::DefrostHeater | Self::CaseLighting => {
                vec![ValueSpec::number("power", "kW", 0.01, 1000.0)]
            }
            Self::ElectricitySupply => vec![ValueSpec::number("voltage", "V", 0.0, 300.0)],
            Self::Breaker => vec![
                ValueSpec::number("rating", "A", 0.5, 6300.0),
                choice("curve", &["B", "C", "D"]),
            ],
            Self::ElectricityMeter
            | Self::Lighting
            | Self::Sockets
            | Self::GasOutlet
            | Self::NightBlind => vec![],
            Self::DisplayCase => vec![
                ValueSpec::number("length", "m", 0.1, 100.0),
                ValueSpec::number("front-height", "m", 0.1, 5.0),
                choice("front", &["doors", "open"]),
                ValueSpec::number("front-heat-loss", "W/(m²·K)", 0.0, 20.0),
                ValueSpec::number("air-exchange", "%", 0.0, 100.0),
                ValueSpec::number("heat-loss", "W/K", 0.0, 1000.0),
                ValueSpec::number("air-volume", "l", 1.0, 1_000_000.0),
                ValueSpec::number("metal-mass", "kg", 0.0, 100_000.0),
                air_flow(),
                pressure_drop("air-pressure-drop"),
                ValueSpec::number("frame-heating", "kW", 0.0, 100.0),
                ValueSpec::number("doors", "pcs", 0.0, 1000.0),
                ValueSpec::number("uses", "1/h", 0.0, 1000.0),
                ValueSpec::number("time", "s", 0.5, 86400.0),
                choice("goods", &GOODS.map(|(name, _)| name)),
                ValueSpec::number("goods-mass", "kg", 0.1, 100_000.0),
                ValueSpec::number("goods-water", "%", 0.0, 100.0),
                ValueSpec::number("goods-conductance", "W/K", 0.1, 100_000.0),
                celsius("goods-start"),
            ],
            Self::RefrigerantPipe => Medium::Refrigerant.size_specs(),
            Self::SafetyValve => vec![
                ValueSpec::number("opens-at", "bar", 1.0, 140.0),
                ValueSpec::number("kvs", "m³/h", 0.0001, 100.0),
            ],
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
            .chain(
                (self == Self::AirEvaporator)
                    .then(|| ValueSpec::number("fin-spacing", "mm", 0.5, 100.0)),
            )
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
            Self::LayeredTank => vec![
                ValueSpec::number("volume", "l", 0.1, 1_000_000.0),
                ValueSpec::number("height", "m", 0.05, 100.0),
                ValueSpec::number("heat-loss", "W/K", 0.0, 10_000.0),
                ValueSpec::number("water-flow", "l/s", 0.001, 10_000.0),
                water_pressure_drop("water-pressure-drop"),
            ],
            Self::Boreholes => vec![
                ValueSpec::number("boreholes", "pcs", 1.0, 200.0),
                ValueSpec::number("rows", "pcs", 1.0, 20.0),
                ValueSpec::number("spacing", "m", 1.0, 100.0),
                ValueSpec::number("length", "m", 5.0, 1000.0),
                ValueSpec::number("top", "m", 0.1, 100.0),
                ValueSpec::number("diameter", "mm", 50.0, 500.0),
                ValueSpec::number("resistance", "m·K/W", 0.001, 1.0),
                ValueSpec::number("conductivity", "W/(m·K)", 0.1, 10.0),
                ValueSpec::number("heat-capacity", "MJ/(m³·K)", 0.5, 5.0),
                ValueSpec::number("temperature", "°C", -10.0, 50.0),
                ValueSpec::number("water-volume", "l", 0.1, 1_000_000.0),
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
        self.is_warmed_by_water()
            || matches!(
                self,
                Self::ChilledBeam
                    | Self::ElectricHeater
                    | Self::Lighting
                    | Self::Sockets
                    | Self::DisplayCase
                    | Self::ClothDuct
                    | Self::EntranceDoors
                    | Self::AirCurtain
            )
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
            | Self::DefrostHeater
            | Self::Compressor
            | Self::ExpansionValve
            | Self::Tap
            | Self::DisplayCase
            | Self::CaseLighting
            | Self::NightBlind
            | Self::EntranceDoors
            | Self::Breaker => true,
            Self::Filter
            | Self::ClothDuct
            | Self::AirCurtain
            | Self::HeatingCoil
            | Self::CoolingCoil
            | Self::ExpansionVessel
            | Self::CheckValve
            | Self::HeatSource
            | Self::DistrictHeating
            | Self::WaterMain
            | Self::PlateHeatExchanger
            | Self::FlowMeter
            | Self::Radiator
            | Self::CeilingPanel
            | Self::ChilledBeam
            | Self::AirEvaporator
            | Self::AirCondenser
            | Self::WaterEvaporator
            | Self::WaterCondenser
            | Self::Receiver
            | Self::GasOutlet
            | Self::RefrigerantPipe
            | Self::SafetyValve
            | Self::Tank
            | Self::LayeredTank
            | Self::Boreholes
            | Self::Custom
            | Self::ElectricitySupply
            | Self::ElectricityMeter
            | Self::Lighting
            | Self::Sockets => false,
        }
    }

    /// The end of its paths that is inside it or outside the building, where no other part
    /// needs to go on: `from` or `to`.
    pub fn dead_end(self) -> Option<&'static str> {
        match self {
            Self::ExpansionVessel | Self::Tap | Self::SafetyValve => Some("to"),
            Self::ElectricitySupply | Self::WaterMain => Some("from"),
            _ => None,
        }
    }
}

/// What a display case can hold, in the order of its size `goods`.
const GOODS: [(&str, GoodsKind); 4] = [
    ("fresh fish", GoodsKind::FreshFish),
    ("minced meat and poultry", GoodsKind::MincedMeatAndPoultry),
    ("dairy and cold cuts", GoodsKind::DairyAndColdCuts),
    ("frozen", GoodsKind::Frozen),
];

/// A size that is one of these. Its id is also its unit.
fn choice(id: &str, states: &[&str]) -> ValueSpec {
    ValueSpec {
        id: Id::try_from(id.to_owned()).expect("a valid id"),
        kind: ValueKind::Number {
            unit: id.to_owned(),
            min: 1.0,
            max: states.len() as f64,
            states: states.iter().map(|&it| it.to_owned()).collect(),
        },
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
        electricity: vec![],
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
    let only = |works| Built {
        air: vec![],
        water: vec![],
        refrigerant: vec![],
        electricity: vec![],
        works,
    };
    let only_air = |air| Built {
        air: vec![("air", air)],
        ..only(Works::Nothing)
    };
    let only_water = |water| Built {
        water: vec![("water", water)],
        ..only(Works::Nothing)
    };
    let only_refrigerant = |refrigerant| Built {
        refrigerant: vec![("refrigerant", refrigerant)],
        ..only(Works::Nothing)
    };
    let electric = |part, works| Built {
        electricity: vec![("electricity", part)],
        ..only(works)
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
        PartType::ClothDuct => only_air(AirPart::ClothDuct(ClothDuct::new(
            size("length"),
            size("diameter") / 1000.0,
            air_flow(),
            size("pressure"),
        ))),
        PartType::EntranceDoors => only(Works::EntranceDoors(Entrance::new(EntranceSize {
            width: size("width"),
            height: size("height"),
            uses_per_hour: size("uses"),
            time: size("time"),
        }))),
        PartType::AirCurtain => {
            let nozzle = Resistance::new(air_flow(), size("air-pressure-drop"));
            Built {
                air: vec![("air", AirPart::Resistance(nozzle))],
                ..only(Works::AirCurtain {
                    air_flow: air_flow(),
                    holds_back: size("holds-back") / 100.0,
                })
            }
        }
        PartType::HeatRecoveryWheel => {
            let wheel = WheelSize {
                efficiency: size("heat-recovery") / 100.0,
                air_flow: air_flow(),
            };
            let wheel = Wheel::new(wheel, temperature).map_err(|error| error.to_string())?;
            let matrix = AirPart::Resistance(Resistance::new(air_flow(), size("pressure-drop")));
            Built {
                air: vec![("supply", matrix.clone()), ("extract", matrix)],
                ..only(Works::Wheel(Box::new(wheel)))
            }
        }
        PartType::HeatingCoil | PartType::CoolingCoil => {
            let coil_size = CoilSize {
                power: size("power") * 1000.0,
                air_flow: air_flow(),
                air_in: size("air-in"),
                water_in: size("water-in"),
                water_out: size("water-out"),
                water_mass: size("water-volume") / 1000.0 * WATER_DENSITY,
                metal_mass: size("metal-mass"),
            };
            let coil_size = if part.part_type == PartType::CoolingCoil {
                coil_size.mirrored()
            } else {
                coil_size
            };
            let coil = Coil::new(coil_size, temperature).map_err(|error| error.to_string())?;
            let pressure_drop = size("water-pressure-drop") * 1000.0;
            let path = FlowCoefficient::at(coil_size.water_flow(), pressure_drop);
            let tubes = Exchanger::new(path, coil_size.water_mass, temperature);
            let fins = Resistance::new(air_flow(), size("air-pressure-drop"));
            Built {
                air: vec![("air", AirPart::Resistance(fins))],
                water: vec![("water", WaterPart::Exchanger(tubes))],
                ..only(Works::Coil(Box::new(coil)))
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
        PartType::CheckValve => valve(ValveKind::Check(CheckValve {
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
        PartType::WaterMain => only_water(WaterPart::WaterMain(WaterMain::new(
            size("temperature"),
            size("pressure") * 1000.0,
        ))),
        PartType::Tap => {
            let has_hot = part.paths.contains_key("hot");
            let hot_share = if has_hot {
                size("hot-share") / 100.0
            } else {
                0.0
            };
            let side = |path, share: f64| {
                let flow = size("flow") * share * water_network::LITRE_PER_SECOND;
                let outlet = Outlet::new(flow, size("pressure") * 1000.0);
                (path, WaterPart::Outlet(outlet))
            };
            let taps = Taps::new(TapUse {
                number: size("number") as usize,
                uses_per_hour: size("uses"),
                time: size("time"),
            });
            Built {
                water: [side("cold", 1.0 - hot_share)]
                    .into_iter()
                    .chain(has_hot.then(|| side("hot", hot_share)))
                    .collect(),
                ..only(Works::Taps(taps))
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
                water: vec![("primary", primary), ("secondary", secondary)],
                ..only(Works::PlateExchanger(Box::new(exchanger)))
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
        PartType::ChilledBeam => {
            let length = size("length");
            let air_flow = size("air-flow") * length * LITRE_PER_SECOND;
            let beam_size = ChilledBeamSize {
                power: size("power") * length,
                water_in: size("water-in"),
                water_out: size("water-out"),
                room: size("room"),
                air_flow,
                still_share: size("still-share") / 100.0,
                water_mass: size("water-content") * length / 1000.0 * WATER_DENSITY,
                metal_mass: size("metal-content") * length,
            };
            let beam =
                ChilledBeam::new(beam_size, temperature).map_err(|error| error.to_string())?;
            let pressure_drop = size("water-pressure-drop") * 1000.0;
            let path = FlowCoefficient::at(beam_size.water_flow(), pressure_drop);
            let tubes = Exchanger::new(path, beam_size.water_mass, temperature);
            let nozzles = Resistance::new(air_flow, size("air-pressure-drop"));
            Built {
                air: vec![("air", AirPart::Resistance(nozzles))],
                water: vec![("water", WaterPart::Exchanger(tubes))],
                ..only(Works::ChilledBeam(beam))
            }
        }
        PartType::Tank | PartType::LayeredTank => {
            let tank_size = TankSize {
                water_mass: size("volume") / 1000.0 * WATER_DENSITY,
                heat_loss: size("heat-loss"),
            };
            let flow = size("water-flow") * water_network::LITRE_PER_SECOND;
            let path = FlowCoefficient::at(flow, size("water-pressure-drop") * 1000.0);
            let is_layered = part.part_type == PartType::LayeredTank;
            let (first, second) = if is_layered {
                (UP, DOWN)
            } else {
                ("water", "second")
            };
            // All of its water counts in the first circuit, which must give it room to expand.
            let mut water = vec![(first, tank_size.water_mass)];
            if part.paths.contains_key(second) {
                water.push((second, 0.0));
            }
            let water = water.into_iter().map(|(name, mass)| {
                let water = Exchanger::new(path, mass, temperature);
                (name, WaterPart::Exchanger(water))
            });
            let works = if is_layered {
                let size = LayeredTankSize {
                    tank: tank_size,
                    height: size("height"),
                };
                Works::LayeredTank(Box::new(LayeredTank::new(size, temperature)))
            } else {
                Works::Tank(Tank::new(tank_size, temperature))
            };
            Built {
                water: water.collect(),
                ..only(works)
            }
        }
        PartType::Boreholes => {
            let borehole_size = BoreholeSize {
                field: Field {
                    count: size("boreholes") as usize,
                    rows: size("rows") as usize,
                    spacing: size("spacing"),
                    length: size("length"),
                    top: size("top"),
                    radius: size("diameter") / 2.0 / 1000.0,
                },
                rock: Rock {
                    conductivity: size("conductivity"),
                    heat_capacity: size("heat-capacity") * 1e6,
                    temperature: size("temperature"),
                },
                resistance: size("resistance"),
                water_mass: size("water-volume") / 1000.0 * WATER_DENSITY,
            };
            let flow = size("water-flow") * water_network::LITRE_PER_SECOND;
            let path = FlowCoefficient::at(flow, size("water-pressure-drop") * 1000.0);
            let boreholes = Boreholes::new(borehole_size);
            // The water in them is as warm as the rock, wherever the building stands.
            let pipes = Exchanger::new(
                path,
                borehole_size.water_mass,
                borehole_size.rock.temperature,
            );
            Built {
                water: vec![("water", WaterPart::Exchanger(pipes))],
                ..only(Works::Boreholes(Box::new(boreholes)))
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
                ..only(Works::Custom(custom))
            }
        }
        PartType::ElectricHeater => {
            only(Works::Heater(ElectricHeater::new(size("power") * 1000.0)))
        }
        PartType::ElectricitySupply => electric(
            ElectricPart::Joint,
            Works::ElectricitySupply(size("voltage")),
        ),
        PartType::Breaker => {
            let curve = match size("curve") {
                1.0 => Curve::B,
                2.0 => Curve::C,
                _ => Curve::D,
            };
            let breaker = Breaker::new(size("rating"), curve);
            electric(ElectricPart::Breaker(breaker), Works::Nothing)
        }
        PartType::ElectricityMeter => electric(ElectricPart::Meter(Meter::new()), Works::Nothing),
        PartType::Lighting => only(Works::Lighting),
        PartType::Sockets => electric(ElectricPart::Joint, Works::Sockets),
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
        PartType::GasOutlet => only_refrigerant(Sized::GasOutlet),
        PartType::RefrigerantPipe => {
            let pipe = Pipe::new(size("length"), size("diameter") / 1000.0);
            only_refrigerant(Sized::Pipe(pipe))
        }
        PartType::SafetyValve => {
            let open = Width::from_kvs(size("kvs"));
            let valve = SafetyValve::new(open, absolute(size("opens-at")));
            only_refrigerant(Sized::SafetyValve(valve))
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
                refrigerant: vec![("refrigerant", Sized::HeatExchanger(exchanger))],
                ..only(Works::Exchanger {
                    fin_spacing: (part.part_type == PartType::AirEvaporator)
                        .then(|| size("fin-spacing") / 1000.0),
                })
            }
        }
        PartType::DisplayCase => {
            let case = CaseSize {
                length: size("length"),
                front_height: size("front-height"),
                spills: size("air-exchange") / 100.0,
                walls: size("heat-loss"),
                glass: size("front-heat-loss"),
                air: size("air-volume") / 1000.0,
                metal: size("metal-mass"),
                lighting: 0.0,
                door_heating: size("frame-heating") * 1000.0,
                goods: GOODS[size("goods") as usize - 1].1,
                goods_size: GoodsSize {
                    mass: size("goods-mass"),
                    water: size("goods-water") / 100.0,
                    conductance: size("goods-conductance"),
                },
            };
            let front = if size("front") == 1.0 {
                Front::Doors(TapUse {
                    // It can follow from the length, and then it is not always whole.
                    number: size("doors").round().max(1.0) as usize,
                    uses_per_hour: size("uses"),
                    time: size("time"),
                })
            } else {
                Front::Open {
                    has_night_blind: true,
                }
            };
            let curtain = Resistance::new(air_flow(), size("air-pressure-drop"));
            Built {
                air: vec![("air", AirPart::Resistance(curtain))],
                ..only(Works::Case {
                    case: Box::new(Case::new(case, front, size("goods-start"))),
                    air_flow: air_flow(),
                })
            }
        }
        PartType::CaseLighting => only(Works::CaseLighting(size("power") * 1000.0)),
        PartType::NightBlind => only(Works::NightBlind),
        PartType::DefrostHeater => {
            let heater = ElectricHeater::new(size("power") * 1000.0);
            only(Works::DefrostHeater(heater))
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
                water: vec![("water", WaterPart::Exchanger(tubes))],
                refrigerant: vec![("refrigerant", Sized::HeatExchanger(exchanger))],
                ..only(Works::Exchanger { fin_spacing: None })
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
