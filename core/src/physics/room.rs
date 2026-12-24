//! The temperature of a room: its air, and every surface around it.
//!
//! The room is a network of resistances and stores, as in VDI 6007 and in the
//! reduced-order rooms of the Modelica Buildings Library:
//!
//! ```text
//! supply air ──► air ─────────┬── surface ── wall stores ── outdoor air   outside wall
//! part of the gains ──► air   ├── surface ── wall stores                  inner wall, floor, ceiling
//! the other part ─► radiation ┴── surface ───────────────── outdoor air   glass, frame
//! ```
//!
//! Every surface exchanges heat with the air, and by radiation with all others.
//!
//! The air is a store of its own. It is small, so it answers within minutes,
//! while the walls take days.
//!
//! It differs from VDI 6007 in two ways. Both bring it closer to the reference
//! model in `validation/`:
//!
//! - A wall has several stores, worked out layer by layer, and not one that is
//!   fitted to a period of a week. With one, the room is up to 0.6 °C off in the
//!   first hours after the heating is shut.
//! - Heat between a surface and the air grows with the temperature difference.
//!
//! # Credit
//!
//! The Modelica Buildings Library, version 14.0.0, is the source of:
//!
//! - the network, in `ThermalZones.ReducedOrder.RC`
//! - heat between a surface and the air, in `HeatTransfer.Convection.Functions.HeatFlux`
//! - how many stores a wall layer needs, in `HeatTransfer.Conduction`
//!
//! The equations are written anew here and no code is copied. Copyright (c)
//! 1998-2026 Modelica Association, International Building Performance Simulation
//! Association (IBPSA), The Regents of the University of California, through
//! Lawrence Berkeley National Laboratory, and contributors. It is under a
//! [BSD-type licence](https://github.com/lbl-srg/modelica-buildings/blob/v14.0.0/Buildings/legal.html).

mod surface;
mod wall;
mod window;

use serde_json::{Map, Value as Json, json};

use crate::clock::STEP;
use crate::model::Building;
use crate::model::moment::{Keep, Stored, field};
use crate::model::room::{self, Faces};

use super::balance::{HeatReport, Side};
use super::media::{AIR_DENSITY, AIR_HEAT_CAPACITY, Air};
use super::radiator::HeatToRoom;
use surface::{Links, Surface};
use wall::Wall;
use window::Windows;

pub use surface::{Material, SurfaceTemperature};

/// Between a surface outdoors and the air, in m²·K/W, for wind and radiation
/// together (ISO 6946).
const OUTDOOR_RESISTANCE: f64 = 0.04;

/// What acts on a room during one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inputs {
    pub outdoor: Outdoor,
    /// The air that is blown into the room. The same amount of room air leaves.
    /// Humidity has its place in [`Air`], once it is simulated.
    pub supply: Air,
    pub gains: Gains,
}

/// The weather outside the room. Sun has its place here, once it is simulated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outdoor {
    /// In °C.
    pub temperature: f64,
}

/// Heat given off in the room, in W. Moisture from people has its place here,
/// once it is simulated.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gains {
    pub people: f64,
    pub lighting: f64,
    /// Office equipment, such as computers.
    pub equipment: f64,
    /// Heaters, and pipes and pumps with warm water. They are parts of the building,
    /// and report the same heat themselves.
    pub heaters: f64,
    /// Radiators, which know themselves how much is radiation. They report the same
    /// heat.
    pub radiators: HeatToRoom,
    /// What the current loses in the cables here. The electrical network reports the
    /// same heat.
    pub cables: f64,
}

impl Gains {
    /// The share that leaves as radiation and warms the surfaces. The rest warms
    /// the air. Assumptions: half for people, lighting and cables, and less for things
    /// that air flows through.
    const RADIANT_PEOPLE: f64 = 0.5;
    const RADIANT_LIGHTING: f64 = 0.5;
    const RADIANT_EQUIPMENT: f64 = 0.3;
    const RADIANT_HEATERS: f64 = 0.3;
    const RADIANT_CABLES: f64 = 0.5;

    fn total(&self) -> f64 {
        self.people
            + self.lighting
            + self.equipment
            + self.heaters
            + self.radiators.total()
            + self.cables
    }

    fn radiant(&self) -> f64 {
        Self::RADIANT_PEOPLE * self.people
            + Self::RADIANT_LIGHTING * self.lighting
            + Self::RADIANT_EQUIPMENT * self.equipment
            + Self::RADIANT_HEATERS * self.heaters
            + self.radiators.radiant
            + Self::RADIANT_CABLES * self.cables
    }
}

/// A room as it warms and cools.
#[derive(Clone, Debug)]
pub struct Room {
    name: String,
    /// In °C.
    air: f64,
    /// In °C.
    radiant: f64,
    /// Heat stored in the air, in J/K.
    air_capacity: f64,
    surfaces: Vec<Surface>,
    flows: Flows,
}

/// Heat in the last step, in W.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    supply_air: f64,
    extract_air: f64,
    heaters: f64,
    radiators: f64,
    cables: f64,
    other_gains: f64,
    from_outdoors: f64,
}

impl Keep for Room {
    fn save(&self) -> Json {
        let surfaces = self.surfaces.iter().map(|it| (it.name(), it.save()));
        json!({
            "air": self.air.store(),
            "radiant": self.radiant.store(),
            "surfaces": surfaces.collect::<Map<_, _>>(),
        })
    }

