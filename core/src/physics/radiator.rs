//! A radiator: warm water that gives heat to a room, by convection to the air and
//! by radiation to the surfaces.
//!
//! The water passes [`ELEMENTS`] elements, one after the other. The water and the
//! metal of an element have the same temperature, because heat passes from water to
//! thin steel far more easily than from steel to air. Each element gives:
//!
//! ```text
//! to the air       (1 − radiant share) · K · (T − T air)^n
//! to the surfaces       radiant share  · K · (T − T surfaces)^n
//! ```
//!
//! `K` follows from the heat at the temperatures that the radiator is built for.
//!
//! **After the water stops,** the radiator still gives heat. How far it is above the
//! room falls with the time constant `C / (Q / ΔT)`: the heat capacity of water and
//! metal, divided by the heat that it gives for each kelvin. That is about 23
//! minutes for a panel radiator at 55/45 °C. Because of the exponent it goes a
//! little slower the colder it gets.
//!
//! Not included: the wall behind it, which gets warmer than the rest of the wall.
//!
//! # Credit
//!
//! The equations are those of `Fluid.HeatExchangers.Radiators.RadiatorEN442_2` in
//! the Modelica Buildings Library, version 14.0.0. They are written anew here, and
//! no code is copied. The copyright notice and the licence are in
//! [`super::room`].

use std::fmt;

use super::balance::{HeatReport, Side};
use super::media::{WATER_HEAT_CAPACITY, Water};
use crate::clock::STEP;
use crate::model::moment::keep;

/// With this many, the heat at other temperatures is within 1% of what the mean
/// temperature of the water gives at the full flow.
const ELEMENTS: usize = 10;

/// J/(kg·K), steel.
const METAL_HEAT_CAPACITY: f64 = 460.0;

/// The temperatures that catalogues give the heat of a radiator at (EN 442): water
/// in, water out and the room, in °C.
const STANDARD: (f64, f64, f64) = (75.0, 65.0, 20.0);

/// What a radiator is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadiatorSize {
    /// The heat that it gives at the temperatures below, in W.
    pub power: f64,
    /// °C.
    pub water_in: f64,
    /// °C.
    pub water_out: f64,
    /// Of the air and the surfaces of the room, in °C.
    pub room: f64,
    /// How the heat grows with the temperature difference: to this power.
    pub exponent: f64,
    /// The share of the heat that leaves as radiation, from 0 to 1.
    pub radiant_share: f64,
    /// The water in it, in kg for each W of heat at 75/65 °C in a room of 20 °C.
    pub water_content: f64,
    /// The same for the metal.
    pub metal_content: f64,
}

impl RadiatorSize {
    /// The water flow that it is built for, in kg/s.
    pub fn water_flow(&self) -> f64 {
        self.power / (WATER_HEAT_CAPACITY * (self.water_in - self.water_out))
    }

    /// The heat that a catalogue gives for it, at 75/65 °C in a room of 20 °C, in W.
    /// One built for cooler water must be larger, so this is more than its power.
    pub fn standard_power(&self) -> f64 {
        let (water_in, water_out, room) = STANDARD;
        let standard = mean_difference(water_in, water_out, room);
        let own = mean_difference(self.water_in, self.water_out, self.room);
        self.power * (standard / own).powf(self.exponent)
    }

    /// The water in it, in kg.
    pub fn water_mass(&self) -> f64 {
        self.water_content * self.standard_power()
    }

    /// kg.
    pub fn metal_mass(&self) -> f64 {
        self.metal_content * self.standard_power()
    }

    /// To warm it by one degree, in J/K.
    pub fn heat_capacity(&self) -> f64 {
        self.water_mass() * WATER_HEAT_CAPACITY + self.metal_mass() * METAL_HEAT_CAPACITY
    }
}

/// How much warmer than the room the water is on its way, in K: the logarithmic
/// mean of the differences where it enters and where it leaves.
pub fn mean_difference(water_in: f64, water_out: f64, room: f64) -> f64 {
    let (first, last) = (water_in - room, water_out - room);
    if (first - last).abs() < 1e-6 * first.abs() {
        first
    } else {
        (first - last) / (first / last).ln()
    }
}

/// No radiator can give that heat at those temperatures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleRadiator;

impl fmt::Display for ImpossibleRadiator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the water must enter warmer than it leaves, and leave warmer than the room")
    }
}

impl std::error::Error for ImpossibleRadiator {}

/// What a radiator gives to its room, in W. Below zero, the room warms it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeatToRoom {
    /// To the air.
    pub convective: f64,
    /// To the surfaces.
    pub radiant: f64,
}

impl HeatToRoom {
    pub fn total(self) -> f64 {
        self.convective + self.radiant
    }
}

impl std::ops::Add for HeatToRoom {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            convective: self.convective + other.convective,
            radiant: self.radiant + other.radiant,
        }
    }
}

impl std::iter::Sum for HeatToRoom {
    fn sum<I: Iterator<Item = Self>>(all: I) -> Self {
        all.fold(Self::default(), |sum, it| sum + it)
    }
}

