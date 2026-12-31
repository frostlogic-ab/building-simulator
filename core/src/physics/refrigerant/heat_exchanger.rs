//! Evaporator and condenser: refrigerant in tubes, with air or water around them.
//!
//! Both are the same thing. In an evaporator the refrigerant is colder than what is
//! outside, so it takes heat and boils. In a condenser it is warmer, so it gives heat
//! and becomes liquid. Which one it is follows from the pressures.
//!
//! It is cut into sections along the refrigerant. Each has its own metal, which is why
//! it responds slowly. The air or the water passes the sections in the opposite
//! direction, and follows the efficiency method in each:
//!
//! ```text
//!  refrigerant ->  [ 1 ] [ 2 ] ... [ n ]  ->
//!                 metal metal     metal
//!              <-                         <-  air or water
//! ```
//!
//! Boiling and condensing refrigerant takes heat far better than gas or liquid alone.
//! A section that has run dry therefore hardly cools. Above the critical pressure nothing
//! condenses, but near the critical temperature the refrigerant takes almost as much heat
//! for each degree, and takes it almost as well.
//!
//! Water from the air that settles on a cold coil, as dew or as frost, is not known here.
//! [`super::super::frost`] calculates it, and says how much heat it keeps out and how much
//! it brings.

use std::fmt;

use super::passage::Width;
use super::table::{Phase, Refrigerant, State};
use crate::clock::STEP;
use crate::model::moment::keep;
use crate::physics::counterflow::efficiency;
use crate::physics::media::WATER_HEAT_CAPACITY;

pub const SECTIONS: usize = 8;

/// J/(kg·K), between copper and aluminium.
const METAL_HEAT_CAPACITY: f64 = 500.0;

/// How well gas and liquid take heat at the flow it is built for, compared with
/// refrigerant that boils or condenses. Assumption, from the usual size of the heat
/// transfer coefficients: about 200, 600 and 2000 W/(m²·K).
const GAS: f64 = 0.1;
const LIQUID: f64 = 0.3;

/// Slower gas and liquid take less heat: flow to this power. The same outside.
const FLOW_EXPONENT: f64 = 0.8;

/// Above the critical pressure there is no line between liquid and gas. Each kg takes more
/// heat for a degree near the critical temperature, and the heat passes better: with the
/// heat capacity to this power, as in the usual equations for turbulent flow in tubes.
const CAPACITY_EXPONENT: f64 = 0.4;

/// The heat capacity that [`GAS`] and [`LIQUID`] are for, in J/(kg·K). Assumption.
const USUAL_CAPACITY: f64 = 2000.0;

/// From this share of the critical pressure on, gas and liquid begin to become alike.
const ALIKE_FROM: f64 = 0.9;

/// Refrigerant that stands still takes heat too: this share of the flow counts at least.
const STILL: f64 = 0.02;

/// From this share of gas on, the tubes begin to run dry.
const DRY_FROM: f64 = 0.9;

/// Below this share, there is still liquid in between.
const WET_FROM: f64 = 0.05;

/// Tubes run dry and get wet again in about this time, in s. Assumption. If they did it at
/// once, a section where that happens would jump between the two in every small step.
const DRYING_TIME: f64 = 1.0;

/// What is around the tubes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Around {
    Air,
    Water,
}

impl Around {
    /// How much of the resistance to heat is between refrigerant and metal, when all of
    /// the refrigerant boils or condenses. Assumption.
    fn refrigerant_share(self) -> f64 {
        match self {
            // Air takes heat so badly that fins have to help.
            Self::Air => 0.15,
            Self::Water => 0.5,
        }
    }
}

/// What an evaporator or a condenser is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatExchangerSize {
    pub around: Around,
    /// The heat that it moves at the flow and the temperatures below, in W.
    pub power: f64,
    /// The flow of the air or the water, in W/K.
    pub capacity_flow: f64,
    /// The temperature at which that enters, in °C.
    pub entering: f64,
    /// The temperature at which the refrigerant boils or condenses, in °C.
    pub refrigerant: f64,
    /// The pressure that the refrigerant loses on its way, as gas, in Pa.
    pub pressure_drop: f64,
    /// Of the refrigerant, in m³.
    pub volume: f64,
    /// kg.
    pub metal_mass: f64,
    /// The water around the tubes, in kg. It is as warm as the metal.
    pub water_mass: f64,
}

/// Nothing can move that heat at that flow and those temperatures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleHeatExchanger;

