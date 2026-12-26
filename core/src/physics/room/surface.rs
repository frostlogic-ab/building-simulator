//! One surface of a room and what lies behind it.

use std::time::Duration;

use serde_json::{Value as Json, json};

use crate::clock::STEP;
use crate::model::moment::{Keep, Stored, field};

use super::wall::Wall;

/// Stefan–Boltzmann constant in W/(m²·K⁴).
pub const RADIATION: f64 = 5.670_374_419e-8;
/// 0 °C in K.
const ZERO_CELSIUS: f64 = 273.15;
/// The share of heat radiation that walls, floors, ceilings and window frames
/// give off. The default of the Modelica Buildings Library.
pub const EMISSIVITY: f64 = 0.9;
/// Air in a room is never quite still. Below this difference to a surface, in K,
/// the heat transfer gets no weaker.
const LEAST_DIFFERENCE: f64 = 0.1;

/// The temperature of one surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceTemperature {
    /// The side of the room, as in the building file: `floor`, `ceiling`,
    /// `north`, `east`, `south` or `west`.
    pub side: &'static str,
    pub material: Material,
    /// In °C.
    pub temperature: f64,
}

/// What a surface belongs to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Material {
    /// The wall, floor or ceiling itself.
    Wall,
    /// The glass of all windows in the side.
    Glass,
    /// The frames of all windows in the side.
    Frame,
}

/// A surface. It stores nothing itself.
#[derive(Clone, Debug)]
pub struct Surface {
    state: SurfaceTemperature,
    /// In m².
    area: f64,
    emissivity: f64,
    /// From the surface outwards.
    nodes: Vec<Node>,
    /// From the last node, or from the surface, to the outdoor air in W/K.
    to_outdoors: f64,
    /// The temperature that is there in place of the outdoor air, in °C.
    space: Option<f64>,
    /// From the last node to the part of the wall that belongs to the next room, in
    /// W/K. 0 if there is none.
    to_next_part: f64,
    /// Heat that enters the last node from there in the step that is taken, in W.
    from_next_part: f64,
    /// In the step that is taken.
    links: Links,
}

/// A store in the wall behind a surface.
#[derive(Clone, Copy, Debug)]
struct Node {
    /// From the node before, or from the surface, in W/K.
    conductance: f64,
    /// In J/K.
    capacity: f64,
    /// In °C.
    temperature: f64,
    /// The node's own heat and everything behind it, in the step that is taken.
    own: Behind,
}

impl Keep for Surface {
    fn save(&self) -> Json {
        let nodes: Vec<_> = self.nodes.iter().map(|it| it.temperature).collect();
        json!({
            "temperature": self.state.temperature.store(),
            "nodes": nodes.store(),
        })
    }

    /// `None` when the wall has other layers now, and so other stores.
    fn restore(&mut self, saved: &Json) -> Option<()> {
        let temperature = field(saved, "temperature")?;
        let nodes: Vec<f64> = field(saved, "nodes")?;
        if nodes.len() != self.nodes.len() {
            return None;
        }
        self.state.temperature = temperature;
        for (node, temperature) in self.nodes.iter_mut().zip(nodes) {
            node.temperature = temperature;
        }
        Some(())
    }
}

/// What lies behind a point, as seen from there: `heat - conductance *
/// temperature` flows to it, in W, if it has that temperature.
#[derive(Clone, Copy, Debug, Default)]
pub struct Behind {
    pub conductance: f64,
    pub heat: f64,
}

/// What a surface exchanges heat with.
#[derive(Clone, Copy, Debug, Default)]
pub struct Links {
    /// In W/K.
    pub to_air: f64,
    /// In W/K.
    pub to_radiant: f64,
    pub behind: Behind,
}

impl Surface {
    pub fn of_wall(side: &'static str, area: f64, wall: &Wall, temperature: f64) -> Self {
        Self::of_part(side, Material::Wall, area, EMISSIVITY, wall, temperature)
    }

    /// Of anything that stores heat as a wall does.
    pub fn of_part(
        side: &'static str,
        material: Material,
        area: f64,
        emissivity: f64,
        wall: &Wall,
        temperature: f64,
    ) -> Self {
        let to_outdoors = wall.to_outdoors.map_or(0.0, |it| area / it);
        let mut surface =
            Self::without_store(side, material, area, emissivity, to_outdoors, temperature);
        let nodes = wall.stores.iter().map(|store| Node {
            conductance: area / store.resistance,
            capacity: area * store.capacity,
            temperature,
            own: Behind::default(),
        });
        surface.nodes = nodes.collect();
        surface.to_next_part = wall.to_next_part.map_or(0.0, |it| area / it);
        surface
    }

    /// `to_outdoors` is from the surface to the outdoor air in W/K.
    pub fn without_store(
        side: &'static str,
        material: Material,
        area: f64,
        emissivity: f64,
        to_outdoors: f64,
        temperature: f64,
    ) -> Self {
        Self {
            state: SurfaceTemperature {
                side,
                material,
                temperature,
            },
            area,
            emissivity,
            nodes: Vec::new(),
            to_outdoors,
            space: None,
            to_next_part: 0.0,
            from_next_part: 0.0,
            links: Links::default(),
        }
    }

