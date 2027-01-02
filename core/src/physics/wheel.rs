//! Rotating heat recovery.
//!
//! The matrix of the wheel turns between the two air streams. In the extract air
//! it takes up heat, and in the outdoor air it gives the heat away. The half in
//! each stream has its own temperatures, from the outdoor side to the room side,
//! and turning carries heat from one half to the other.
//!
//! The efficiency is not looked up. It follows from the flows, the speed and the
//! heat in the matrix, so less air gives a higher efficiency, and a wheel that
//! stops goes on giving heat for some seconds.
//!
//! Water settles on the matrix where that is colder than the dew point of the air, mostly from the
//! used air on a cold day. Turning carries it to the other half, where the dry air takes it up
//! again. The wheel then gives back moisture too, and its matrix gets the heat of the water that
//! settles and loses that of the water that leaves. That heat is not counted anywhere else in the
//! building, so it comes from outside in the heat report, as in [`super::frost`].
//!
//! When it is very cold outdoors and the used air is humid, the outdoor side gets more water than
//! the outdoor air can take up, and frost grows there. The matrix holds a thin layer of it. What
//! comes on top falls off and melts in the drain of the unit.
//!
//! Not included: that frost narrows the way of the air and takes heat to melt, a matrix that takes
//! up moisture without getting wet, and air that leaks between the streams.

use std::fmt;

use super::air_content::{WetMetal, settles, water_over_ice};
use super::balance::{HeatReport, Side};
use super::counterflow::{self, Body, Layer, Stream, efficiency};
use super::frost::CONDENSING_HEAT;
use super::media::{AIR_HEAT_CAPACITY, Air};
use crate::clock::STEP;
use crate::model::moment::keep;

/// Enough for an efficiency of 95%.
const LAYERS: usize = 40;

/// At full speed, how much of the resistance to heat between the streams is that
/// the matrix has to carry it. The rest is between air and matrix.
///
/// Together with [`SPEED_EXPONENT`] it gives the efficiency at part speed of the
/// wheel in the Modelica reference (`validation/reference/wheel-stop.csv`), within
/// 0.5 points at each of its speeds.
const CARRYING_SHARE: f64 = 0.18;

/// Slower turning carries less heat: speed to this power.
const SPEED_EXPONENT: f64 = 1.6;

/// The heat capacity of the matrix, in seconds of the air flow that the wheel is
/// built for. Assumption: about 4 kg of aluminium for 150 l/s.
const MATRIX_SECONDS: f64 = 20.0;

/// How well air gives its heat to the matrix, in W/(m²·K). Assumption: usual for the narrow channels
/// of a wheel. It says how large its surface is.
const AIR_COEFFICIENT: f64 = 40.0;
/// The water or the frost that stays on each m² of it, in kg. Assumption: a layer of 0.2 mm, in
/// channels of about 1.5 mm.
const HOLDS: f64 = 0.2;

/// No water anywhere.
const DRY: [Layer; LAYERS] = [Layer {
    first: 0.0,
    second: 0.0,
}; LAYERS];

/// What a wheel is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelSize {
    /// The share of the temperature difference that it recovers at full speed,
    /// with `air_flow` in both directions. From 0 to 0.95.
    pub efficiency: f64,
    /// kg/s.
    pub air_flow: f64,
}

/// There is no wheel with such an efficiency or air flow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImpossibleWheel;

impl fmt::Display for ImpossibleWheel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a wheel needs an air flow and an efficiency from 0% to 95%")
    }
}

impl std::error::Error for ImpossibleWheel {}