impl fmt::Display for ImpossibleHeatExchanger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "no heat exchanger can move that heat with that refrigerant, flow and temperatures",
        )
    }
}

impl std::error::Error for ImpossibleHeatExchanger {}

/// An evaporator or a condenser with the temperatures of its metal.
#[derive(Clone, Debug)]
pub struct HeatExchanger {
    volume: f64,
    width: Width,
    /// The flows that it is built for: in W/K outside and in kg/s inside.
    capacity_flow: f64,
    flow: f64,
    /// At those flows, for one section in W/K.
    outer_conductance: f64,
    inner_conductance: f64,
    /// Of the metal and the water of one section, in J/K.
    heat_capacity: f64,
    critical_pressure: f64,
    /// Of the refrigerant at its critical point, in m³/kg.
    critical_volume: f64,
    /// In °C, in the order of the refrigerant.
    pub(super) metal: [f64; SECTIONS],
    /// Between the metal and the refrigerant in each section now, in W/K.
    pub(super) conductances: [f64; SECTIONS],
    /// From the air or the water into each section in the present step, in W.
    pub(super) from_outside: [f64; SECTIONS],
}

/// A flow of air or water where it meets the heat exchanger.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stream {
    /// W/K.
    pub capacity_flow: f64,
    /// °C.
    pub temperature: f64,
}

keep!(HeatExchanger: metal, conductances);

impl HeatExchanger {
    /// It has `temperature` everywhere, in °C.
    ///
    /// # Errors
    /// If nothing can be built that does what `size` says.
    pub fn new(
        size: HeatExchangerSize,
        refrigerant: &Refrigerant,
        temperature: f64,
    ) -> Result<Self, ImpossibleHeatExchanger> {
        let difference = (size.entering - size.refrigerant).abs();
        let share = size.power / (size.capacity_flow * difference);
        let pressure = refrigerant.boiling_pressure(size.refrigerant);
        let (Some(pressure), true) = (pressure, share < 1.0) else {
            return Err(ImpossibleHeatExchanger);
        };
        // All sections together cover `share` of the way to the temperature of the
        // refrigerant, so this is what each has to cover.
        let section = 1.0 - (1.0 - share).powf(1.0 / SECTIONS as f64);
        let inner_share = size.around.refrigerant_share();
        let outer = section / (1.0 - inner_share);
        if !(section > 0.0 && outer < 1.0) {
            return Err(ImpossibleHeatExchanger);
        }
        let critical = refrigerant.critical().pressure;
        let near = refrigerant.saturation(pressure);
        let flow = size.power / (near.gas_enthalpy - near.liquid_enthalpy);
        let water = size.water_mass * WATER_HEAT_CAPACITY;
        let heat_capacity = size.metal_mass * METAL_HEAT_CAPACITY + water;
        Ok(Self {
            volume: size.volume,
            width: Width::at(flow, 1.0 / near.gas_volume, size.pressure_drop),
            capacity_flow: size.capacity_flow,
            flow,
            outer_conductance: -size.capacity_flow * (-outer).ln_1p(),
            inner_conductance: size.capacity_flow * section / inner_share,
            heat_capacity: heat_capacity / SECTIONS as f64,
            critical_pressure: critical,
            critical_volume: refrigerant.saturation(critical).gas_volume,
            metal: [temperature; SECTIONS],
            conductances: [0.0; SECTIONS],
            from_outside: [0.0; SECTIONS],
        })
    }

    /// Lets air or water pass for one step, and returns the temperature at which it
    /// leaves. The metal gets the heat while the refrigerant moves.
    pub fn pass(&mut self, stream: Stream) -> f64 {
        self.pass_covered(stream, &[0.0; SECTIONS])
    }

    /// The same when something covers the metal, such as frost. `covers` is the resistance
    /// of that to heat in each section, in K/W.
    pub fn pass_covered(&mut self, stream: Stream, covers: &[f64; SECTIONS]) -> f64 {
        let Stream {
            capacity_flow,
            mut temperature,
        } = stream;
        if capacity_flow <= 0.0 {
            self.from_outside = [0.0; SECTIONS];
            return temperature;
        }
        let clean = self.clean_conductance(capacity_flow);
        let most = self.heat_capacity / STEP.as_secs_f64();
        // The metal keeps the temperature that it has now for the whole step. A flow far
        // above what it is built for must still not take it past its own temperature.
        let through = |cover: f64| {
            let conductance = clean / (1.0 + clean * cover);
            (capacity_flow * efficiency(conductance, capacity_flow)).min(most)
        };
        let uncovered = through(0.0);
        let sections = self.metal.iter().zip(&mut self.from_outside).zip(covers);
        for ((metal, heat), cover) in sections.rev() {
            let conductance = if *cover > 0.0 {
                through(*cover)
            } else {
                uncovered
            };
            *heat = conductance * (temperature - metal);
            temperature -= *heat / capacity_flow;
        }
        temperature
    }

