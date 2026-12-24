//! A pipe, with the water on its way through it.

use std::collections::VecDeque;

use serde_json::Value as Json;

use crate::clock::STEP;
use crate::model::moment::{Keep, Stored, stored};
use crate::physics::balance::{HeatReport, Side};
use crate::physics::media::{WATER_DENSITY, WATER_HEAT_CAPACITY, Water};
use crate::physics::network::Loss;
use crate::physics::network::losses::{WATER, above_zero, circle};
use crate::physics::water_network::Surroundings;

/// A straight, insulated pipe that is full of water.
///
/// The water moves through it as a row of plugs that do not mix, so a change of the
/// temperature reaches the other end when the volume of the pipe has passed. On the
/// way it loses heat to what is around the pipe.
///
/// Not included: bends, which are not in the building model, and the heat that the
/// metal holds. In a thin-walled copper pipe of 16 mm that is about a fifth of what
/// the water holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Pipe {
    length: f64,
    diameter: f64,
    /// The share of the temperature difference that is left after a step.
    left_after_step: f64,
    /// From the start to the end of the pipe. Together they always fill it.
    plugs: VecDeque<Plug>,
    /// Whether water has left that is not replaced yet.
    has_drawn: bool,
    pub(super) surroundings: Surroundings,
    /// The heat that came with new water since the last step, in J.
    brought: f64,
    last: Heat,
}

/// Water of one temperature that fills a part of a pipe.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plug {
    /// kg.
    mass: f64,
    /// °C.
    temperature: f64,
}

/// What passed in the last step, in W.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Heat {
    water_in: f64,
    water_out: f64,
    lost: f64,
    brought: f64,
}

impl Pipe {
    /// Of drawn steel or copper, in m. Assumption.
    const ROUGHNESS: f64 = 1e-5;
    /// Of the insulation, in W/(m·K). Assumption: mineral wool.
    const INSULATION: f64 = 0.037;
    /// From the insulation to the air, in W/(m²·K). Assumption: indoors.
    const SURFACE: f64 = 10.0;

    /// Water that comes this close to that before it joins it, in K. Without this,
    /// each step would add a plug.
    const SAME: f64 = 0.01;
    /// With more plugs than this, the two that differ least are mixed.
    const MOST_PLUGS: usize = 100;

    /// `length` and `diameter` are in m. Its water has `temperature`, in °C.
    ///
    /// # Panics
    /// If a size is not above zero.
    pub fn new(length: f64, diameter: f64, temperature: f64) -> Self {
        let mass = above_zero(length) * circle(above_zero(diameter)) * WATER_DENSITY;
        let heat_capacity = mass * WATER_HEAT_CAPACITY;
        let conductance = length * Self::conductance_per_metre(diameter);
        Self {
            length,
            diameter,
            left_after_step: (-conductance * STEP.as_secs_f64() / heat_capacity).exp(),
            plugs: [Plug { mass, temperature }].into(),
            has_drawn: false,
            surroundings: Surroundings::default(),
            brought: 0.0,
            last: Heat::default(),
        }
    }

    /// From the water to the surroundings, in W/(m·K).
    fn conductance_per_metre(diameter: f64) -> f64 {
        // Assumption: as thick as the pipe is wide, but from 20 to 100 mm. That is
        // close to what energy rules ask for.
        let insulated = diameter + 2.0 * diameter.clamp(0.02, 0.1);
        let circle = std::f64::consts::TAU;
        let insulation = (insulated / diameter).ln() / (circle * Self::INSULATION);
        let surface = 2.0 / (circle * insulated * Self::SURFACE);
        1.0 / (insulation + surface)
    }

    /// Takes the place of `old`, and continues with its water. If the volume
    /// differs, the next report counts the heat of the difference as heat from
    /// outside the building.
    pub fn replace(&mut self, old: &Self) {
        let share = self.volume() / old.volume();
        self.plugs.clone_from(&old.plugs);
        for plug in &mut self.plugs {
            plug.mass *= share;
        }
        self.last = old.last;
        self.brought = old.brought + (self.stored() - old.stored());
    }

    /// To compare it with that of another pipe. It is not from the masses, which are rounded
    /// sums.
    fn volume(&self) -> f64 {
        self.length * self.diameter * self.diameter
    }

    /// The water in it, in kg.
    pub fn mass(&self) -> f64 {
        self.plugs.iter().map(|it| it.mass).sum()
    }

    /// On average, in °C.
    pub fn temperature(&self) -> f64 {
        self.stored() / (self.mass() * WATER_HEAT_CAPACITY)
    }

    /// The heat that it gave to its surroundings in the last step, in W.
    pub fn heat_lost(&self) -> f64 {
        self.last.lost
    }

    pub fn heat_report(&self, name: impl Into<String>) -> HeatReport {
        HeatReport::new(name, self.stored())
            .heat_in(Side::Part, self.last.water_in)
            .heat_out(Side::Part, self.last.water_out)
            .heat_out(self.surroundings.side, self.last.lost)
            .heat_in(Side::Outside, self.last.brought)
    }

    /// Counted from 0 °C, in J.
    fn stored(&self) -> f64 {
        let heat = |it: &Plug| it.mass * it.temperature;
        self.plugs.iter().map(heat).sum::<f64>() * WATER_HEAT_CAPACITY
    }

    pub(super) fn loss(&self, flow: f64) -> Loss {
        WATER.friction(self.length, self.diameter, Self::ROUGHNESS, flow)
    }

    /// The temperature of the water at the end, or at the start.
    pub(super) fn temperature_at(&self, is_end: bool) -> f64 {
        let plug = if is_end {
            self.plugs.back()
        } else {
            self.plugs.front()
        };
        plug.expect("a pipe is full").temperature
    }

