//! Plate heat exchanger: heat passes from one water to another without mixing them.
//!
//! The two waters flow in opposite directions on each side of thin steel plates. The
//! water on both sides and the metal between them are heavy, so what leaves changes
//! with a delay. Without any flow, the two waters slowly reach the same temperature.
//!
//! Each layer has three stores of heat, and [`counterflow`] solves two. The metal
//! touches only the two waters in its own layer, so its new temperature follows from
//! theirs. Put into their equations, it becomes a direct way between them, and a
//! little more mass on each side:
//!
//! ```text
//!  primary    ->  [ water ] [ water ] [ water ]  ->
//!                 [ metal ] [ metal ] [ metal ]
//!             <-  [ water ] [ water ] [ water ]  <-  secondary
//! ```
//!
//! Not included: heat lost to the room, which insulation keeps small, and dirt on
//! the plates.

use std::fmt;

use super::balance::{HeatReport, Side};
use super::counterflow::{self, Body, Layer, Stream};
use super::media::{WATER_HEAT_CAPACITY, Water};
use crate::clock::STEP;
use crate::model::moment::{keep, stored};

const LAYERS: usize = 40;

/// It moves in this many parts of a step, as the coil does.
const PARTS_OF_STEP: u32 = 2;

/// J/(kg·K), stainless steel.
const METAL_HEAT_CAPACITY: f64 = 500.0;

/// Slower water gives and takes less heat: flow to this power. Assumption: between
/// plates it is commonly from 0.6 to 0.8.
const EXPONENT: f64 = 0.7;

/// Water that stands still between the plates conducts heat too: this share of what
/// passes at the flow it is built for. Assumption: the water is about 2 mm thick.
const STILL_WATER: f64 = 0.05;

/// What a plate heat exchanger is built for. The primary water gives heat to the
/// secondary water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlateExchangerSize {
    /// The heat that passes at the temperatures below, in W.
    pub power: f64,
    /// All in °C.
    pub primary_in: f64,
    pub primary_out: f64,
    pub secondary_in: f64,
    pub secondary_out: f64,
    /// The water on each side, in kg.
    pub primary_water: f64,
    pub secondary_water: f64,
    /// kg.
    pub metal_mass: f64,
}

impl PlateExchangerSize {
    /// The flow that it is built for, in kg/s.
    pub fn primary_flow(&self) -> f64 {
        self.power / (WATER_HEAT_CAPACITY * (self.primary_in - self.primary_out))
    }

    /// The flow that it is built for, in kg/s.
    pub fn secondary_flow(&self) -> f64 {
        self.power / (WATER_HEAT_CAPACITY * (self.secondary_out - self.secondary_in))
    }
}

/// No plate heat exchanger can pass that power at those temperatures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossiblePlateExchanger;

impl fmt::Display for ImpossiblePlateExchanger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no heat exchanger can pass that power at those temperatures")
    }
}

impl std::error::Error for ImpossiblePlateExchanger {}

/// A plate heat exchanger with its temperatures.
#[derive(Clone, Debug)]
pub struct PlateExchanger {
    body: PlateBody,
    stores: Stores,
    /// The heat that came with new water and metal since the last step, in J.
    brought: f64,
    last: Flows,
}

/// The temperatures inside, from where the primary water enters to where it leaves.
#[derive(Clone, Copy, Debug)]
struct Stores {
    /// The first store is the primary water, the second the secondary water.
    water: [Layer; LAYERS],
    metal: [f64; LAYERS],
}

stored!(Stores: water, metal);

impl Stores {
    fn at(temperature: f64) -> Self {
        Self {
            water: [Layer {
                first: temperature,
                second: temperature,
            }; LAYERS],
            metal: [temperature; LAYERS],
        }
    }
}

/// What the size decides.
#[derive(Clone, Copy, Debug)]
struct PlateBody {
    primary: PlateSide,
    secondary: PlateSide,
    /// J/K for one layer.
    metal_capacity: f64,
}

#[derive(Clone, Copy, Debug)]
struct PlateSide {
    /// That it is built for, in kg/s.
    flow: f64,
    /// Between water and metal at that flow, in W/K for one layer.
    conductance: f64,
    /// Of the water, in J/K for one layer.
    capacity: f64,
}

impl PlateSide {
    fn conductance_at(&self, flow: f64) -> f64 {
        let share = (flow / self.flow).powf(EXPONENT);
        self.conductance * share.max(STILL_WATER)
    }
}

/// The last step.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    primary_in: Water,
    primary_out: Water,
    secondary_in: Water,
    secondary_out: Water,
    /// W on average.
    brought: f64,
}

keep!(PlateExchanger: stores);

impl PlateExchanger {
    /// One that has `temperature` everywhere, in °C.
    ///
    /// # Errors
    /// If there can be no such heat exchanger.
    pub fn new(
        size: PlateExchangerSize,
        temperature: f64,
    ) -> Result<Self, ImpossiblePlateExchanger> {
        Ok(Self {
            body: PlateBody::sized(size)?,
            stores: Stores::at(temperature),
            brought: 0.0,
            last: Flows::default(),
        })
    }