    /// Each surface that was built differently stays as it is.
    fn restore(&mut self, saved: &Json) -> Option<()> {
        let (air, radiant) = (field(saved, "air")?, field(saved, "radiant")?);
        let surfaces = saved.get("surfaces")?;
        (self.air, self.radiant) = (air, radiant);
        let mut fits = true;
        for surface in &mut self.surfaces {
            let restored = surfaces.get(surface.name());
            fits &= restored.and_then(|it| surface.restore(it)).is_some();
        }
        fits.then_some(())
    }
}

impl Room {
    /// `room` with its air and all its walls at `temperature`, in °C.
    ///
    /// Neighbouring rooms have the same temperature as this one, also those that
    /// are in the building.
    ///
    /// # Panics
    /// If `building` lacks a construction or window type of `room`, which cannot
    /// happen with a room of that building.
    pub fn new(building: &Building, room: &room::Room, temperature: f64) -> Self {
        let mut surfaces = Vec::new();
        for (name, side, length, height) in room.sides.with_measures(room.size) {
            let outdoors = side.faces == Faces::Outdoor;
            let windows = Windows::of(&side.windows, building.window_types());
            let construction = building
                .constructions()
                .iter()
                .find(|it| it.id == side.construction)
                .expect("a building has the constructions of its rooms");
            let wall = if outdoors {
                Wall::to_outdoors(&construction.layers)
            } else {
                Wall::to_same_temperature(&construction.layers)
            };
            let wall_area = length * height - windows.area();
            surfaces.push(Surface::of_wall(name, wall_area, &wall, temperature));
            surfaces.extend(windows.surfaces(name, outdoors, temperature));
        }
        // A side can be all window, and a window all glass.
        surfaces.retain(|it| it.area() > 0.0);

        let size = room.size;
        let volume = size.width_m * size.depth_m * size.height_m;
        Self {
            name: room.id.to_string(),
            air: temperature,
            radiant: temperature,
            air_capacity: volume * AIR_DENSITY * AIR_HEAT_CAPACITY,
            surfaces,
            flows: Flows::default(),
        }
    }

    /// The temperature of the air in °C. It is also that of the extract air.
    pub fn air_temperature(&self) -> f64 {
        self.air
    }

    /// The temperature in °C that all surfaces have together for heat radiation.
    pub fn radiant_temperature(&self) -> f64 {
        self.radiant
    }

    /// Every surface that the room has.
    pub fn surfaces(&self) -> impl Iterator<Item = SurfaceTemperature> {
        self.surfaces.iter().map(Surface::temperature)
    }

    /// Moves the room one [`STEP`] ahead.
    ///
    /// All temperatures at the end of the step are solved together (implicit
    /// Euler), so heat adds up exactly. Only the heat transfer at the surfaces,
    /// which changes slowly, is taken from the temperatures before the step.
    pub fn step(&mut self, inputs: &Inputs) {
        let Inputs {
            outdoor,
            supply,
            gains,
        } = inputs;
        debug_assert!(supply.flow >= 0.0, "supply air cannot leave the room");
        let supply_capacity = supply.capacity_flow();
        let radiant_heat = gains.radiant();

        // Two equations, for the air and for the radiation:
        //   air_air * air + air_radiant * radiant = air_heat
        //   air_radiant * air + radiant_radiant * radiant = radiant_heat
        let air_store = self.air_capacity / STEP.as_secs_f64();
        let mut air_air = air_store + supply_capacity;
        let mut air_heat = air_store * self.air + supply.heat() + (gains.total() - radiant_heat);
        let mut air_radiant = 0.0;
        let mut radiant_radiant = 0.0;
        let mut radiant_heat = radiant_heat;
        for surface in &mut self.surfaces {
            let Links {
                to_air,
                to_radiant,
                behind,
            } = surface.links(self.air, self.radiant, outdoor.temperature);
            // The surface stores nothing, so its temperature follows from the rest.
            let total = to_air + to_radiant + behind.conductance;
            air_air += to_air * (1.0 - to_air / total);
            air_radiant -= to_air * to_radiant / total;
            radiant_radiant += to_radiant * (1.0 - to_radiant / total);
            air_heat += to_air * behind.heat / total;
            radiant_heat += to_radiant * behind.heat / total;
        }
        let determinant = air_air * radiant_radiant - air_radiant * air_radiant;
        self.air = (air_heat * radiant_radiant - radiant_heat * air_radiant) / determinant;
        self.radiant = (radiant_heat * air_air - air_heat * air_radiant) / determinant;

        let mut from_outdoors = 0.0;
        for surface in &mut self.surfaces {
            surface.follow(self.air, self.radiant);
            from_outdoors += surface.heat_from_outdoors(outdoor.temperature);
        }
        self.flows = Flows {
            supply_air: supply.heat(),
            extract_air: supply_capacity * self.air,
            heaters: gains.heaters,
            radiators: gains.radiators.total(),
            cables: gains.cables,
            other_gains: gains.total() - gains.heaters - gains.radiators.total() - gains.cables,
            from_outdoors,
        };
    }

    /// Heat in and out in the last step. The unit that gives and takes the air,
    /// the heaters, the radiators and the cables must report the same heat.
    pub fn heat_report(&self) -> HeatReport {
        let in_walls: f64 = self.surfaces.iter().map(Surface::stored).sum();
        HeatReport::new(&self.name, self.air_capacity * self.air + in_walls)
            .heat_in(Side::Part, self.flows.supply_air)
            .heat_out(Side::Part, self.flows.extract_air)
            .heat_in(Side::Part, self.flows.heaters)
            .heat_in(Side::Part, self.flows.radiators)
            .heat_in(Side::Part, self.flows.cables)
            .heat_in(Side::Outside, self.flows.other_gains)
            .heat_in(Side::Outside, self.flows.from_outdoors)
    }
}
