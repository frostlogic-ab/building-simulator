//! Water-to-air coil, which heats or cools the air.
//!
//! Water and air pass each other in opposite directions, with the metal between
//! them. Water and metal are heavy, so the coil reacts with a delay. After the
//! valve has closed, the supply air falls in two parts:
//!
//! 1. The metal cools to near the air, with a time constant of about 10 s.
//! 2. The water that stands still in the coil gives its heat slowly, with a time
//!    constant of about 270 s for the coil in `buildings/one-room` at full air
//!    flow. It is the heat capacity of the water, divided by the conductance from
//!    still water to the air.
//!
//! With cold water it cools. It is then the same coil, with all differences the other way
//! round: see [`CoilSize::mirrored`].
//!
//! Where the metal is colder than the dew point of the air, water settles on it and runs off at
//! once. Its heat goes into the metal. The heat in the moisture of the air is not counted anywhere
//! else in the building, so it comes from outside in the heat report, as in [`super::frost`].
//!
//! Not included: ice. Below 0 °C the water goes on cooling as if it were liquid.
//! A real coil bursts there, so its protection has to act before.

use std::fmt;

use super::air_content::{WetMetal, settles, water_over_ice};
use super::balance::{HeatReport, Side};
use super::counterflow::{self, Body, Layer, Stream, efficiency};
use super::frost::CONDENSING_HEAT;
use super::media::{AIR_HEAT_CAPACITY, Air, WATER_HEAT_CAPACITY, Water};
use crate::clock::STEP;
use crate::model::moment::keep;

const LAYERS: usize = 40;

/// The coil moves in this many parts of a step. At full flow the water passes a
/// layer in a second. In whole steps, a front of hot water would be smeared on its
/// way and reach the outlet too early.
const PARTS_OF_STEP: u32 = 2;

/// J/(kg·K), copper. Assumption, as in the Modelica reference.
const METAL_HEAT_CAPACITY: f64 = 385.0;

/// At the flows it is built for, how much of the resistance to heat is between
/// water and metal. The rest is between metal and air.
const WATER_RESISTANCE_SHARE: f64 = 0.4;

/// Slower water and air take up less heat: flow to these powers.
const WATER_EXPONENT: f64 = 0.85;
const AIR_EXPONENT: f64 = 0.8;

/// Water that stands still gives heat too, by natural convection: this share of
/// what it gives at the flow it is built for. As in the Modelica reference
/// (`validation/reference/valve-step.csv`).
const STILL_WATER: f64 = 0.064;

/// What a coil is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoilSize {
    /// The heat that it gives at the flow and the temperatures below, in W.
    pub power: f64,
    /// kg/s.
    pub air_flow: f64,
    /// °C.
    pub air_in: f64,
    /// °C.
    pub water_in: f64,
    /// °C.
    pub water_out: f64,
    /// The water in it, in kg.
    pub water_mass: f64,
    /// kg.
    pub metal_mass: f64,
}

impl CoilSize {
    /// The water flow that it is built for, in kg/s.
    pub fn water_flow(&self) -> f64 {
        self.power / (WATER_HEAT_CAPACITY * (self.water_in - self.water_out))
    }

    /// The size of a coil that cools, with `power` as the heat that it takes. Everything here
    /// follows from differences between temperatures. So the coil that cools is the one that
    /// heats as much where each temperature is as far on the other side of 0 °C.
    #[must_use]
    pub fn mirrored(self) -> Self {
        Self {
            air_in: -self.air_in,
            water_in: -self.water_in,
            water_out: -self.water_out,
            ..self
        }
    }
}

/// No coil can give that power at those flows and temperatures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleCoil;

impl fmt::Display for ImpossibleCoil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no coil can give that power at those flows and temperatures")
    }
}

impl std::error::Error for ImpossibleCoil {}

/// A coil with its temperatures.
#[derive(Clone, Debug)]
pub struct Coil {
    body: CoilBody,
    /// From where the water enters to where it leaves. The first store is the
    /// water, the second the metal.
    layers: [Layer; LAYERS],
    /// The heat that came with new water and metal since the last step, in J.
    brought: f64,
    /// All water from the air that has settled on it and run off so far, in kg.
    drained: f64,
    last: Flows,
}

