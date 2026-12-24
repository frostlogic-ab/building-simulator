//! Windows: glass and frames, which let heat through and store almost nothing.
//!
//! The glass is calculated as in EN 673, for upright windows.

use crate::model::construction::{Gap, Gas, WindowType};
use crate::model::room::Window;

use super::OUTDOOR_RESISTANCE;
use super::surface::{EMISSIVITY, Material, RADIATION, Surface};
use super::wall::{Store, Wall};

/// Surface resistance indoors in m²·K/W (ISO 6946). It is part of the U-value of
/// a frame.
const INDOOR_RESISTANCE: f64 = 0.13;
/// Mean temperature of the gaps in K (EN 673).
const GAP_TEMPERATURE: f64 = 283.0;
/// Temperature difference over all gaps together in K (EN 673).
const GAPS_DIFFERENCE: f64 = 15.0;

/// Of glass, in J/(m³·K) (EN 572: 2500 kg/m³ and 720 J/(kg·K)).
const GLASS_CAPACITY: f64 = 2500.0 * 720.0;

/// All windows in one side of a room, added up.
#[derive(Default)]
pub struct Windows {
    glass: Pane,
    frame: Pane,
}

#[derive(Default)]
struct Pane {
    /// In m².
    area: f64,
    /// Area times emissivity towards the room, in m².
    emitting: f64,
    /// From the surface in the room to the outdoor air, in W/K.
    to_outdoors: f64,
    /// From the surface in the room to the one in the next room, in W/K.
    to_next_room: f64,
    /// Heat stored in the panes, in J/K. Only windows between rooms count it.
    capacity: f64,
}

/// What is on the other side of a window.
#[derive(Clone, Copy, PartialEq)]
pub enum Behind {
    Outdoors,
    SameTemperature,
    NextRoom,
}

impl Pane {
    /// `outwards` and `across` are the resistances to the outdoor air and to the
    /// surface in the next room, in m²·K/W, and `capacity` is in J/(m²·K).
    fn add(&mut self, area: f64, emissivity: f64, outwards: f64, across: f64, capacity: f64) {
        self.area += area;
        self.emitting += area * emissivity;
        self.to_outdoors += area / outwards;
        self.to_next_room += area / across;
        self.capacity += area * capacity;
    }

    fn surface(
        &self,
        side: &'static str,
        material: Material,
        behind: Behind,
        temperature: f64,
    ) -> Option<Surface> {
        let to_outdoors = match behind {
            Behind::Outdoors => self.to_outdoors,
            Behind::SameTemperature | Behind::NextRoom => 0.0,
        };
        (self.area > 0.0).then(|| {
            let emissivity = self.emitting / self.area;
            if behind == Behind::NextRoom {
                let half = self.half();
                return Surface::of_part(side, material, self.area, emissivity, &half, temperature);
            }
            Surface::without_store(
                side,
                material,
                self.area,
                emissivity,
                to_outdoors,
                temperature,
            )
        })
    }

    /// The half of a window between two rooms that belongs to one of them, with its
    /// heat stored in the middle.
    fn half(&self) -> Wall {
        let quarter = self.area / self.to_next_room / 4.0;
        Wall {
            stores: vec![Store {
                resistance: quarter,
                capacity: self.capacity / self.area / 2.0,
            }],
            to_outdoors: None,
            to_next_part: Some(quarter),
        }
    }
}

impl Windows {
    /// # Panics
    /// If the type of a window is not in `types`.
    pub fn of(windows: &[Window], types: &[WindowType]) -> Self {
        let mut sum = Self::default();
        for window in windows {
            let kind = types
                .iter()
                .find(|it| it.id == window.window_type)
                .expect("a building has the window types of its rooms");
            let area = window.width_m * window.height_m;
            let frame_area = area * kind.frame.area_share;
            let inside = kind.panes.last().expect("a window has a pane");
            let glass = glass_resistance(kind);
            let panes: f64 = kind.panes.iter().map(|it| it.thickness_m).sum();
            let capacity = panes * GLASS_CAPACITY;
            sum.glass.add(
                area - frame_area,
                inside.emissivity_inside,
                glass + OUTDOOR_RESISTANCE,
                glass,
                capacity,
            );
            // A frame is never better than the still air outside it. Assumption: it
            // stores as much heat as the glass.
            let frame = 1.0 / kind.frame.u_value_w_m2k - INDOOR_RESISTANCE;
            sum.frame.add(
                frame_area,
                EMISSIVITY,
                frame.max(OUTDOOR_RESISTANCE),
                (frame - OUTDOOR_RESISTANCE).max(OUTDOOR_RESISTANCE),
                capacity,
            );
        }
        sum
    }

