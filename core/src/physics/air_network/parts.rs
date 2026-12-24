//! What air flows through, and the pressure each part takes or gives.
//!
//! Flows are in kg/s and pressures in Pa. Every size must be above zero.

use std::f64::consts::PI;

use super::solver::Loss;
use crate::clock::STEP;
use crate::physics::balance::{HeatReport, Side};

/// The density of air at all temperatures, in kg/m³, as in the reference model.
pub(super) const DENSITY: f64 = 1.2;
/// J/(kg·K)
const HEAT_CAPACITY: f64 = 1006.0;
/// At 18 °C, in Pa·s.
const VISCOSITY: f64 = 1.8e-5;

/// Losses below this many Pa rise in a straight line with the flow, as they do in
/// slow air. A curve that is flat at zero flow would have no single solution.
const SLOW: f64 = 0.01;

/// Something that air flows through.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Fan(Fan),
    Damper(Damper),
    Filter(Filter),
    Duct(Duct),
    AirTerminal(AirTerminal),
    /// Anything else that is in the way, such as a coil or a wheel.
    Resistance(Resistance),
}

impl Part {
    pub(super) fn loss(&self, flow: f64) -> Loss {
        match self {
            Self::Fan(it) => it.loss(flow),
            Self::Damper(it) => it.loss(flow),
            Self::Filter(it) => it.loss(flow),
            Self::Duct(it) => it.loss(flow),
            Self::AirTerminal(it) => it.loss(flow),
            Self::Resistance(it) => it.loss(flow),
        }
    }
}

/// A fan with its motor, which stands in the air stream.
///
/// Its curves have the shape of a fan with backward-curved blades. They move with
/// the speed as the fan laws say: flow with the speed, pressure with its square and
/// power with its cube.
#[derive(Clone, Debug, PartialEq)]
pub struct Fan {
    size: FanSize,
    speed: f64,
    /// Of the fan, its motor and the air that leaves it, in °C.
    temperature: f64,
    /// The heat that came with new metal since the last step, in J.
    brought: f64,
    last: Heat,
}

/// What a fan is built for, at full speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FanSize {
    /// kg/s
    pub flow: f64,
    /// The pressure it gives at that flow, in Pa.
    pub pressure: f64,
    /// The share of the electricity that becomes pressure at that flow, the best it
    /// can do. Fan, motor and drive together.
    pub efficiency: f64,
}

/// What passed through a fan in the last step, in W.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Heat {
    electricity: f64,
    air_in: f64,
    air_out: f64,
    brought: f64,
}

impl Fan {
    /// The pressure against closed dampers, as a share of the pressure it is built
    /// for. Assumption: normal for backward-curved blades.
    const SHUT_OFF: f64 = 1.5;
    /// The weight of a fan with its motor, in kg for each kg/s it is built for.
    /// Assumption: about 4.5 kg at 150 l/s.
    const WEIGHT: f64 = 25.0;
    /// Of steel, in J/(kg·K).
    const STEEL: f64 = 460.0;

    /// A fan that stands still.
    ///
    /// # Panics
    /// If a size is not above zero, or the efficiency is above 1.
    pub fn new(size: FanSize, temperature: f64) -> Self {
        check_fan(size);
        Self {
            size,
            speed: 0.0,
            temperature,
            brought: 0.0,
            last: Heat::default(),
        }
    }

    pub fn size(&self) -> FanSize {
        self.size
    }