    /// Whether the water that leaves in this step is in the pipe already. If not,
    /// some of it passes the whole pipe within the step.
    pub(super) fn holds(&self, flow: f64) -> bool {
        flow.abs() * STEP.as_secs_f64() < self.mass()
    }

    /// Takes out what leaves in this step, and returns its temperature. The pipe
    /// must hold it, and is not full until [`Self::fill`].
    pub(super) fn draw(&mut self, flow: f64) -> f64 {
        self.has_drawn = true;
        let mass = flow.abs() * STEP.as_secs_f64();
        let mut missing = mass;
        let mut heat = 0.0;
        while missing > 0.0 {
            let plug = if flow > 0.0 {
                self.plugs.back_mut()
            } else {
                self.plugs.front_mut()
            };
            // Only rounding can empty it.
            let Some(plug) = plug else { break };
            if plug.mass > missing {
                plug.mass -= missing;
                heat += missing * plug.temperature;
                missing = 0.0;
                break;
            }
            missing -= plug.mass;
            heat += plug.mass * plug.temperature;
            if flow > 0.0 {
                self.plugs.pop_back();
            } else {
                self.plugs.pop_front();
            }
        }
        let temperature = heat / (mass - missing);
        self.last.water_out = heat_of(flow, temperature);
        temperature
    }

    pub(super) fn has_drawn(&self) -> bool {
        self.has_drawn
    }

    /// Lets in as much as has left.
    pub(super) fn fill(&mut self, flow: f64, temperature: f64) {
        self.has_drawn = false;
        self.last.water_in = heat_of(flow, temperature);
        let mass = flow.abs() * STEP.as_secs_f64();
        let first = if flow > 0.0 {
            self.plugs.front_mut()
        } else {
            self.plugs.back_mut()
        };
        if let Some(first) = first.filter(|it| (it.temperature - temperature).abs() < Self::SAME) {
            *first = first.mixed_with(Plug { mass, temperature });
            return;
        }
        let plug = Plug { mass, temperature };
        if flow > 0.0 {
            self.plugs.push_front(plug);
        } else {
            self.plugs.push_back(plug);
        }
        if self.plugs.len() > Self::MOST_PLUGS {
            self.mix_the_most_alike();
        }
    }

    /// For a flow that the pipe does not hold: all its water leaves, and some of
    /// the water that enters follows at once. Returns the temperature of both.
    pub(super) fn flush(&mut self, flow: f64, temperature: f64) -> f64 {
        let passed = flow.abs() * STEP.as_secs_f64();
        let mass = self.mass();
        let own = self.temperature();
        self.plugs.clear();
        self.plugs.push_back(Plug { mass, temperature });
        let left = (mass * own + (passed - mass) * temperature) / passed;
        self.last.water_in = heat_of(flow, temperature);
        self.last.water_out = heat_of(flow, left);
        left
    }

    /// Ends the step: the water gives heat to the surroundings.
    pub(super) fn cool(&mut self, has_flow: bool) {
        if !has_flow {
            self.last.water_in = 0.0;
            self.last.water_out = 0.0;
        }
        let around = self.surroundings.temperature;
        let mut lost = 0.0;
        for plug in &mut self.plugs {
            let cooled = around + (plug.temperature - around) * self.left_after_step;
            lost += plug.mass * (plug.temperature - cooled);
            plug.temperature = cooled;
        }
        let second = STEP.as_secs_f64();
        self.last.lost = lost * WATER_HEAT_CAPACITY / second;
        self.last.brought = self.brought / second;
        self.brought = 0.0;
    }

    fn mix_the_most_alike(&mut self) {
        // By how much the heat moves when the two are mixed.
        let moved = |index: usize| {
            let (a, b) = (self.plugs[index], self.plugs[index + 1]);
            let difference = a.temperature - b.temperature;
            a.mass * b.mass / (a.mass + b.mass) * difference * difference
        };
        let pairs = (0..self.plugs.len() - 1).map(|index| (index, moved(index)));
        let least = pairs.min_by(|a, b| a.1.total_cmp(&b.1));
        let (index, _) = least.expect("there are many");
        let other = self.plugs.remove(index + 1).expect("it is there");
        self.plugs[index] = self.plugs[index].mixed_with(other);
    }
}

impl Plug {
    fn mixed_with(self, other: Self) -> Self {
        let mass = self.mass + other.mass;
        let heat = self.mass * self.temperature + other.mass * other.temperature;
        Self {
            mass,
            temperature: heat / mass,
        }
    }
}

stored!(Plug: mass, temperature);

/// The water in a pipe, and the volume that it filled.
struct Saved {
    volume: f64,
    plugs: VecDeque<Plug>,
}

stored!(Saved: volume, plugs);

impl Keep for Pipe {
    fn save(&self) -> Json {
        let saved = Saved {
            volume: self.volume(),
            plugs: self.plugs.clone(),
        };
        saved.store()
    }

    /// A pipe with another size is full of the same water.
    fn restore(&mut self, saved: &Json) -> Option<()> {
        let Saved { volume, mut plugs } = Saved::read(saved)?;
        let is_full = !plugs.is_empty() && plugs.iter().all(|it| it.mass > 0.0);
        if !is_full || volume <= 0.0 {
            return None;
        }
        let share = self.volume() / volume;
        for plug in &mut plugs {
            plug.mass *= share;
        }
        self.plugs = plugs;
        Some(())
    }
}

/// In W, whichever way the water flows.
fn heat_of(flow: f64, temperature: f64) -> f64 {
    let water = Water {
        flow: flow.abs(),
        temperature,
    };
    water.heat()
}