    /// The same surface with a space of this temperature behind it, in °C, and not the
    /// outdoor air.
    #[must_use]
    pub fn to_space(mut self, temperature: f64) -> Self {
        self.space = Some(temperature);
        self
    }

    /// Unique in its room, for example `north wall`.
    pub fn name(&self) -> String {
        let material = match self.state.material {
            Material::Wall => "wall",
            Material::Glass => "glass",
            Material::Frame => "frame",
        };
        format!("{} {material}", self.state.side)
    }

    pub fn area(&self) -> f64 {
        self.area
    }

    pub fn temperature(&self) -> SurfaceTemperature {
        self.state
    }

    /// Begins a step of this length, with the temperatures of the room before it and
    /// the outdoor temperature during it.
    pub fn links(&mut self, step: Duration, air: f64, radiant: f64, outdoor: f64) -> Links {
        let outdoor = self.space.unwrap_or(outdoor);
        let mut behind = Behind {
            conductance: self.to_outdoors,
            heat: self.to_outdoors * outdoor + self.from_next_part,
        };
        for node in self.nodes.iter_mut().rev() {
            let store = node.capacity / step.as_secs_f64();
            node.own = Behind {
                conductance: behind.conductance + store,
                heat: behind.heat + store * node.temperature,
            };
            // The same through the resistance in front of the node.
            let share = node.conductance / (node.conductance + node.own.conductance);
            behind = Behind {
                conductance: node.own.conductance * share,
                heat: node.own.heat * share,
            };
        }
        self.links = Links {
            to_air: self.area * self.convection(air),
            to_radiant: self.area * self.radiation(radiant),
            behind,
        };
        self.links
    }

    /// Ends the step, with the temperatures of the room after it.
    pub fn follow(&mut self, air: f64, radiant: f64) {
        let Links {
            to_air,
            to_radiant,
            behind,
        } = self.links;
        let mut before = (to_air * air + to_radiant * radiant + behind.heat)
            / (to_air + to_radiant + behind.conductance);
        self.state.temperature = before;
        for node in &mut self.nodes {
            before = (node.conductance * before + node.own.heat)
                / (node.conductance + node.own.conductance);
            node.temperature = before;
        }
    }

    /// Heat that enters from the outdoor air, or from the space in its place, in W.
    pub fn heat_from_outdoors(&self, outdoor: f64) -> f64 {
        let outdoor = self.space.unwrap_or(outdoor);
        let last = self.nodes.last();
        let last = last.map_or(self.state.temperature, |it| it.temperature);
        self.to_outdoors * (outdoor - last)
    }

    /// Heat that enters from the part of the next room, in W.
    pub fn heat_from_next_part(&self) -> f64 {
        self.from_next_part
    }

    /// Lets heat pass between the two parts of one wall during the next step.
    ///
    /// What leaves one part enters the other, to the last digit. It follows from the
    /// temperatures of the two nearest stores before the step. As if these two stood
    /// alone, it can bring them to the same temperature in one step and no further, so
    /// a thin sheet of metal cannot make them swing.
    pub fn exchange(&mut self, other: &mut Self) {
        let (Some(here), Some(there)) = (self.nodes.last(), other.nodes.last()) else {
            return;
        };
        let resistance = 1.0 / self.to_next_part + 1.0 / other.to_next_part;
        let limit = STEP.as_secs_f64() * (1.0 / here.capacity + 1.0 / there.capacity);
        let heat = (there.temperature - here.temperature) / (resistance + limit);
        self.from_next_part = heat;
        other.from_next_part = -heat;
    }

    /// Heat stored, in J, counted from 0 °C.
    pub fn stored(&self) -> f64 {
        let nodes = self.nodes.iter();
        nodes.map(|it| it.capacity * it.temperature).sum()
    }

    /// Between the surface and the air, in W/(m²·K). Warm air rises, so it
    /// grows with the difference, and is stronger above a warm floor and below a
    /// cold ceiling. From the Modelica Buildings Library, see [`super`].
    fn convection(&self, air: f64) -> f64 {
        let warmer = self.state.temperature - air;
        let factor = match self.state.side {
            "floor" if warmer > 0.0 => 1.51,
            "floor" => 0.76,
            "ceiling" if warmer > 0.0 => 0.76,
            "ceiling" => 1.51,
            _ => 1.3,
        };
        factor * warmer.abs().max(LEAST_DIFFERENCE).cbrt()
    }

    /// Between the surface and all others together, in W/(m²·K). Each surface
    /// sees the others in proportion to their areas.
    fn radiation(&self, radiant: f64) -> f64 {
        let mean = (self.state.temperature + radiant) / 2.0 + ZERO_CELSIUS;
        4.0 * self.emissivity * RADIATION * mean.powi(3)
    }
}
