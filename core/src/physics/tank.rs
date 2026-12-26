//! Tanks of water. One or two circuits pass through a tank. They share the water, so one
//! can bring heat while the other takes it out, each with a flow of its own. The tank loses
//! heat to what is around it through its insulation.
//!
//! In a [`Tank`] the water is mixed: all of it has one temperature. Real tanks are often
//! warmer at the top. That is not included there, so it gives water that is a little cooler
//! than a real one of the same size would at first.
//!
//! A [`LayeredTank`] is warm at the top and cold at the bottom:
//!
//! ```text
//!    down, in  ──>┌───────────┐──> up, out
//!                 │   warm    │
//!                 ├───────────┤
//!                 │    ...    │   each layer is mixed
//!                 ├───────────┤
//!                 │   cold    │
//!   down, out  <──└───────────┘<── up, in
//! ```
//!
//! Where one circuit moves more water than the other, the rest passes through the layers.
//! Water that comes in colder than what is below it sinks and mixes with that. Not included:
//! the jet with which the water enters, and that water below 4 °C is lighter again.

use super::balance::{HeatReport, Side};
use super::media::{WATER_DENSITY, WATER_HEAT_CAPACITY, Water};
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

impl Flows {
    const NONE: Self = Self {
        water_in: 0.0,
        water_out: 0.0,
        lost: 0.0,
        lost_to: Side::Outside,
        brought: 0.0,
    };

    /// `stored` is the heat that the tank has now, in J.
    fn report(&self, part: impl Into<String>, stored: f64) -> HeatReport {
        HeatReport::new(part, stored)
            .heat_in(Side::Part, self.water_in)
            .heat_out(Side::Part, self.water_out)
            .heat_out(self.lost_to, self.lost)
            .heat_in(Side::Outside, self.brought)
    }
}

impl Tank {
    /// A tank with water of `temperature`, in °C.
    pub fn new(size: TankSize, temperature: f64) -> Self {
        Self {
            size,
            temperature,
            brought: 0.0,
            last: Flows::NONE,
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
        self.last.report(part, self.stored())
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

/// How many layers a [`LayeredTank`] has. More of them would keep the warm and the cold
/// water better apart than the inlets of a real tank do. Assumption.
pub const LAYERS: usize = 10;

/// Through still water, in W/(m·K).
const CONDUCTIVITY: f64 = 0.6;

/// What a tank with layers is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayeredTankSize {
    pub tank: TankSize,
    /// Of the water, in m.
    pub height: f64,
}

/// The water of one circuit that passes a [`LayeredTank`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Through {
    pub water: Water,
    /// Whether it enters at the bottom and leaves at the top, and not the other way.
    pub is_up: bool,
}

/// A tank with colder water below warmer water.
#[derive(Clone, Debug)]
pub struct LayeredTank {
    size: LayeredTankSize,
    /// From the bottom to the top, in °C.
    layers: [f64; LAYERS],
    /// The heat that came with new water since the last step, in J.
    brought: f64,
    last: Flows,
}

keep!(LayeredTank: layers);

impl LayeredTank {
    /// A tank with water of `temperature` everywhere, in °C.
    pub fn new(size: LayeredTankSize, temperature: f64) -> Self {
        Self {
            size,
            layers: [temperature; LAYERS],
            brought: 0.0,
            last: Flows::NONE,
        }
    }

    /// Takes the place of `old`, as [`Tank::replace`] does.
    pub fn replace(&mut self, old: &Self) {
        self.layers = old.layers;
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// Of the water at `height`, as a share of the whole height from the bottom, in °C.
    pub fn temperature_at(&self, height: f64) -> f64 {
        let layer = (height.clamp(0.0, 1.0) * LAYERS as f64) as usize;
        self.layers[layer.min(LAYERS - 1)]
    }

    /// The heat that it lost to its surroundings in the last step, in W.
    pub fn heat_lost(&self) -> f64 {
        self.last.lost
    }

    /// Moves one step with the water that enters from each circuit. Returns the
    /// temperatures at which water leaves at the bottom and at the top, in °C.
    ///
    /// The temperatures at the end of the step are solved together from those before
    /// (implicit Euler), so heat adds up exactly at any flow. Layers that are then warmer
    /// than the one above them mix with it.
    pub fn step(&mut self, entering: &[Through], around: Surroundings) -> (f64, f64) {
        let [up, down] = [true, false].map(|is_up| {
            let circuits = entering.iter().filter(|it| it.is_up == is_up);
            circuits.fold((0.0, 0.0), |(flow, heat), it| {
                (flow + it.water.capacity_flow(), heat + it.water.heat())
            })
        });
        let keep = self.layer_heat_capacity() / STEP.as_secs_f64();
        let loss = self.size.tank.heat_loss / LAYERS as f64;
        // What the circuits do not carry on themselves passes from layer to layer.
        let rising = (up.0 - down.0).max(0.0);
        let sinking = (down.0 - up.0).max(0.0);
        let exchanged = self.conductance();

        // Each layer in turn, as `own * T = known + from_above * T of the one above`.
        let mut solved = [(0.0, 0.0); LAYERS];
        for (index, before) in self.layers.iter().enumerate() {
            let (is_bottom, is_top) = (index == 0, index == LAYERS - 1);
            let mut own = keep + loss;
            let mut known = keep * before + loss * around.temperature;
            if is_bottom {
                own += down.0;
                known += up.1;
            } else {
                own += sinking + exchanged;
                let (share, rest) = solved[index - 1];
                let from_below = rising + exchanged;
                own -= from_below * share;
                known += from_below * rest;
            }
            let from_above = if is_top {
                own += up.0;
                known += down.1;
                0.0
            } else {
                own += rising + exchanged;
                sinking + exchanged
            };
            solved[index] = (from_above / own, known / own);
        }
        let mut above = 0.0;
        for (layer, (share, rest)) in self.layers.iter_mut().zip(solved).rev() {
            above = share * above + rest;
            *layer = above;
        }

        let (bottom, top) = (self.layers[0], self.layers[LAYERS - 1]);
        let mean = self.layers.iter().sum::<f64>() / LAYERS as f64;
        self.last = Flows {
            water_in: up.1 + down.1,
            water_out: down.0 * bottom + up.0 * top,
            lost: self.size.tank.heat_loss * (mean - around.temperature),
            lost_to: around.side,
            brought: self.brought / STEP.as_secs_f64(),
        };
        self.brought = 0.0;
        self.turn_over();
        (bottom, top)
    }

    /// Mixes the layers that are warmer than what is above them, and no others.
    fn turn_over(&mut self) {
        // Groups of layers that are mixed, each with its number of layers.
        let mut mixed: Vec<(f64, usize)> = Vec::with_capacity(LAYERS);
        for layer in self.layers {
            let mut group = (layer, 1);
            while let Some((below, count)) = mixed.pop_if(|(below, _)| *below > group.0) {
                let all = count + group.1;
                let heat = below * count as f64 + group.0 * group.1 as f64;
                group = (heat / all as f64, all);
            }
            mixed.push(group);
        }
        let layers = mixed
            .into_iter()
            .flat_map(|(temperature, count)| std::iter::repeat_n(temperature, count));
        for (layer, temperature) in self.layers.iter_mut().zip(layers) {
            *layer = temperature;
        }
    }

    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        self.last.report(part, self.stored())
    }

