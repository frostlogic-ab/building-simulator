//! The pressure that a flow takes, in the forms that parts for air and for water
//! share.

use std::f64::consts::PI;

use super::Loss;
use crate::physics::media::{AIR_DENSITY, WATER_DENSITY};

/// What flows.
pub struct Fluid {
    /// kg/m³, the same at all temperatures.
    pub density: f64,
    /// Pa·s.
    viscosity: f64,
    /// Losses below this many Pa rise in a straight line with the flow, as they do
    /// in a slow flow. A curve that is flat at zero flow would have no single
    /// solution.
    slow: f64,
}

pub const AIR: Fluid = Fluid {
    density: AIR_DENSITY,
    // At 18 °C.
    viscosity: 1.8e-5,
    slow: 0.01,
};

pub const WATER: Fluid = Fluid {
    density: WATER_DENSITY,
    // At 50 °C. Water of 20 °C has twice as much, which gives about 15% more loss
    // in a pipe.
    viscosity: 5.5e-4,
    slow: 0.1,
};

impl Fluid {
    /// A loss of `factor` · flow², in the direction of the flow.
    pub fn square_loss(&self, factor: f64, flow: f64) -> Loss {
        let size = (flow * flow + self.slow / factor).sqrt();
        Loss {
            pressure: factor * flow * size,
            slope: factor * (size + flow * flow / size),
        }
    }

    /// The loss at 1 kg/s through an opening of `area`, from its loss coefficient.
    pub fn per_square_flow(&self, loss_coefficient: f64, area: f64) -> f64 {
        loss_coefficient / (2.0 * self.density * area * area)
    }

    /// Of a straight, round pipe or duct. All its sizes are in m.
    pub fn friction(&self, length: f64, diameter: f64, roughness: f64, flow: f64) -> Loss {
        let area = circle(diameter);
        let square = self.per_square_flow(length / diameter, area);
        // The flow at which the Reynolds number is 1.
        let one = self.viscosity * area / diameter;
        let reynolds = flow.abs() / one;
        if reynolds < 100.0 {
            // The friction factor is 64 / Reynolds number here.
            let slope = square * 64.0 * one;
            return Loss {
                pressure: slope * flow,
                slope,
            };
        }
        let (factor, change) = friction_factor(reynolds, roughness / diameter);
        Loss {
            pressure: square * factor * flow * flow.abs(),
            slope: square * factor * flow.abs() * (2.0 + change),
        }
    }
}

/// The friction factor (Darcy) in a round pipe, slow or fast, with Churchill's
/// equation from 1977. Second, by how many percent it changes when the Reynolds
/// number rises by one percent.
fn friction_factor(reynolds: f64, roughness: f64) -> (f64, f64) {
    let slow = (8.0 / reynolds).powi(12);
    let smooth = (7.0 / reynolds).powf(0.9);
    let wall = smooth + 0.27 * roughness;
    let fast = (-2.457 * wall.ln()).powi(16);
    let between = (37530.0 / reynolds).powi(16);
    let turbulent = (fast + between).powf(-1.5);
    let sum = slow + turbulent;

    let fast_change = 16.0 * fast * 0.9 * smooth / (wall * -wall.ln());
    let between_change = -16.0 * between;
    let turbulent_change = -1.5 * turbulent * (fast_change + between_change) / (fast + between);
    let change = (-12.0 * slow + turbulent_change) / (12.0 * sum);
    (8.0 * sum.powf(1.0 / 12.0), change)
}

/// What a fan or a pump is built for, at full speed.
///
/// Its curves have the shape of a wheel with backward-curved blades. They move with
/// the speed as the fan laws say: flow with the speed, pressure with its square and
/// power with its cube.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpellerSize {
    /// kg/s
    pub flow: f64,
    /// The pressure it gives at that flow, in Pa.
    pub pressure: f64,
    /// The share of the electricity that becomes pressure at that flow, the best it
    /// can do. Impeller, motor and drive together.
    pub efficiency: f64,
}

