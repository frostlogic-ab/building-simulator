//! What air flows through, and the pressure each part takes or gives.
//!
//! Flows are in kg/s and pressures in Pa. Every size must be above zero.

use crate::clock::STEP;
use crate::model::moment::keep;
use crate::physics::balance::{HeatReport, Side};
use crate::physics::media::AIR_HEAT_CAPACITY;
use crate::physics::network::Loss;
use crate::physics::network::losses::{AIR, Drive, above_zero, circle, share};
use crate::physics::powered::PoweredBy;

pub use crate::physics::network::losses::ImpellerSize as FanSize;

/// Something that air flows through.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Fan(Fan),
    Damper(Damper),
    Filter(Filter),
    Duct(Duct),
    ClothDuct(ClothDuct),
    AirTerminal(AirTerminal),
    /// Anything else that is in the way, such as a coil or a wheel.
    Resistance(Resistance),
    /// Brings about the flow that it is asked for.
    Drive(Drive),
}

impl Part {
    pub(super) fn loss(&self, flow: f64) -> Loss {
        match self {
            Self::Fan(it) => it.loss(flow),
            Self::Damper(it) => it.loss(flow),
            Self::Filter(it) => it.loss(flow),
            Self::Duct(it) => it.loss(flow),
            Self::ClothDuct(it) => it.loss(flow),
            Self::AirTerminal(it) => it.loss(flow),
            Self::Resistance(it) => it.loss(flow),
            Self::Drive(it) => it.loss(&AIR, flow),
        }
    }
}

/// A fan with its motor, which stands in the air stream. [`FanSize`] has its curves.
#[derive(Clone, Debug, PartialEq)]
pub struct Fan {
    size: FanSize,
    speed: f64,
    powered_by: PoweredBy,
    /// Of the fan, its motor and the air that leaves it, in °C.
    temperature: f64,
    /// The heat that came with new metal since the last step, in J.
    brought: f64,
    last: Heat,
}

/// What passed through a fan in the last step, in W.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Heat {
    electricity: f64,
    air_in: f64,
    air_out: f64,
    brought: f64,
}

// Its speed is that of its motor, which is a point.
keep!(Fan: temperature);

impl Fan {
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
        size.check();
        Self {
            size,
            speed: 0.0,
            powered_by: PoweredBy::default(),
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

    /// Without power it runs down by itself. It still moves air then, but uses no
    /// electricity. The energy that was left in the turning wheel is not counted. It is
    /// about what a few seconds at full speed use.
    pub fn set_powered_by(&mut self, powered_by: PoweredBy) {
        self.powered_by = powered_by;
    }

    /// The electricity that it used in the last step, in W.
    pub fn electricity(&self) -> f64 {
        self.last.electricity
    }

    /// Of the fan and of the air that leaves it, in °C.
    pub fn temperature(&self) -> f64 {
        self.temperature
    }

    /// The electricity it uses at `flow`, in W.
    pub fn power(&self, flow: f64) -> f64 {
        if self.powered_by.is_on() {
            self.size.power(&AIR, self.speed, flow)
        } else {
            0.0
        }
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
        let air = flow.abs() * AIR_HEAT_CAPACITY;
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
            .electricity_in(self.powered_by.side(), self.last.electricity)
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
        self.size.loss(&AIR, self.speed, flow)
    }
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
        AIR.square_loss(
            AIR.per_square_flow(self.loss_coefficient(), self.area),
            flow,
        )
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
        let mut loss = AIR.square_loss(square, flow);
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
    /// How many times as much pressure it takes now, for example with frost on it.
    narrowing: f64,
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
            narrowing: 1.0,
        }
    }

    /// Makes it take so many times the pressure that it is built for.
    ///
    /// # Panics
    /// If `times` is not above zero.
    pub fn narrow(&mut self, times: f64) {
        self.narrowing = above_zero(times);
    }

    fn per_square_flow(&self) -> f64 {
        self.narrowing * self.pressure / (self.flow * self.flow)
    }

    fn loss(&self, flow: f64) -> Loss {
        AIR.square_loss(self.per_square_flow(), flow)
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
        AIR.square_loss(AIR.per_square_flow(Self::LOSS_COEFFICIENT, self.area), flow)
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
        let mut sum = AIR.friction(self.length, self.diameter, Self::ROUGHNESS, flow);
        for terminal in &self.terminals {
            let loss = terminal.loss(flow);
            sum.pressure += loss.pressure;
            sum.slope += loss.slope;
        }
        sum
    }
}

/// A duct of cloth that hangs in a room, closed at its far end. The air leaves it through small
/// holes along its whole length.
///
/// Less and less air is left on the way, so friction takes a third of what it takes when all the
/// air goes to the end. The pressure that the slower air gets back towards the end is left out.
#[derive(Clone, Debug, PartialEq)]
pub struct ClothDuct {
    length: f64,
    diameter: f64,
    cloth: Resistance,
}

impl ClothDuct {
    /// Of coated polyester, in m. Assumption: about as rough as galvanised steel.
    const ROUGHNESS: f64 = 9e-5;

    /// `length` and `diameter` are in m. It takes `pressure` (Pa) to press `flow` (kg/s) through
    /// all of its holes.
    ///
    /// # Panics
    /// If one of them is not above zero.
    pub fn new(length: f64, diameter: f64, flow: f64, pressure: f64) -> Self {
        Self {
            length: above_zero(length),
            diameter: above_zero(diameter),
            cloth: Resistance::new(flow, pressure),
        }
    }

    fn loss(&self, flow: f64) -> Loss {
        let mut sum = self.cloth.loss(flow);
        // The mean of the square of a flow that falls evenly to zero.
        let friction = AIR.friction(self.length / 3.0, self.diameter, Self::ROUGHNESS, flow);
        sum.pressure += friction.pressure;
        sum.slope += friction.slope;
        sum
    }
}
