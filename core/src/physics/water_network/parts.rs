//! What water flows through, and the pressure each part takes or gives.
//!
//! Flows are in kg/s and pressures in Pa. Every size must be above zero.

use super::Surroundings;
use super::open::{Outlet, WaterMain};
use super::pipe::Pipe;
use crate::clock::STEP;
use crate::model::moment::{Keep, keep};
use crate::physics::balance::{HeatReport, Side};
use crate::physics::heat_source::HeatSource;
use crate::physics::media::{WATER_HEAT_CAPACITY, Water};
use crate::physics::network::Loss;
use crate::physics::network::losses::{Drive, WATER, above_zero, share};
use crate::physics::powered::PoweredBy;
use crate::physics::valve::{
    BalancingValve, CheckValve, ControlValve, FlowCoefficient, ShutOffValve,
};

pub use crate::physics::network::losses::ImpellerSize as PumpSize;

/// Something that water flows through.
#[derive(Clone, Debug)]
pub enum Part {
    Pump(Pump),
    Pipe(Pipe),
    Valve(Valve),
    ExpansionVessel(ExpansionVessel),
    HeatSource(HeatSource),
    /// Gives heat to something else than water, or takes it, such as a coil.
    Exchanger(Exchanger),
    /// From the open air to the building: water from the street.
    WaterMain(WaterMain),
    /// From the building to the open air: water that runs out of taps.
    Outlet(Outlet),
}

impl Part {
    /// Its state for a saved moment. `None` when it has none: a valve is where its motor
    /// or a hand has moved it, which is a point, and a tap runs as long as people let it.
    pub(super) fn state(&self) -> Option<&dyn Keep> {
        match self {
            Self::Pump(it) => Some(it),
            Self::Pipe(it) => Some(it),
            Self::ExpansionVessel(it) => Some(it),
            Self::Exchanger(it) => Some(it),
            Self::Valve(_) | Self::HeatSource(_) | Self::WaterMain(_) | Self::Outlet(_) => None,
        }
    }

    pub(super) fn state_mut(&mut self) -> Option<&mut dyn Keep> {
        match self {
            Self::Pump(it) => Some(it),
            Self::Pipe(it) => Some(it),
            Self::ExpansionVessel(it) => Some(it),
            Self::Exchanger(it) => Some(it),
            Self::Valve(_) | Self::HeatSource(_) | Self::WaterMain(_) | Self::Outlet(_) => None,
        }
    }

    pub(super) fn is_shut(&self) -> bool {
        match self {
            Self::Valve(it) => it.is_shut(),
            // Water neither comes out of it nor goes in.
            Self::ExpansionVessel(_) => true,
            Self::Outlet(it) => it.is_shut(),
            Self::Pump(_)
            | Self::Pipe(_)
            | Self::HeatSource(_)
            | Self::Exchanger(_)
            | Self::WaterMain(_) => false,
        }
    }

    pub(super) fn loss(&self, flow: f64) -> Loss {
        match self {
            Self::Pump(it) => it.size.loss(&WATER, it.speed, flow),
            Self::Pipe(it) => it.loss(flow),
            Self::Valve(it) => square_loss(it.path(flow), flow),
            Self::ExpansionVessel(_) => unreachable!("it is always shut"),
            Self::HeatSource(it) => it.loss(flow),
            Self::WaterMain(it) => it.loss(flow),
            Self::Outlet(it) => it.loss(flow),
            Self::Exchanger(it) => match &it.way {
                Way::Passage(path) => square_loss(*path, flow),
                Way::Drive(drive) => drive.loss(&WATER, flow),
            },
        }
    }
}

fn square_loss(path: FlowCoefficient, flow: f64) -> Loss {
    WATER.square_loss(path.per_square_flow(), flow)
}

/// A pump with its motor. [`PumpSize`] has its curves.
///
/// All its electricity ends as heat in the water, as in a pump whose motor runs in
/// the water. That is also true for the part that becomes pressure: water that loses
/// pressure in a pipe keeps its heat, so the pipes add nothing later.
///
/// A pump that stands still lets water through.
#[derive(Clone, Debug, PartialEq)]
pub struct Pump {
    size: PumpSize,
    speed: f64,
    powered_by: PoweredBy,
    /// Of the pump and of the water that leaves it, in °C.
    temperature: f64,
    pub(super) surroundings: Surroundings,
    /// The heat that came with new metal since the last step, in J.
    brought: f64,
    last: PumpHeat,
}

/// What passed through a pump in the last step, in W.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PumpHeat {
    electricity: f64,
    water_in: f64,
    water_out: f64,
    lost: f64,
    brought: f64,
}

// Its speed is that of its motor, which is a point.
keep!(Pump: temperature);