    /// Glass and frames together, in m².
    pub fn area(&self) -> f64 {
        self.glass.area + self.frame.area
    }

    /// The surfaces in the room. No heat passes through them if it is as warm on the
    /// other side.
    pub fn surfaces(
        &self,
        side: &'static str,
        behind: Behind,
        temperature: f64,
    ) -> impl Iterator<Item = Surface> {
        let surface = |pane: &Pane, material| pane.surface(side, material, behind, temperature);
        [
            surface(&self.glass, Material::Glass),
            surface(&self.frame, Material::Frame),
        ]
        .into_iter()
        .flatten()
    }
}

/// From the outer surface of the glass to the inner one, in m²·K/W.
fn glass_resistance(window: &WindowType) -> f64 {
    let panes = window.panes.iter();
    let panes: f64 = panes.map(|it| it.thickness_m / it.conductivity_w_mk).sum();

    // Each gap gets its share of the temperature difference, and the shares
    // depend on the resistances. EN 673 repeats this until it settles.
    let count = window.gaps.len();
    let mut gaps = vec![1.0; count];
    for _ in 0..20 {
        let total: f64 = gaps.iter().sum();
        for (index, gap) in window.gaps.iter().enumerate() {
            let difference = GAPS_DIFFERENCE * gaps[index] / total;
            let outer = window.panes[index].emissivity_inside;
            let inner = window.panes[index + 1].emissivity_outside;
            let radiation =
                4.0 * RADIATION * GAP_TEMPERATURE.powi(3) / (1.0 / outer + 1.0 / inner - 1.0);
            gaps[index] = 1.0 / (radiation + gas_conductance(gap, difference));
        }
    }
    panes + gaps.iter().sum::<f64>()
}

/// Through the gas of an upright gap by conduction and convection, in W/(m²·K).
fn gas_conductance(gap: &Gap, difference: f64) -> f64 {
    let gas = Properties::of(gap.gas).mixed(Properties::of(Gas::Air), gap.gas_share);
    let grashof = 9.81 * gap.thickness_m.powi(3) * difference * gas.density.powi(2)
        / (GAP_TEMPERATURE * gas.viscosity.powi(2));
    let prandtl = gas.viscosity * gas.heat_capacity / gas.conductivity;
    let nusselt = (0.035 * (grashof * prandtl).powf(0.38)).max(1.0);
    nusselt * gas.conductivity / gap.thickness_m
}

/// A gas at 10 °C.
struct Properties {
    /// kg/m³
    density: f64,
    /// kg/(m·s)
    viscosity: f64,
    /// W/(m·K)
    conductivity: f64,
    /// J/(kg·K)
    heat_capacity: f64,
}

impl Properties {
    /// From the table in EN 673.
    fn of(gas: Gas) -> Self {
        let [density, viscosity, conductivity, heat_capacity] = match gas {
            Gas::Air => [1.232, 1.761e-5, 2.496e-2, 1008.0],
            Gas::Argon => [1.699, 2.164e-5, 1.684e-2, 519.0],
            Gas::Krypton => [3.560, 2.400e-5, 0.900e-2, 245.0],
        };
        Self {
            density,
            viscosity,
            conductivity,
            heat_capacity,
        }
    }

    /// `share` of this gas, and the rest of `other`.
    fn mixed(self, other: Self, share: f64) -> Self {
        let mix = |one: f64, two: f64| share * one + (1.0 - share) * two;
        Self {
            density: mix(self.density, other.density),
            viscosity: mix(self.viscosity, other.viscosity),
            conductivity: mix(self.conductivity, other.conductivity),
            heat_capacity: mix(self.heat_capacity, other.heat_capacity),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::equipment::library;
    use crate::model::file::load;

    #[test]
    fn the_triple_glazing_has_the_u_value_of_its_hand_calculation() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room");
        let building = load(Path::new(folder), &library()).expect("a valid building");
        let resistance = glass_resistance(&building.window_types()[0]);
        let u_value = 1.0 / (INDOOR_RESISTANCE + resistance + OUTDOOR_RESISTANCE);
        // The building file says 0.56 W/(m²·K), next to the emissivity.
        assert!((u_value - 0.56).abs() < 0.01, "{u_value}");
    }
}