impl ImpellerSize {
    /// The pressure against a shut network, as a share of the pressure it is built
    /// for. Assumption: normal for backward-curved blades.
    const SHUT_OFF: f64 = 1.5;

    /// # Panics
    /// If a size is not above zero, or the efficiency is above 1.
    #[track_caller]
    pub fn check(&self) {
        above_zero(self.flow);
        above_zero(self.pressure);
        share(above_zero(self.efficiency));
    }

    /// `speed` is a share of full speed.
    pub fn loss(&self, fluid: &Fluid, speed: f64, flow: f64) -> Loss {
        let square = (Self::SHUT_OFF - 1.0) * self.pressure / (self.flow * self.flow);
        let inside = fluid.square_loss(square, flow);
        Loss {
            pressure: inside.pressure - Self::SHUT_OFF * self.pressure * speed * speed,
            ..inside
        }
    }

    /// The electricity it uses, in W.
    pub fn power(&self, fluid: &Fluid, speed: f64, flow: f64) -> f64 {
        if speed == 0.0 {
            return 0.0;
        }
        let Self {
            flow: rated,
            pressure,
            efficiency,
        } = *self;
        // Beyond this flow it gives no pressure, and the flow pushes it.
        let most = (Self::SHUT_OFF / (Self::SHUT_OFF - 1.0)).sqrt();
        let flow = (flow / (speed * rated)).clamp(0.0, most);
        // Half the power against a shut network, and most at the flow it is built
        // for. The efficiency is then at its best there too.
        let share = 0.5 + flow - 0.5 * flow * flow;
        speed.powi(3) * share * pressure * rated / fluid.density / efficiency
    }
}

/// Something that brings about the flow that it is asked for, as a pump that is
/// controlled does.
///
/// It gives up to its full pressure for that. It also holds back a flow that others
/// make larger. While nobody asks for a flow, it is only in the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    /// The most that it can be asked for, in kg/s.
    flow: f64,
    /// The most that it can give, and what it takes at that flow while nobody asks, in Pa.
    pressure: f64,
    asked: Option<f64>,
}

impl Drive {
    /// How far the flow is from what is asked when the full pressure is needed for it, as
    /// a share of the full flow.
    const SLACK: f64 = 1e-3;
    /// How much more pressure it gives for each such share that is missing beyond that.
    /// Without any, the flow would have no single solution.
    const RISE: f64 = 1e-3;

    /// # Panics
    /// If a size is not above zero.
    #[track_caller]
    pub fn new(flow: f64, pressure: f64) -> Self {
        Self {
            flow: above_zero(flow),
            pressure: above_zero(pressure),
            asked: None,
        }
    }

    /// Asks for a flow in kg/s, or for none in particular. It brings about no more than its
    /// full flow.
    pub fn ask(&mut self, flow: Option<f64>) {
        self.asked = flow.map(|it| it.clamp(0.0, self.flow));
    }

    pub fn loss(&self, fluid: &Fluid, flow: f64) -> Loss {
        let Some(asked) = self.asked else {
            return fluid.square_loss(self.pressure / (self.flow * self.flow), flow);
        };
        let band = Self::SLACK * self.flow;
        let away = (flow - asked) / band;
        // Below -1 it gives all that it can.
        let (share, slope) = if away < -1.0 {
            (-1.0 + Self::RISE * (away + 1.0), Self::RISE)
        } else {
            (away, 1.0)
        };
        Loss {
            pressure: self.pressure * share,
            slope: self.pressure * slope / band,
        }
    }
}

pub fn circle(diameter: f64) -> f64 {
    PI * diameter * diameter / 4.0
}

#[track_caller]
pub fn above_zero(size: f64) -> f64 {
    assert!(size > 0.0 && size.is_finite(), "{size} is not above zero");
    size
}

#[track_caller]
pub fn share(share: f64) -> f64 {
    assert!((0.0..=1.0).contains(&share), "{share} is not from 0 to 1");
    share
}