impl Pump {
    /// The weight of a pump with its motor, in kg for each kg/s it is built for.
    /// Assumption: about 2.5 kg for a small one of 0.5 l/s.
    const WEIGHT: f64 = 5.0;
    /// Of cast iron, in J/(kg·K).
    const IRON: f64 = 460.0;
    /// How much warmer than its surroundings it gets without any water that passes,
    /// if it used as much electricity as at the flow it is built for, in K.
    /// Assumption. Against a shut network it uses half.
    const WARMEST: f64 = 60.0;

    /// A pump that stands still.
    ///
    /// # Panics
    /// If a size is not above zero, or the efficiency is above 1.
    pub fn new(size: PumpSize, temperature: f64) -> Self {
        size.check();
        Self {
            size,
            speed: 0.0,
            powered_by: PoweredBy::default(),
            temperature,
            surroundings: Surroundings::default(),
            brought: 0.0,
            last: PumpHeat::default(),
        }
    }

    pub fn size(&self) -> PumpSize {
        self.size
    }

    /// Takes the place of `old`, and continues with its speed and temperature.
    ///
    /// New metal brings heat, or takes it away. The next report counts that as
    /// heat from outside the building.
    pub fn replace(&mut self, old: &Self) {
        self.speed = old.speed;
        self.temperature = old.temperature;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// As a share of full speed.
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// # Panics
    /// If `speed` is not from 0 to 1.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = share(speed);
    }

    /// Without power it runs down by itself. It still moves water then, but uses no
    /// electricity, as a [fan](crate::physics::air_network::Fan::set_powered_by).
    pub fn set_powered_by(&mut self, powered_by: PoweredBy) {
        self.powered_by = powered_by;
    }

    /// The electricity that it used in the last step, in W.
    pub fn electricity(&self) -> f64 {
        self.last.electricity
    }

    /// Of the pump and of the water that leaves it, in °C.
    pub fn temperature(&self) -> f64 {
        self.temperature
    }

    /// The electricity it uses at `flow`, in W.
    pub fn power(&self, flow: f64) -> f64 {
        if self.powered_by.is_on() {
            self.size.power(&WATER, self.speed, flow)
        } else {
            0.0
        }
    }

    /// The heat that it gave to its surroundings in the last step, in W.
    pub fn heat_lost(&self) -> f64 {
        self.last.lost
    }

    /// Moves its temperature for one step, and returns that of the water behind it.
    /// `water_in` is the temperature of the water in front of it, both in °C.
    pub(super) fn step(&mut self, flow: f64, water_in: f64) -> f64 {
        let electricity = self.power(flow);
        let water = flow.abs() * WATER_HEAT_CAPACITY;
        let metal = self.heat_capacity() / STEP.as_secs_f64();
        let to_surroundings = self.size.power(&WATER, 1.0, self.size.flow) / Self::WARMEST;
        let around = self.surroundings.temperature;
        let heat =
            metal * self.temperature + electricity + to_surroundings * around + water * water_in;
        self.temperature = heat / (metal + to_surroundings + water);
        self.last = PumpHeat {
            electricity,
            water_in: water * water_in,
            water_out: water * self.temperature,
            lost: to_surroundings * (self.temperature - around),
            brought: self.brought / STEP.as_secs_f64(),
        };
        self.brought = 0.0;
        self.temperature
    }

    pub fn heat_report(&self, name: impl Into<String>) -> HeatReport {
        HeatReport::new(name, self.stored())
            .electricity_in(self.powered_by.side(), self.last.electricity)
            .heat_in(Side::Outside, self.last.brought)
            .heat_in(Side::Part, self.last.water_in)
            .heat_out(Side::Part, self.last.water_out)
            .heat_out(self.surroundings.side, self.last.lost)
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        self.heat_capacity() * self.temperature
    }

    /// J/K
    fn heat_capacity(&self) -> f64 {
        Self::WEIGHT * self.size.flow * Self::IRON
    }
}

/// A valve of any kind, with its opening.
///
/// The opening is where the valve really is. The actuator that moves it, with its
/// travel time, is a point: see [`crate::points::Actuator`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Valve {
    kind: ValveKind,
    opening: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValveKind {
    Control(ControlValve),
    /// A hand valve, or any other that is meant to be open or shut.
    ShutOff(ShutOffValve),
    Balancing(BalancingValve),
    /// Lets water through in one direction only.
    Check(CheckValve),
}

impl Valve {
    /// Below this opening it is shut, and nothing leaks.
    const SHUT: f64 = 1e-6;

    /// An open valve.
    pub fn new(kind: ValveKind) -> Self {
        Self { kind, opening: 1.0 }
    }

    /// From 0, shut, to 1, open.
    pub fn opening(&self) -> f64 {
        self.opening
    }