    /// Between the middles of two layers, in W/K.
    fn conductance(&self) -> f64 {
        let area = self.size.tank.water_mass / WATER_DENSITY / self.size.height;
        CONDUCTIVITY * area / (self.size.height / LAYERS as f64)
    }

    /// J/K.
    fn layer_heat_capacity(&self) -> f64 {
        self.size.tank.water_mass * WATER_HEAT_CAPACITY / LAYERS as f64
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        self.layer_heat_capacity() * self.layers.iter().sum::<f64>()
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

    const LAYERED: LayeredTankSize = LayeredTankSize {
        tank: TankSize {
            water_mass: 500.0,
            heat_loss: 0.0,
        },
        height: 1.5,
    };

    fn through(is_up: bool, flow: f64, temperature: f64) -> Through {
        Through {
            water: Water { flow, temperature },
            is_up,
        }
    }

    /// Cold water fills it from below, and the warm water leaves first.
    #[test]
    fn cold_water_from_below_pushes_the_warm_water_out() {
        let mut tank = LayeredTank::new(LAYERED, 18.0);
        let mut taken_out = 0.0;
        // Half of what it takes to fill it.
        for _ in 0..1000 {
            let (_, top) = tank.step(&[through(true, 0.5, 14.0)], around(18.0));
            taken_out += top / 1000.0;
        }
        assert!(tank.temperature_at(0.0) < 14.1);
        assert!(tank.temperature_at(1.0) > 17.5);
        // A mixed tank would have given 16.4 °C by now, and 17.1 °C on average.
        assert!(taken_out > 17.9, "{taken_out} °C");
        let mean = tank.layers.iter().sum::<f64>() / LAYERS as f64;
        // As much cold as came in, less what has left.
        let expected = 18.0 - 0.5 * (4.0 - (18.0 - taken_out));
        assert!((mean - expected).abs() < 1e-9, "{mean} °C");
    }

    /// The difference between the two circuits goes through the layers.
    #[test]
    fn two_circuits_share_the_layers() {
        let mut tank = LayeredTank::new(LAYERED, 16.0);
        let circuits = [through(true, 0.6, 14.0), through(false, 0.4, 18.0)];
        let mut leaving = (0.0, 0.0);
        for _ in 0..100_000 {
            leaving = tank.step(&circuits, around(16.0));
        }
        let (bottom, top) = leaving;
        assert!((bottom - 14.0).abs() < 0.01, "{bottom} °C");
        // 0.4 of the 0.6 kg/s that leave at the top are warm.
        let expected = (0.4 * 18.0 + 0.2 * 14.0) / 0.6;
        assert!((top - expected).abs() < 0.01, "{top} °C");
    }

    #[test]
    fn water_that_is_warmer_than_what_is_above_it_mixes_with_that() {
        let mut tank = LayeredTank::new(LAYERED, 14.0);
        // Warm water from below, as when a chiller has stopped and its pump has not.
        for _ in 0..200 {
            tank.step(&[through(true, 0.5, 18.0)], around(14.0));
        }
        let layers = tank.layers;
        assert!(layers.windows(2).all(|it| it[0] <= it[1] + 1e-9));
        assert!(tank.temperature_at(1.0) - tank.temperature_at(0.0) < 0.1);
    }

    /// Still water carries heat so badly that the layers last for days.
    #[test]
    fn layers_last_in_still_water() {
        let mut tank = LayeredTank::new(LAYERED, 14.0);
        for _ in 0..1000 {
            tank.step(&[through(false, 0.5, 18.0)], around(16.0));
        }
        let before = tank.temperature_at(1.0) - tank.temperature_at(0.0);
        for _ in 0..2 * 3600 * 12 {
            tank.step(&[], around(16.0));
        }
        let after = tank.temperature_at(1.0) - tank.temperature_at(0.0);
        assert!(
            before > 3.5 && after > 0.7 * before,
            "{before} K, {after} K"
        );
    }
}