/// A radiator with its temperatures.
#[derive(Clone, Debug)]
pub struct Radiator {
    /// To the air and to the surfaces for one element, in W/K^n.
    to_air: f64,
    to_surfaces: f64,
    exponent: f64,
    /// J/K for one element.
    capacity: f64,
    /// From where the water enters to where it leaves, in °C.
    elements: [f64; ELEMENTS],
    /// The heat that came with new water and metal since the last step, in J.
    brought: f64,
    last: Flows,
}

/// The last step.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    water_in: Water,
    water_out: Water,
    to_room: HeatToRoom,
    /// W on average.
    brought: f64,
}

keep!(Radiator: elements);

impl Radiator {
    /// A radiator that has `temperature` everywhere, in °C.
    ///
    /// # Errors
    /// If the water does not cool on its way to a temperature above that of the
    /// room, or if another size makes no sense.
    pub fn new(size: RadiatorSize, temperature: f64) -> Result<Self, ImpossibleRadiator> {
        let above_zero = [
            size.power,
            size.water_in - size.water_out,
            size.water_out - size.room,
            size.exponent,
            size.water_content,
            size.metal_content,
        ];
        let is_possible = above_zero.iter().all(|it| *it > 0.0 && it.is_finite())
            && (0.0..=1.0).contains(&size.radiant_share);
        if !is_possible {
            return Err(ImpossibleRadiator);
        }
        let conductance = conductance_of_an_element(size);
        Ok(Self {
            to_air: conductance * (1.0 - size.radiant_share),
            to_surfaces: conductance * size.radiant_share,
            exponent: size.exponent,
            capacity: size.heat_capacity() / ELEMENTS as f64,
            elements: [temperature; ELEMENTS],
            brought: 0.0,
            last: Flows::default(),
        })
    }

    /// Takes the place of `old`, and continues with its temperatures.
    ///
    /// New water and metal bring heat, or take it away. The next report counts
    /// that as heat from outside the building.
    pub fn replace(&mut self, old: &Self) {
        self.elements = old.elements;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// The temperature of its water and metal on average, in °C.
    pub fn temperature(&self) -> f64 {
        self.elements.iter().sum::<f64>() / ELEMENTS as f64
    }

    /// What it gave to the room in the last step.
    pub fn heat_to_room(&self) -> HeatToRoom {
        self.last.to_room
    }

    /// Moves one step in a room with this temperature of the air and of the
    /// surfaces, in °C. Returns the water that leaves.
    ///
    /// The temperatures at the end of the step are solved from those before
    /// (implicit Euler), so heat adds up exactly. Only how much an element gives for
    /// each kelvin, which changes slowly, is taken from before the step.
    pub fn step(&mut self, water: Water, air: f64, surfaces: f64) -> Water {
        debug_assert!(water.flow >= 0.0);
        let keep = self.capacity / STEP.as_secs_f64();
        let flow = water.capacity_flow();
        let mut passing = water.temperature;
        let mut to_room = HeatToRoom::default();
        for element in &mut self.elements {
            let per_kelvin = |conductance: f64, around: f64| {
                conductance * (*element - around).abs().powf(self.exponent - 1.0)
            };
            let to_air = per_kelvin(self.to_air, air);
            let to_surfaces = per_kelvin(self.to_surfaces, surfaces);
            let heat = keep * *element + flow * passing + to_air * air + to_surfaces * surfaces;
            *element = heat / (keep + flow + to_air + to_surfaces);
            to_room.convective += to_air * (*element - air);
            to_room.radiant += to_surfaces * (*element - surfaces);
            passing = *element;
        }
        let leaving = Water {
            temperature: passing,
            ..water
        };
        self.last = Flows {
            water_in: water,
            water_out: leaving,
            to_room,
            brought: self.brought / STEP.as_secs_f64(),
        };
        self.brought = 0.0;
        leaving
    }

    /// The water comes from other parts and goes to other parts, and the room must
    /// report the same heat.
    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.last.water_in.heat())
            .heat_out(Side::Part, self.last.water_out.heat())
            .heat_out(Side::Part, self.last.to_room.convective)
            .heat_out(Side::Part, self.last.to_room.radiant)
            .heat_in(Side::Outside, self.last.brought)
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        self.elements.iter().sum::<f64>() * self.capacity
    }
}

/// What one element must give in W at a difference of 1 K, so that the water leaves
/// as cool as the size says when it flows steadily.
fn conductance_of_an_element(size: RadiatorSize) -> f64 {
    let flow = size.water_flow() * WATER_HEAT_CAPACITY;
    // Against the water, from the last element to the inlet. An element has the
    // temperature of the water that leaves it.
    let enters_at = |conductance: f64| {
        (0..ELEMENTS).fold(size.water_out, |leaving, _| {
            leaving + conductance * (leaving - size.room).powf(size.exponent) / flow
        })
    };
    let mut low = 0.0;
    // Enough if every element were as cool as the last one.
    let mut high = size.power / ELEMENTS as f64 / (size.water_out - size.room).powf(size.exponent);
    for _ in 0..60 {
        let middle = f64::midpoint(low, high);
        if enters_at(middle) >= size.water_in {
            high = middle;
        } else {
            low = middle;
        }
    }
    high
}