/// A heat recovery wheel with its temperatures.
#[derive(Clone, Debug)]
pub struct Wheel {
    /// From the outdoor side to the room side. The first store is the half in the
    /// supply air, the second the half in the extract air.
    layers: [Layer; LAYERS],
    /// The water on them, in kg.
    wet: [Layer; LAYERS],
    /// All water that has fallen off so far, in kg.
    drained: f64,
    /// Between the air and one half of a layer, in W/K.
    air_conductance: f64,
    /// Between the halves of a layer at full speed, in W/K.
    carried: f64,
    /// One half of a layer, in J/K.
    capacity: f64,
    /// The heat that came with a new matrix since the last step, in J.
    brought: f64,
    last: Flows,
}

/// The last step.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    outdoor: Air,
    supply: Air,
    extract: Air,
    exhaust: Air,
    /// W on average.
    brought: f64,
    /// The water that settled, less what the air took back, in kg/s.
    settling: f64,
}

keep!(Wheel: layers);

impl Wheel {
    /// A wheel that has `temperature` everywhere, in °C.
    pub fn new(size: WheelSize, temperature: f64) -> Result<Self, ImpossibleWheel> {
        let possible = (0.0..=0.95).contains(&size.efficiency)
            && size.air_flow > 0.0
            && size.air_flow.is_finite();
        if !possible {
            return Err(ImpossibleWheel);
        }
        let capacity_flow = size.air_flow * AIR_HEAT_CAPACITY;
        let layers = LAYERS as f64;
        // A counterflow exchanger with equal flows has the efficiency 1 / (1 + r),
        // where r is its resistance times the flow.
        let resistance = (1.0 - size.efficiency) / size.efficiency;
        let carrying = CARRYING_SHARE * resistance;
        // The same in layers that each have one temperature per half. Such a
        // layer is a little less efficient than an even slope, so the air needs
        // a better contact to reach the same efficiency in all.
        let layer_efficiency = 2.0 / (1.0 + layers * (1.0 - CARRYING_SHARE) * resistance);
        Ok(Self {
            layers: [Layer {
                first: temperature,
                second: temperature,
            }; LAYERS],
            wet: DRY,
            drained: 0.0,
            air_conductance: -capacity_flow * (-layer_efficiency).ln_1p(),
            carried: capacity_flow / (carrying * layers),
            capacity: capacity_flow * MATRIX_SECONDS / (2.0 * layers),
            brought: 0.0,
            last: Flows::default(),
        })
    }

