//! Valves for water: how much they let through at each opening.
//!
//! How fast a valve moves is up to its actuator. An opening here is where it
//! really is, from 0 to 1.

/// A control valve of this range lets through this much more fully open than at
/// the start of its curve. Common for control valves, and as in the Modelica
/// reference.
const RANGE: f64 = 50.0;

/// Below this opening the curve goes straight to zero, so that the valve can shut.
const START_OF_CURVE: f64 = 0.01;

/// How easily water flows through something, in kg/s at a pressure difference of
/// 1 Pa. The flow grows with the square root of the pressure difference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowCoefficient(f64);

impl FlowCoefficient {
    /// Of something that takes `pressure_drop` Pa at a flow of `flow` kg/s.
    pub fn at(flow: f64, pressure_drop: f64) -> Self {
        Self(flow / pressure_drop.sqrt())
    }

    /// Of this and then `next`: their pressure drops add up.
    pub fn then(self, next: Self) -> Self {
        Self((self.0.powi(-2) + next.0.powi(-2)).powf(-0.5))
    }

    /// The flow in kg/s at a pressure difference of `pressure` Pa.
    pub fn flow(self, pressure: f64) -> f64 {
        self.0 * pressure.max(0.0).sqrt()
    }

    /// The pressure drop at a flow of 1 kg/s, in Pa.
    pub(super) fn per_square_flow(self) -> f64 {
        self.0.powi(-2)
    }

    fn share(self, share: f64) -> Self {
        Self(self.0 * share)
    }
}

/// A valve that sets the flow. Its curve is equal-percentage: each step in
/// opening makes the flow larger by the same percentage. That evens out a coil,
/// which gives most of its heat already at a small flow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlValve {
    /// When fully open.
    pub open: FlowCoefficient,
}

impl ControlValve {
    pub fn at(&self, opening: f64) -> FlowCoefficient {
        self.open.share(Self::curve(opening))
    }

    /// The share of the full flow at `opening`, with the same pressure
    /// difference over the valve.
    pub fn curve(opening: f64) -> f64 {
        let opening = opening.clamp(0.0, 1.0);
        let equal_percentage = |opening: f64| RANGE.powf(opening - 1.0);
        if opening < START_OF_CURVE {
            equal_percentage(START_OF_CURVE) * opening / START_OF_CURVE
        } else {
            equal_percentage(opening)
        }
    }
}

/// A valve that is meant to be open or shut, such as most hand valves. On the way,
/// the flow follows the opening.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShutOffValve {
    /// When fully open.
    pub open: FlowCoefficient,
}

impl ShutOffValve {
    pub fn at(&self, opening: f64) -> FlowCoefficient {
        self.open.share(opening.clamp(0.0, 1.0))
    }
}

/// A valve that the water itself opens when it flows forward, and shuts when it would
/// flow back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckValve {
    /// When the water flows forward.
    pub open: FlowCoefficient,
}

impl CheckValve {
    /// What gets through backwards, as a share of the flow forwards. Assumption: next to
    /// nothing. The network needs some, because the flow decides whether the valve is shut.
    const LEAK: f64 = 1e-4;

    /// `flow` is below zero when the water flows back.
    pub fn at(&self, flow: f64) -> FlowCoefficient {
        if flow < 0.0 {
            self.open.share(Self::LEAK)
        } else {
            self.open
        }
    }
}

/// A valve that a hand sets once, so that each part of a network gets its share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BalancingValve {
    /// When fully open.
    pub open: FlowCoefficient,
}

impl BalancingValve {
    /// Between a straight line and the curve of a control valve. Assumption: half
    /// open lets a third through, as common ones do.
    const EXPONENT: f64 = 1.6;

    pub fn at(&self, opening: f64) -> FlowCoefficient {
        self.open
            .share(opening.clamp(0.0, 1.0).powf(Self::EXPONENT))
    }
}