    /// # Panics
    /// If `opening` is not from 0 to 1.
    pub fn set_opening(&mut self, opening: f64) {
        self.opening = share(opening);
    }

    fn is_shut(&self) -> bool {
        self.opening < Self::SHUT
    }

    fn path(&self, flow: f64) -> FlowCoefficient {
        match &self.kind {
            ValveKind::Control(it) => it.at(self.opening),
            ValveKind::ShutOff(it) => it.at(self.opening),
            ValveKind::Balancing(it) => it.at(self.opening),
            ValveKind::Check(it) => it.at(flow),
        }
    }
}

/// A vessel with gas behind a membrane, which gives the water of a circuit room to
/// expand. It decides the pressure in the place where it is joined.
///
/// The water that goes in and out is so little, some litres in an hour, that its
/// flow and its heat are left out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpansionVessel {
    size: VesselSize,
    /// Pa above the air outside it.
    pressure: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VesselSize {
    /// m³.
    pub volume: f64,
    /// Of the gas before there is any water in the vessel, in Pa above the air
    /// outside it.
    pub pre_charge: f64,
    /// When all water in the circuit has 20 °C, in Pa above the air outside it.
    pub pressure: f64,
}

/// The gas is pressed together less than the circuit needs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleVessel;

impl std::fmt::Display for ImpossibleVessel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the pressure of the circuit must be at least that of the gas before filling")
    }
}

impl std::error::Error for ImpossibleVessel {}

keep!(ExpansionVessel: pressure);

impl ExpansionVessel {
    /// Pa.
    const ATMOSPHERE: f64 = 101_325.0;
    /// The smallest share of the vessel that the gas can be pressed to. Assumption.
    const LEAST_GAS: f64 = 0.05;

    /// # Panics
    /// If the volume is not above zero.
    pub fn new(size: VesselSize) -> Result<Self, ImpossibleVessel> {
        above_zero(size.volume);
        if size.pre_charge < 0.0 || size.pressure < size.pre_charge {
            return Err(ImpossibleVessel);
        }
        Ok(Self {
            size,
            pressure: size.pressure,
        })
    }

    /// Where it is joined, in Pa above the air outside it.
    pub fn pressure(&self) -> f64 {
        self.pressure
    }

    /// `expansion` is how much more room the water of the circuit takes than at
    /// 20 °C, in m³. The gas keeps its temperature.
    pub(super) fn take(&mut self, expansion: f64) {
        let VesselSize {
            volume,
            pre_charge,
            pressure,
        } = self.size;
        let gas = (pre_charge + Self::ATMOSPHERE) * volume;
        let filled = gas / (pressure + Self::ATMOSPHERE);
        let left = (filled - expansion).clamp(Self::LEAST_GAS * volume, volume);
        self.pressure = gas / left - Self::ATMOSPHERE;
    }
}

/// A part whose heat is calculated elsewhere, because it also depends on something
/// else than water. The network brings it water, and gets to know how warm that
/// leaves.
#[derive(Clone, Copy, Debug)]
pub struct Exchanger {
    way: Way,
    /// The water in it, in kg.
    pub(super) mass: f64,
    pub(super) entering: Water,
    /// How warm the water leaves, if that is known for this step already.
    pub(super) given: Option<f64>,
    /// How warm the water left last, in °C.
    pub(super) leaving: f64,
}

keep!(Exchanger: entering, leaving);
/// What an exchanger does to the flow.
#[derive(Clone, Copy, Debug)]
enum Way {
    Passage(FlowCoefficient),
    Drive(Drive),
}

impl Exchanger {
    /// `path` says how easily water passes, `water` is what it holds in kg, and
    /// `temperature` is that of the water in °C.
    pub fn new(path: FlowCoefficient, water: f64, temperature: f64) -> Self {
        Self::with(Way::Passage(path), water, temperature)
    }

    /// One that holds next to no water, and brings about its flow itself.
    pub fn driven(drive: Drive, temperature: f64) -> Self {
        Self::with(Way::Drive(drive), 0.0, temperature)
    }

    /// Asks for a flow in kg/s, or for none in particular. Only one that is
    /// [driven](Self::driven) follows.
    pub fn ask_flow(&mut self, flow: Option<f64>) {
        if let Way::Drive(drive) = &mut self.way {
            drive.ask(flow);
        }
    }

    fn with(way: Way, water: f64, temperature: f64) -> Self {
        Self {
            way,
            mass: water,
            entering: Water {
                flow: 0.0,
                temperature,
            },
            given: None,
            leaving: temperature,
        }
    }

    pub(super) fn replace(&mut self, old: &Self) {
        self.entering = old.entering;
        self.leaving = old.leaving;
    }
}
