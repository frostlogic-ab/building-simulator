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
//! Not included: moisture, frost, and air that leaks between the streams.

use std::fmt;

use super::balance::{HeatReport, Side};
use super::counterflow::{self, Body, Layer, Stream, efficiency};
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
        };
        self.brought = 0.0;
        (supply, exhaust)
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
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        let temperatures: f64 = self.layers.iter().map(|it| it.first + it.second).sum();
        temperatures * self.capacity
    }
}
