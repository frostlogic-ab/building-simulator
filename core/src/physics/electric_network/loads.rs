//! What uses the electricity.
//!
//! Powers are in W. A load asks for a power, and gets it as long as its voltage is
//! high enough. See [`LOWEST_VOLTAGE`].

use num_complex::Complex64;

use super::NOMINAL_VOLTAGE;
use super::parts::{above_zero, share, zero_or_more};
use super::solver::{Admittance, Conductors, NEUTRAL};

/// Down to this voltage, a load takes more current to keep its power. Below it, it
/// behaves as a fixed resistance and gets less. Assumption: 70% of 230 V, where
/// electronics and motors stop keeping up.
pub const LOWEST_VOLTAGE: f64 = 0.7 * NOMINAL_VOLTAGE;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    L1,
    L2,
    L3,
}

/// How a load is connected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wiring {
    /// Between one phase and neutral, 230 V.
    Single(Phase),
    /// To all phases, 400 V. A motor and a machine have no neutral. Lighting and sockets are many
    /// small loads between a phase and neutral, a third of the power on each.
    Three,
}

/// Something that uses electricity.
#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    Motor(Motor),
    Machine(Machine),
    Lighting(Lighting),
    Sockets(Sockets),
}

impl Load {
    /// The power it asks for in W, and as its imaginary part the reactive power in
    /// var. All loads are inductive.
    fn demand(&self) -> Complex64 {
        match self {
            Self::Motor(it) => it.demand(),
            Self::Machine(it) => with_factor(it.power, it.power_factor),
            Self::Lighting(it) => with_factor(it.power * it.level, it.power_factor),
            Self::Sockets(it) => with_factor(it.power, it.power_factor),
        }
    }

    /// What it takes at `voltage`.
    pub(super) fn admittance(&self, wiring: Wiring, voltage: &Conductors) -> Admittance {
        let demand = self.demand();
        // The power that `demand` is at `squared`, in V².
        let size = |demand: Complex64, squared: f64| {
            demand.conj() / squared.max(LOWEST_VOLTAGE * LOWEST_VOLTAGE)
        };
        let to_neutral = |phase: usize, demand: Complex64| {
            let squared = (voltage[phase] - voltage[NEUTRAL]).norm_sqr();
            Admittance::between(phase, NEUTRAL, size(demand, squared))
        };
        match (wiring, self) {
            (Wiring::Single(phase), _) => to_neutral(phase as usize, demand),
            (Wiring::Three, Self::Motor(_) | Self::Machine(_)) => {
                let phases = &voltage[..NEUTRAL];
                let middle = phases.iter().sum::<Complex64>() / 3.0;
                let squares = phases.iter().map(|it| (it - middle).norm_sqr());
                Admittance::without_neutral(size(demand / 3.0, squares.sum::<f64>() / 3.0))
            }
            (Wiring::Three, _) => {
                let mut sum = to_neutral(0, demand / 3.0);
                sum += to_neutral(1, demand / 3.0);
                sum += to_neutral(2, demand / 3.0);
                sum
            }
        }
    }
}

fn with_factor(power: f64, power_factor: f64) -> Complex64 {
    Complex64::new(power, power * reactive_share(power_factor))
}

/// The reactive power for each W.
fn reactive_share(power_factor: f64) -> f64 {
    (1.0 / (power_factor * power_factor) - 1.0).sqrt()
}

/// An induction motor. It starts without the high current of the first seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Motor {
    size: MotorSize,
    is_running: bool,
    load: f64,
}

/// What is on the plate of a motor. All of it is at full load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotorSize {
    /// At the shaft, in W.
    pub power: f64,
    /// From electricity to the shaft.
    pub efficiency: f64,
    pub power_factor: f64,
}