    /// Replaces it with a fan of another size that runs at the same speed.
    ///
    /// # Panics
    /// If a size is not above zero, or the efficiency is above 1.
    pub fn resize(&mut self, size: FanSize) {
        let mut fan = Self::new(size, self.temperature);
        fan.replace(self);
        *self = fan;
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

    /// Of the fan and of the air that leaves it, in °C.
    pub fn temperature(&self) -> f64 {
        self.temperature
    }

    /// The electricity it uses at `flow`, in W.
    pub fn power(&self, flow: f64) -> f64 {
        if self.speed == 0.0 {
            return 0.0;
        }
        let FanSize {
            flow: rated,
            pressure,
            efficiency,
        } = self.size;
        // Beyond this flow the fan gives no pressure, and the air pushes it.
        let most = (Self::SHUT_OFF / (Self::SHUT_OFF - 1.0)).sqrt();
        let flow = (flow / (self.speed * rated)).clamp(0.0, most);
        // Half the power against closed dampers, and most at the flow it is built
        // for. The efficiency is then at its best there too.
        let share = 0.5 + flow - 0.5 * flow * flow;
        self.speed.powi(3) * share * pressure * rated / DENSITY / efficiency
    }

    /// Moves its temperature for one step, and returns that of the air behind it.
    /// `air_in` is the temperature of the air in front of it, both in °C.
    ///
    /// All its electricity ends as heat in the air. That is also true for the part
    /// that becomes pressure: air that loses pressure in a duct keeps its heat, so
    /// the ducts add nothing later.
    ///
    /// The fan gives heat only to the air that passes. Without any, it gets warmer
    /// as long as it runs.
    pub fn step(&mut self, flow: f64, air_in: f64) -> f64 {
        let electricity = self.power(flow);
        let air = flow.abs() * HEAT_CAPACITY;
        let metal = self.heat_capacity() / STEP.as_secs_f64();
        let heat = metal * self.temperature + electricity + air * air_in;
        self.temperature = heat / (metal + air);
        self.last = Heat {
            electricity,
            air_in: air * air_in,
            air_out: air * self.temperature,
            brought: self.brought / STEP.as_secs_f64(),
        };
        self.brought = 0.0;
        self.temperature
    }

    /// The heat in the last step. `name` is a name that no other part has.
    pub fn heat_report(&self, name: impl Into<String>) -> HeatReport {
        HeatReport::new(name, self.stored())
            .heat_in(Side::Outside, self.last.electricity)
            .heat_in(Side::Outside, self.last.brought)
            .heat_in(Side::Part, self.last.air_in)
            .heat_out(Side::Part, self.last.air_out)
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        self.heat_capacity() * self.temperature
    }

    /// J/K
    fn heat_capacity(&self) -> f64 {
        Self::WEIGHT * self.size.flow * Self::STEEL
    }

    fn loss(&self, flow: f64) -> Loss {
        let FanSize {
            flow: rated,
            pressure,
            ..
        } = self.size;
        let inside = square_loss((Self::SHUT_OFF - 1.0) * pressure / (rated * rated), flow);
        Loss {
            pressure: inside.pressure - Self::SHUT_OFF * pressure * self.speed * self.speed,
            ..inside
        }
    }
}

fn check_fan(size: FanSize) {
    above_zero(size.flow);
    above_zero(size.pressure);
    share(above_zero(size.efficiency));
}

/// A damper with opposed blades.
///
/// Its position is where the blades really are. The actuator that moves them, with
/// its travel time, is a point: see [`crate::points::Actuator`].
#[derive(Clone, Debug, PartialEq)]
pub struct Damper {
    area: f64,
    position: f64,
}

impl Damper {
    // The curve and its values are those of `PartialDamperExponential` in the
    // Modelica Buildings Library, which follows ASHRAE 825-RP. Between two
    // positions, the logarithm of the loss coefficient is a straight line.
    const LINE: (f64, f64) = (15.0 / 90.0, 55.0 / 90.0);
    const LINE_START: f64 = -1.51;
    const LINE_SLOPE: f64 = 0.105 * 90.0;
    /// The loss coefficient when it is open.
    const OPEN: f64 = 0.45;
    /// The flow through a closed damper, as a share of an open one at the same
    /// pressure.
    const LEAK: f64 = 1e-4;

    /// An open damper. `area` is that of its opening, in m².
    ///
    /// # Panics
    /// If `area` is not above zero.
    pub fn new(area: f64) -> Self {
        Self {
            area: above_zero(area),
            position: 1.0,
        }
    }

    /// From 0, closed, to 1, open.
    pub fn position(&self) -> f64 {
        self.position
    }

    /// # Panics
    /// If `position` is not from 0 to 1.
    pub fn set_position(&mut self, position: f64) {
        self.position = share(position);
    }

    /// The pressure it takes, as a share of the pressure of the moving air.
    fn loss_coefficient(&self) -> f64 {
        let line = |position: f64| Self::LINE_START + Self::LINE_SLOPE * (1.0 - position);
        // Leaves the line at `from` without a corner, and bends to `value` at `to`.
        let bend = |from: f64, to: f64, value: f64| {
            let way = (self.position - from) / (to - from);
            line(self.position) + (value - line(to)) * way * way
        };
        let (low, high) = Self::LINE;
        let logarithm = if self.position < low {
            bend(low, 0.0, (Self::OPEN / (Self::LEAK * Self::LEAK)).ln())
        } else if self.position > high {
            bend(high, 1.0, Self::OPEN.ln())
        } else {
            line(self.position)
        };
        logarithm.exp()
    }

    fn loss(&self, flow: f64) -> Loss {
        square_loss(per_square_flow(self.loss_coefficient(), self.area), flow)
    }
}

/// An air filter.
#[derive(Clone, Debug, PartialEq)]
pub struct Filter(Resistance);

impl Filter {
    /// The share of its loss that rises in a straight line with the flow, because
    /// the air creeps through the fibres. Assumption: normal for a fine filter,
    /// where twice the flow takes about 2.6 times the pressure.
    const CREEPING: f64 = 0.7;

    /// A filter that takes `pressure` (Pa) at `flow` (kg/s).
    ///
    /// # Panics
    /// If one of them is not above zero.
    pub fn new(flow: f64, pressure: f64) -> Self {
        Self(Resistance::new(flow, pressure))
    }