/// What the size decides.
#[derive(Clone, Copy, Debug)]
struct CoilBody {
    water_flow: f64,
    air_flow: f64,
    /// Between water, metal and air at those flows, in W/K for one layer.
    water_conductance: f64,
    air_conductance: f64,
    /// J/K for one layer.
    water_capacity: f64,
    metal_capacity: f64,
}

/// The last step.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    air_in: Air,
    air_out: Air,
    water_in: Water,
    water_out: Water,
    /// W on average.
    brought: f64,
    /// The water from the air that settled, in kg/s.
    settling: f64,
}

keep!(Coil: layers);

impl Coil {
    /// A coil that has `temperature` everywhere, in °C.
    pub fn new(size: CoilSize, temperature: f64) -> Result<Self, ImpossibleCoil> {
        Ok(Self {
            body: CoilBody::sized(size)?,
            layers: [Layer {
                first: temperature,
                second: temperature,
            }; LAYERS],
            brought: 0.0,
            drained: 0.0,
            last: Flows::default(),
        })
    }

    /// Replaces it by a coil of another size that has the same temperatures. If
    /// that is impossible, nothing changes.
    pub fn resize(&mut self, size: CoilSize) -> Result<(), ImpossibleCoil> {
        let mut coil = Self::new(size, 0.0)?;
        coil.replace(self);
        *self = coil;
        Ok(())
    }

    /// Takes the place of `old`, and continues with its temperatures.
    ///
    /// New water and metal bring heat, or take it away. The next report counts
    /// that as heat from outside the building.
    pub fn replace(&mut self, old: &Self) {
        self.layers = old.layers;
        self.last = old.last;
        self.drained = old.drained;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// Moves one step. Returns the air and the water that leave.
    pub fn step(&mut self, air: Air, water: Water) -> (Air, Water) {
        let (air_out, water_out) = self.body.step(&mut self.layers, air, water);
        self.last = Flows {
            air_in: air,
            air_out,
            water_in: water,
            water_out,
            brought: self.brought / STEP.as_secs_f64(),
            settling: 0.0,
        };
        self.brought = 0.0;
        (air_out, water_out)
    }

    /// Lets water settle from the air that has just passed in [`Self::step`]. `water` is what each
    /// kg of it carried when it came, and the result is what it carries when it leaves.
    pub fn dry(&mut self, mut water: f64) -> f64 {
        let air = self.last.air_in;
        let coldest = self.layers.iter().map(|it| it.second);
        let coldest = coldest.fold(f64::INFINITY, f64::min);
        if air.flow <= 0.0 || water <= water_over_ice(coldest) {
            return water;
        }
        let seconds = STEP.as_secs_f64();
        let share = self.body.air_efficiency(air);
        // The air enters where the water leaves.
        for layer in self.layers.iter_mut().rev() {
            let metal = WetMetal {
                temperature: layer.second,
                heat_capacity: self.body.metal_capacity,
                water: 0.0,
            };
            let settling = settles(metal, air.flow, water, share, seconds);
            water -= settling / air.flow;
            layer.second += settling * CONDENSING_HEAT * seconds / self.body.metal_capacity;
            self.last.settling += settling;
        }
        self.drained += self.last.settling * seconds;
        water
    }

    /// All water from the air that has settled on it and run off so far, in kg.
    pub fn drained(&self) -> f64 {
        self.drained
    }

    /// For a saved moment.
    pub fn set_drained(&mut self, kilograms: f64) {
        self.drained = kilograms;
    }

    /// Air and water come from other parts and go to other parts.
    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.last.air_in.heat())
            .heat_out(Side::Part, self.last.air_out.heat())
            .heat_in(Side::Part, self.last.water_in.heat())
            .heat_out(Side::Part, self.last.water_out.heat())
            .heat_in(Side::Outside, self.last.brought)
            .heat_in(Side::Outside, self.last.settling * CONDENSING_HEAT)
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        let CoilBody {
            water_capacity,
            metal_capacity,
            ..
        } = self.body;
        let heat = |it: &Layer| it.first * water_capacity + it.second * metal_capacity;
        self.layers.iter().map(heat).sum()
    }
}

