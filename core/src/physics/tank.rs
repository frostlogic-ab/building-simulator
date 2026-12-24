//! A tank of water that is mixed: all of it has one temperature.
//!
//! One or two circuits pass through it. They share the water, so one can bring heat
//! while the other takes it out, each with a flow of its own. The tank loses heat
//! to what is around it through its insulation.
//!
//! Real tanks are often warmer at the top. That is not included, so this one gives
//! water that is a little cooler than a real one of the same size would at first.

use super::balance::{HeatReport, Side};
use super::media::{WATER_HEAT_CAPACITY, Water};
use super::water_network::Surroundings;
use crate::clock::STEP;
use crate::model::moment::keep;

/// What a tank is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankSize {
    /// The water in it, in kg.
    pub water_mass: f64,
    /// Through the insulation, in W/K.
    pub heat_loss: f64,
}

#[derive(Clone, Debug)]
pub struct Tank {
    size: TankSize,
    /// °C.
    temperature: f64,
    /// The heat that came with new water since the last step, in J.
    brought: f64,
    last: Flows,
}

keep!(Tank: temperature);

/// The last step, in W.
#[derive(Clone, Copy, Debug)]
struct Flows {
    water_in: f64,
    water_out: f64,
    lost: f64,
    lost_to: Side,
    brought: f64,
}

impl Tank {
    /// A tank with water of `temperature`, in °C.
    pub fn new(size: TankSize, temperature: f64) -> Self {
        Self {
            size,
            temperature,
            brought: 0.0,
            last: Flows {
                water_in: 0.0,
                water_out: 0.0,
                lost: 0.0,
                lost_to: Side::Outside,
                brought: 0.0,
            },
        }
    }

    /// Takes the place of `old`, and continues with its temperature. More or less water
    /// brings heat or takes it away. The next report counts that as heat from outside
    /// the building.
    pub fn replace(&mut self, old: &Self) {
        self.temperature = old.temperature;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// Of all water in it, and so of the water that leaves, in °C.
    pub fn temperature(&self) -> f64 {
        self.temperature
    }

    /// The heat that it lost to its surroundings in the last step, in W.
    pub fn heat_lost(&self) -> f64 {
        self.last.lost
    }

    /// Moves one step with the water that enters from each circuit, and returns the
    /// temperature at which it leaves, in °C.
    ///
    /// The temperature at the end of the step is solved from that before (implicit
    /// Euler), so heat adds up exactly.
    pub fn step(&mut self, entering: &[Water], around: Surroundings) -> f64 {
        let keep = self.heat_capacity() / STEP.as_secs_f64();
        let loss = self.size.heat_loss;
        let flow: f64 = entering.iter().map(|it| it.capacity_flow()).sum();
        let water_in: f64 = entering.iter().map(|it| it.heat()).sum();
        let heat = keep * self.temperature + water_in + loss * around.temperature;
        self.temperature = heat / (keep + flow + loss);
        self.last = Flows {
            water_in,
            water_out: flow * self.temperature,
            lost: loss * (self.temperature - around.temperature),
            lost_to: around.side,
            brought: self.brought / STEP.as_secs_f64(),
        };
        self.brought = 0.0;
        self.temperature
    }

    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        HeatReport::new(part, self.stored())
            .heat_in(Side::Part, self.last.water_in)
            .heat_out(Side::Part, self.last.water_out)
            .heat_out(self.last.lost_to, self.last.lost)
            .heat_in(Side::Outside, self.last.brought)
    }

    /// J/K.
    fn heat_capacity(&self) -> f64 {
        self.size.water_mass * WATER_HEAT_CAPACITY
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        self.heat_capacity() * self.temperature
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: TankSize = TankSize {
        water_mass: 100.0,
        heat_loss: 2.0,
    };

    fn around(temperature: f64) -> Surroundings {
        Surroundings {
            temperature,
            side: Side::Outside,
        }
    }

    /// A mixed tank comes closer to what enters as e^(−t·flow/mass).
    #[test]
    fn it_warms_as_a_mixed_tank_does() {
        let insulated = TankSize {
            heat_loss: 0.0,
            ..SIZE
        };
        let mut tank = Tank::new(insulated, 20.0);
        let water = Water {
            flow: 0.1,
            temperature: 60.0,
        };
        // As long as it takes to fill it once.
        for _ in 0..2000 {
            tank.step(&[water], around(20.0));
        }
        let expected = 60.0 - 40.0 * f64::exp(-1.0);
        assert!((tank.temperature() - expected).abs() < 0.01);
    }

    #[test]
    fn two_circuits_meet_in_the_middle() {
        let mut tank = Tank::new(SIZE, 20.0);
        let water = |temperature| Water {
            flow: 0.2,
            temperature,
        };
        for _ in 0..20_000 {
            tank.step(&[water(60.0), water(30.0)], around(45.0));
        }
        assert!((tank.temperature() - 45.0).abs() < 1e-6);
    }

    #[test]
    fn it_cools_through_its_insulation() {
        let mut tank = Tank::new(SIZE, 60.0);
        for _ in 0..7200 {
            tank.step(&[], around(20.0));
        }
        let hours = SIZE.water_mass * WATER_HEAT_CAPACITY / SIZE.heat_loss / 3600.0;
        let expected = 20.0 + 40.0 * f64::exp(-1.0 / hours);
        assert!((tank.temperature() - expected).abs() < 1e-3);
    }
}