    /// Takes the place of `old`, and continues with its temperatures.
    ///
    /// New water and metal bring heat, or take it away. The next report counts that
    /// as heat from outside the building.
    pub fn replace(&mut self, old: &Self) {
        self.stores = old.stores;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// Moves one step. Returns the primary and the secondary water that leave.
    pub fn step(&mut self, primary: Water, secondary: Water) -> (Water, Water) {
        let (primary_out, secondary_out) = self.body.step(&mut self.stores, primary, secondary);
        self.last = Flows {
            primary_in: primary,
            primary_out,
            secondary_in: secondary,
            secondary_out,
            brought: self.brought / STEP.as_secs_f64(),
        };
        self.brought = 0.0;
        (primary_out, secondary_out)
    }

    /// Both waters come from other parts and go to other parts.
    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.last.primary_in.heat())
            .heat_out(Side::Part, self.last.primary_out.heat())
            .heat_in(Side::Part, self.last.secondary_in.heat())
            .heat_out(Side::Part, self.last.secondary_out.heat())
            .heat_in(Side::Outside, self.last.brought)
    }

    /// The heat in its water and metal, counted from 0 °C, in J.
    pub fn stored(&self) -> f64 {
        let PlateBody {
            primary,
            secondary,
            metal_capacity,
        } = self.body;
        let layers = self.stores.water.iter().zip(&self.stores.metal);
        let heat = layers.map(|(water, metal)| {
            water.first * primary.capacity
                + water.second * secondary.capacity
                + metal * metal_capacity
        });
        heat.sum()
    }
}

impl PlateBody {
    fn sized(size: PlateExchangerSize) -> Result<Self, ImpossiblePlateExchanger> {
        let primary = Water {
            flow: size.primary_flow(),
            temperature: size.primary_in,
        };
        let secondary = Water {
            flow: size.secondary_flow(),
            temperature: size.secondary_in,
        };
        let smallest_difference =
            (size.primary_in - size.secondary_out).min(size.primary_out - size.secondary_in);
        let all = [
            size.power,
            primary.flow,
            secondary.flow,
            smallest_difference,
            size.primary_water,
            size.secondary_water,
            size.metal_mass,
        ];
        if !all.iter().all(|it| *it > 0.0 && it.is_finite()) {
            return Err(ImpossiblePlateExchanger);
        }

        let layers = LAYERS as f64;
        // The channels are the same on both sides, so the side with more flow passes
        // heat more easily. The metal is so thin that it is hardly in the way.
        let ratio = (primary.flow / secondary.flow).powf(EXPONENT);
        let with = |conductance: f64| Self {
            primary: PlateSide {
                flow: primary.flow,
                conductance: conductance * (1.0 + ratio) / layers,
                capacity: size.primary_water * WATER_HEAT_CAPACITY / layers,
            },
            secondary: PlateSide {
                flow: secondary.flow,
                conductance: conductance * (1.0 + 1.0 / ratio) / layers,
                capacity: size.secondary_water * WATER_HEAT_CAPACITY / layers,
            },
            metal_capacity: size.metal_mass * METAL_HEAT_CAPACITY / layers,
        };
        // Search for the conductance that passes the power in the end.
        let passes_enough = |conductance: f64| {
            let massless = with(conductance).without_mass();
            let (_, out) = massless.step(&mut Stores::at(0.0), primary, secondary);
            out.heat() - secondary.heat() >= size.power
        };
        let mut low = 0.0;
        // As for the coil: more than an ideal one needs with the smallest difference
        // everywhere.
        let mut high = 20.0 * size.power / smallest_difference;
        if !passes_enough(high) {
            return Err(ImpossiblePlateExchanger);
        }
        for _ in 0..60 {
            let middle = f64::midpoint(low, high);
            if passes_enough(middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        Ok(with(high))
    }

    /// The same, but straight at its final temperatures.
    fn without_mass(self) -> Self {
        let empty = |side: PlateSide| PlateSide {
            capacity: 0.0,
            ..side
        };
        Self {
            primary: empty(self.primary),
            secondary: empty(self.secondary),
            metal_capacity: 0.0,
        }
    }

    /// Returns the waters that leave, on average over the step.
    fn step(&self, stores: &mut Stores, primary: Water, secondary: Water) -> (Water, Water) {
        debug_assert!(primary.flow >= 0.0 && secondary.flow >= 0.0);
        let parts = f64::from(PARTS_OF_STEP);
        let seconds = STEP.as_secs_f64() / parts;
        let first = self.primary.conductance_at(primary.flow);
        let second = self.secondary.conductance_at(secondary.flow);
        let keep = self.metal_capacity / seconds;
        let all = keep + first + second;

        // What is left of the metal when it is put into the equations of the water.
        let metal_at_first = first * self.metal_capacity / all;
        let metal_at_second = second * self.metal_capacity / all;
        let body = Body {
            conductance: first * second / all,
            first_capacity: self.primary.capacity + metal_at_first,
            second_capacity: self.secondary.capacity + metal_at_second,
        };
        // The stores are the water itself.
        let stream = |water: Water| Stream {
            capacity_flow: water.capacity_flow(),
            temperature: water.temperature,
            efficiency: 1.0,
        };

        let (mut primary_out, mut secondary_out) = (0.0, 0.0);
        for _ in 0..PARTS_OF_STEP {
            for (water, metal) in stores.water.iter_mut().zip(&stores.metal) {
                let mixed = |water: f64, capacity: f64, added: f64| {
                    if added > 0.0 {
                        (water * capacity + metal * added) / (capacity + added)
                    } else {
                        water
                    }
                };
                water.first = mixed(water.first, self.primary.capacity, metal_at_first);
                water.second = mixed(water.second, self.secondary.capacity, metal_at_second);
            }
            let (primary, secondary) = counterflow::step(
                &mut stores.water,
                seconds,
                body,
                stream(primary),
                stream(secondary),
            );
            for (water, metal) in stores.water.iter().zip(&mut stores.metal) {
                *metal = (keep * *metal + first * water.first + second * water.second) / all;
            }
            primary_out += primary / parts;
            secondary_out += secondary / parts;
        }
        let leaving = |water: Water, temperature: f64| Water {
            temperature,
            ..water
        };
        (
            leaving(primary, primary_out),
            leaving(secondary, secondary_out),
        )
    }
}