    /// Takes the place of `old`, and continues with its temperatures.
    ///
    /// A new matrix brings heat, or takes it away. The next report counts that as
    /// heat from outside the building.
    pub fn replace(&mut self, old: &Self) {
        self.layers = old.layers;
        self.wet = old.wet;
        self.drained = old.drained;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// Moves one step. `speed` is the share of full speed, from 0 to 1. Returns
    /// the supply air after the wheel and the exhaust air.
    pub fn step(&mut self, speed: f64, outdoor: Air, extract: Air) -> (Air, Air) {
        debug_assert!(outdoor.flow >= 0.0 && extract.flow >= 0.0);
        let stream = |air: Air| Stream {
            capacity_flow: air.capacity_flow(),
            temperature: air.temperature,
            efficiency: efficiency(self.air_conductance, air.capacity_flow()),
        };
        let body = Body {
            conductance: self.carried * speed.clamp(0.0, 1.0).powf(SPEED_EXPONENT),
            first_capacity: self.capacity,
            second_capacity: self.capacity,
        };
        let (outdoor_stream, extract_stream) = (stream(outdoor), stream(extract));
        let (supply, exhaust) = counterflow::step(
            &mut self.layers,
            STEP.as_secs_f64(),
            body,
            outdoor_stream,
            extract_stream,
        );
        let supply = Air {
            temperature: supply,
            ..outdoor
        };
        let exhaust = Air {
            temperature: exhaust,
            ..extract
        };
        self.last = Flows {
            outdoor,
            supply,
            extract,
            exhaust,
            brought: self.brought / STEP.as_secs_f64(),
            settling: 0.0,
        };
        self.brought = 0.0;
        (supply, exhaust)
    }

    /// Lets water settle from the air that has just passed in [`Self::step`], or go back to it.
    /// `outdoor` and `extract` are what each kg of the two streams carried when they came. Returns
    /// what the supply air and the exhaust air carry. `speed` is as in [`Self::step`].
    pub fn pass_water(&mut self, speed: f64, mut outdoor: f64, mut extract: f64) -> (f64, f64) {
        let temperatures = self.layers.iter().flat_map(|it| [it.first, it.second]);
        let coldest = temperatures.fold(f64::INFINITY, f64::min);
        if self.wet == DRY && outdoor.max(extract) <= water_over_ice(coldest) {
            return (outdoor, extract);
        }
        let seconds = STEP.as_secs_f64();
        let capacity = self.capacity;
        let share = |air: Air| efficiency(self.air_conductance, air.capacity_flow());
        let (supply_share, extract_share) = (share(self.last.outdoor), share(self.last.extract));
        let mut settling = 0.0;
        let mut pass = |temperature: &mut f64, wet: &mut f64, flow, water: &mut f64, share| {
            let metal = WetMetal {
                temperature: *temperature,
                heat_capacity: capacity,
                water: *wet,
            };
            let settles = settles(metal, flow, *water, share, seconds);
            if settles != 0.0 {
                *water -= settles / flow;
                *wet = (*wet + settles * seconds).max(0.0);
                *temperature += settles * CONDENSING_HEAT * seconds / capacity;
                settling += settles;
            }
        };
        let layers = self.layers.iter_mut().zip(&mut self.wet);
        for (layer, wet) in layers {
            let flow = self.last.outdoor.flow;
            pass(
                &mut layer.first,
                &mut wet.first,
                flow,
                &mut outdoor,
                supply_share,
            );
        }
        let layers = self.layers.iter_mut().zip(&mut self.wet);
        for (layer, wet) in layers.rev() {
            let flow = self.last.extract.flow;
            pass(
                &mut layer.second,
                &mut wet.second,
                flow,
                &mut extract,
                extract_share,
            );
        }
        self.last.settling = settling;
        // The matrix takes its water along as it takes its heat.
        let turns = self.carried * speed.clamp(0.0, 1.0).powf(SPEED_EXPONENT) / capacity * seconds;
        for wet in &mut self.wet {
            let moves = turns / (1.0 + 2.0 * turns) * (wet.second - wet.first);
            wet.first += moves;
            wet.second -= moves;
            for half in [&mut wet.first, &mut wet.second] {
                let falls = (*half - HOLDS * self.air_conductance / AIR_COEFFICIENT).max(0.0);
                *half -= falls;
                self.drained += falls;
            }
        }
        (outdoor, extract)
    }

    /// All water that has fallen off it so far, in kg.
    pub fn drained(&self) -> f64 {
        self.drained
    }

    /// The water on its matrix, in kg.
    pub fn water(&self) -> f64 {
        self.wet.iter().map(|it| it.first + it.second).sum()
    }

    /// The same in each half of each layer, for a saved moment.
    pub(crate) fn wet(&self) -> Vec<Layer> {
        self.wet.to_vec()
    }

    /// Takes the water from a saved moment.
    pub(crate) fn set_wet(&mut self, wet: &[Layer]) {
        for (here, saved) in self.wet.iter_mut().zip(wet) {
            *here = *saved;
        }
    }

    /// All air comes from other parts and goes to other parts. Whoever takes it in
    /// from outdoors reports that it passes the boundary of the building.
    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.last.outdoor.heat())
            .heat_out(Side::Part, self.last.supply.heat())
            .heat_in(Side::Part, self.last.extract.heat())
            .heat_out(Side::Part, self.last.exhaust.heat())
            .heat_in(Side::Outside, self.last.brought)
            .heat_in(Side::Outside, self.last.settling * CONDENSING_HEAT)
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        let temperatures: f64 = self.layers.iter().map(|it| it.first + it.second).sum();
        temperatures * self.capacity
    }
}