impl Motor {
    /// The share of the losses at full load that is there without any load too, in
    /// the iron and the bearings. The rest follows the square of the load.
    /// Assumption: the best efficiency is then near full load, as is normal.
    const STEADY_LOSSES: f64 = 0.5;
    /// The same for the reactive power, which makes the magnetic field. Assumption:
    /// a power factor of 0.85 at full load is then 0.75 at half load, as in the
    /// catalogues.
    const STEADY_REACTIVE: f64 = 0.65;

    /// A motor that stands still. When it runs, it is at full load.
    ///
    /// # Panics
    /// If the power is not above zero, or if the efficiency or the power factor is
    /// not above 0 and at most 1.
    pub fn new(size: MotorSize) -> Self {
        above_zero(size.power);
        share(above_zero(size.efficiency));
        share(above_zero(size.power_factor));
        Self {
            size,
            is_running: false,
            load: 1.0,
        }
    }

    pub fn is_running(&self) -> bool {
        self.is_running
    }

    pub fn set_running(&mut self, is_running: bool) {
        self.is_running = is_running;
    }

    /// Sets the power at the shaft, as a share of what the motor is built for. Above
    /// 1 it is overloaded.
    ///
    /// # Panics
    /// If `load` is below zero.
    pub fn set_load(&mut self, load: f64) {
        self.load = zero_or_more(load);
    }

    fn demand(&self) -> Complex64 {
        if !self.is_running {
            return Complex64::ZERO;
        }
        let MotorSize {
            power,
            efficiency,
            power_factor,
        } = self.size;
        let at_load = |steady: f64| steady + (1.0 - steady) * self.load * self.load;
        let electricity = power / efficiency;
        let losses = (electricity - power) * at_load(Self::STEADY_LOSSES);
        let reactive = electricity * reactive_share(power_factor);
        Complex64::new(
            power * self.load + losses,
            reactive * at_load(Self::STEADY_REACTIVE),
        )
    }
}

/// A piece of equipment that tells itself how much power it uses, for example an air
/// handling unit with its fans, their drives and its controller.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    power: f64,
    power_factor: f64,
}

impl Machine {
    /// A machine that uses nothing yet.
    ///
    /// # Panics
    /// If the power factor is not above 0 and at most 1.
    pub fn new(power_factor: f64) -> Self {
        Self {
            power: 0.0,
            power_factor: share(above_zero(power_factor)),
        }
    }

    /// Sets what it uses, in W.
    ///
    /// # Panics
    /// If `power` is below zero.
    pub fn set_power(&mut self, power: f64) {
        self.power = zero_or_more(power);
    }
}

/// The lighting of a room or a floor, with electronics that keep its light steady.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    power: f64,
    power_factor: f64,
    level: f64,
}

impl Lighting {
    /// Lighting that is off. `power` is what it takes when it is fully on.
    ///
    /// # Panics
    /// If the power is not above zero, or if the power factor is not above 0 and at
    /// most 1.
    pub fn new(power: f64, power_factor: f64) -> Self {
        Self {
            power: above_zero(power),
            power_factor: share(above_zero(power_factor)),
            level: 0.0,
        }
    }

    /// Sets the share of its full power that it takes.
    ///
    /// # Panics
    /// If `level` is not from 0 to 1.
    pub fn set_level(&mut self, level: f64) {
        self.level = share(level);
    }
}

/// Everything that is plugged into the sockets of one circuit, such as computers.
#[derive(Clone, Debug, PartialEq)]
pub struct Sockets {
    power: f64,
    power_factor: f64,
}

impl Sockets {
    /// Sockets with nothing in them.
    ///
    /// # Panics
    /// If the power factor is not above 0 and at most 1.
    pub fn new(power_factor: f64) -> Self {
        Self {
            power: 0.0,
            power_factor: share(above_zero(power_factor)),
        }
    }

    /// Sets what is taken from them all together, in W.
    ///
    /// # Panics
    /// If `power` is below zero.
    pub fn set_power(&mut self, power: f64) {
        self.power = zero_or_more(power);
    }
}