    /// Between the air or the water and the metal of one section without a cover, in W/K,
    /// when so much flows, in W/K.
    pub fn clean_conductance(&self, capacity_flow: f64) -> f64 {
        self.outer_conductance * (capacity_flow / self.capacity_flow).powf(FLOW_EXPONENT)
    }

    /// The same for all sections together, at the flow that it is built for.
    pub fn built_conductance(&self) -> f64 {
        self.outer_conductance * SECTIONS as f64
    }

    /// Of the metal of each section, in °C, in the order of the refrigerant. The air or the
    /// water passes them from the last to the first.
    pub fn metal(&self) -> &[f64; SECTIONS] {
        &self.metal
    }

    /// What passed gives this heat to each section in the present step, in W.
    pub fn heat_from_outside(&self) -> &[f64; SECTIONS] {
        &self.from_outside
    }

    /// The share of the way to another conductance that the metal comes in `seconds`.
    pub(super) fn dried_in(seconds: f64) -> f64 {
        -(-seconds / DRYING_TIME).exp_m1()
    }

    /// Between the metal and the refrigerant in `section`, in W/K, when `flow` kg/s of the
    /// state `state` pass. `dried` is [`Self::dried_in`] the time from now.
    pub(super) fn conductance(&self, section: usize, state: &State, flow: f64, dried: f64) -> f64 {
        let now = self.conductances[section];
        let way = self.steady_conductance(state, flow) - now;
        now + way * dried
    }

    fn steady_conductance(&self, state: &State, flow: f64) -> f64 {
        let slow = (flow.abs() / self.flow).max(STILL).powf(FLOW_EXPONENT);
        let (gas, liquid) = ((GAS * slow).min(1.0), (LIQUID * slow).min(1.0));
        let share = match state.phase {
            Phase::Mixture if state.gas_share > DRY_FROM => {
                let dry = (state.gas_share - DRY_FROM) / (1.0 - DRY_FROM);
                1.0 + dry * (gas - 1.0)
            }
            Phase::Mixture if state.gas_share < WET_FROM => {
                liquid + state.gas_share / WET_FROM * (1.0 - liquid)
            }
            Phase::Mixture => 1.0,
            _ => self.of_one_phase(state, gas, liquid),
        };
        self.inner_conductance * share
    }

    /// For refrigerant that is all gas or all liquid, or above the critical pressure.
    /// `gas` and `liquid` are the shares far below that pressure.
    fn of_one_phase(&self, state: &State, gas: f64, liquid: f64) -> f64 {
        let below = if state.gas_share > 0.5 { gas } else { liquid };
        let alike = (state.pressure / self.critical_pressure - ALIKE_FROM) / (1.0 - ALIKE_FROM);
        let alike = alike.clamp(0.0, 1.0);
        if alike == 0.0 {
            return below;
        }
        // Half way between the two at the critical density.
        let is_dense = self.critical_volume / (self.critical_volume + state.volume);
        let blend = gas + is_dense * (liquid - gas);
        // Never warmer with less heat, and hardly at the critical point itself.
        let warms = state
            .slopes
            .temperature_with_enthalpy
            .max(f64::MIN_POSITIVE);
        let better = (warms * USUAL_CAPACITY).powf(-CAPACITY_EXPONENT).max(1.0);
        below + alike * ((blend * better).min(1.0) - below)
    }

    /// Of one section, in m³.
    pub(super) fn section_volume(&self) -> f64 {
        self.volume / SECTIONS as f64
    }

    /// Between two sections, and between the first or the last one and what is there.
    pub(super) fn opening(&self) -> Width {
        Width(self.width.0 * ((SECTIONS + 1) as f64).sqrt())
    }

    /// Of the metal and the water of one section, in J/K.
    pub fn heat_capacity(&self) -> f64 {
        self.heat_capacity
    }

    /// Counted from 0 °C, in J.
    pub(super) fn stored(&self) -> f64 {
        self.metal.iter().sum::<f64>() * self.heat_capacity
    }
}