impl CoilBody {
    fn sized(size: CoilSize) -> Result<Self, ImpossibleCoil> {
        let air = Air {
            flow: size.air_flow,
            temperature: size.air_in,
        };
        let water = Water {
            flow: size.water_flow(),
            temperature: size.water_in,
        };
        let air_out = size.air_in + size.power / (size.air_flow * AIR_HEAT_CAPACITY);
        let smallest_difference = (size.water_in - air_out).min(size.water_out - size.air_in);
        let all = [
            size.power,
            size.air_flow,
            water.flow,
            smallest_difference,
            size.water_mass,
            size.metal_mass,
        ];
        if !all.iter().all(|it| *it > 0.0 && it.is_finite()) {
            return Err(ImpossibleCoil);
        }

        let layers = LAYERS as f64;
        let with = |conductance: f64| Self {
            water_flow: water.flow,
            air_flow: air.flow,
            water_conductance: conductance / WATER_RESISTANCE_SHARE / layers,
            air_conductance: conductance / (1.0 - WATER_RESISTANCE_SHARE) / layers,
            water_capacity: size.water_mass * WATER_HEAT_CAPACITY / layers,
            metal_capacity: size.metal_mass * METAL_HEAT_CAPACITY / layers,
        };
        // Search for the conductance that gives the power in the end.
        let gives_enough = |conductance: f64| {
            let massless = Self {
                water_capacity: 0.0,
                metal_capacity: 0.0,
                ..with(conductance)
            };
            let mut any = [Layer {
                first: 0.0,
                second: 0.0,
            }; LAYERS];
            let (air_out, _) = massless.step(&mut any, air, water);
            air_out.heat() - air.heat() >= size.power
        };
        let mut low = 0.0;
        // In an ideal coil this would be enough with the smallest difference
        // everywhere. The layers need a little more.
        let mut high = 20.0 * size.power / smallest_difference;
        if !gives_enough(high) {
            return Err(ImpossibleCoil);
        }
        for _ in 0..60 {
            let middle = f64::midpoint(low, high);
            if gives_enough(middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        Ok(with(high))
    }

    /// The share of the way to the temperature of the metal that the air covers in one layer.
    fn air_efficiency(&self, air: Air) -> f64 {
        let air_share = (air.flow / self.air_flow).powf(AIR_EXPONENT);
        efficiency(self.air_conductance * air_share, air.capacity_flow())
    }

    /// Returns the air and the water that leave, on average over the step.
    fn step(&self, layers: &mut [Layer; LAYERS], air: Air, water: Water) -> (Air, Water) {
        debug_assert!(air.flow >= 0.0 && water.flow >= 0.0);
        let water_share = (water.flow / self.water_flow).powf(WATER_EXPONENT);
        let body = Body {
            conductance: self.water_conductance * water_share.max(STILL_WATER),
            first_capacity: self.water_capacity,
            second_capacity: self.metal_capacity,
        };
        let water_stream = Stream {
            capacity_flow: water.capacity_flow(),
            temperature: water.temperature,
            // The first store is the water itself.
            efficiency: 1.0,
        };
        let air_stream = Stream {
            capacity_flow: air.capacity_flow(),
            temperature: air.temperature,
            efficiency: self.air_efficiency(air),
        };
        let parts = f64::from(PARTS_OF_STEP);
        let seconds = STEP.as_secs_f64() / parts;
        let (mut water_out, mut air_out) = (0.0, 0.0);
        for _ in 0..PARTS_OF_STEP {
            let (water, air) = counterflow::step(layers, seconds, body, water_stream, air_stream);
            water_out += water / parts;
            air_out += air / parts;
        }
        (
            Air {
                temperature: air_out,
                ..air
            },
            Water {
                temperature: water_out,
                ..water
            },
        )
    }
}