    fn loss(&self, flow: f64) -> Loss {
        let creeping = Self::CREEPING * self.0.pressure / self.0.flow;
        let square = (1.0 - Self::CREEPING) * self.0.per_square_flow();
        let mut loss = square_loss(square, flow);
        loss.pressure += creeping * flow;
        loss.slope += creeping;
        loss
    }
}

/// Something with a loss that rises with the square of the flow.
#[derive(Clone, Debug, PartialEq)]
pub struct Resistance {
    flow: f64,
    pressure: f64,
}

impl Resistance {
    /// Something that takes `pressure` (Pa) at `flow` (kg/s).
    ///
    /// # Panics
    /// If one of them is not above zero.
    pub fn new(flow: f64, pressure: f64) -> Self {
        Self {
            flow: above_zero(flow),
            pressure: above_zero(pressure),
        }
    }

    fn per_square_flow(&self) -> f64 {
        self.pressure / (self.flow * self.flow)
    }

    fn loss(&self, flow: f64) -> Loss {
        square_loss(self.per_square_flow(), flow)
    }
}

/// Where air enters or leaves a room or the building, at the end of a duct.
#[derive(Clone, Debug, PartialEq)]
pub struct AirTerminal {
    area: f64,
}

impl AirTerminal {
    /// The pressure it takes, as a share of the pressure of the air that moves in
    /// its duct. Assumption: about 30 Pa at 3 m/s.
    const LOSS_COEFFICIENT: f64 = 5.0;

    /// A terminal for a round duct with this `diameter`, in m.
    ///
    /// # Panics
    /// If `diameter` is not above zero.
    pub fn new(diameter: f64) -> Self {
        Self {
            area: circle(above_zero(diameter)),
        }
    }

    fn loss(&self, flow: f64) -> Loss {
        square_loss(per_square_flow(Self::LOSS_COEFFICIENT, self.area), flow)
    }
}

/// A straight, round duct of sheet metal, with the air terminals at its ends.
///
/// Bends are not in the building model, so they take no pressure.
#[derive(Clone, Debug, PartialEq)]
pub struct Duct {
    length: f64,
    diameter: f64,
    terminals: Vec<AirTerminal>,
}

impl Duct {
    /// Of galvanised steel, in m.
    const ROUGHNESS: f64 = 9e-5;

    /// `length` and `diameter` are in m.
    ///
    /// # Panics
    /// If one of them is not above zero.
    pub fn new(length: f64, diameter: f64) -> Self {
        Self {
            length: above_zero(length),
            diameter: above_zero(diameter),
            terminals: Vec::new(),
        }
    }

    /// The same duct with one more terminal, of its own diameter.
    #[must_use]
    pub fn with_terminal(mut self) -> Self {
        self.terminals.push(AirTerminal::new(self.diameter));
        self
    }

    fn loss(&self, flow: f64) -> Loss {
        let mut sum = self.friction(flow);
        for terminal in &self.terminals {
            let loss = terminal.loss(flow);
            sum.pressure += loss.pressure;
            sum.slope += loss.slope;
        }
        sum
    }

    fn friction(&self, flow: f64) -> Loss {
        let area = circle(self.diameter);
        let square = per_square_flow(self.length / self.diameter, area);
        // The flow at which the Reynolds number is 1.
        let one = VISCOSITY * area / self.diameter;
        let reynolds = flow.abs() / one;
        if reynolds < 100.0 {
            // The friction factor is 64 / Reynolds number here.
            let slope = square * 64.0 * one;
            return Loss {
                pressure: slope * flow,
                slope,
            };
        }
        let (factor, change) = friction_factor(reynolds, Self::ROUGHNESS / self.diameter);
        Loss {
            pressure: square * factor * flow * flow.abs(),
            slope: square * factor * flow.abs() * (2.0 + change),
        }
    }
}

/// The friction factor (Darcy) in a round duct, slow or fast, with Churchill's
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

/// A loss of `factor` · flow², in the direction of the flow.
fn square_loss(factor: f64, flow: f64) -> Loss {
    let size = (flow * flow + SLOW / factor).sqrt();
    Loss {
        pressure: factor * flow * size,
        slope: factor * (size + flow * flow / size),
    }
}

/// The loss at 1 kg/s through an opening of `area`, from its loss coefficient.
fn per_square_flow(loss_coefficient: f64, area: f64) -> f64 {
    loss_coefficient / (2.0 * DENSITY * area * area)
}

fn circle(diameter: f64) -> f64 {
    PI * diameter * diameter / 4.0
}

#[track_caller]
fn above_zero(size: f64) -> f64 {
    assert!(size > 0.0 && size.is_finite(), "{size} is not above zero");
    size
}

#[track_caller]
fn share(share: f64) -> f64 {
    assert!((0.0..=1.0).contains(&share), "{share} is not from 0 to 1");
    share
}
