//! The temperature of a room: its air, and every surface around it.
//!
//! The room is a network of resistances and stores, as in VDI 6007 and in the
//! reduced-order rooms of the Modelica Buildings Library:
//!
//! ```text
//! supply air ──► air ─────────┬── surface ── wall stores ── outdoor air   outside wall
//! part of the gains ──► air   ├── surface ── wall stores ── next room     inner wall, floor, ceiling
//! the other part ─► radiation ┴── surface ───────────────── outdoor air   glass, frame
//! ```
//!
//! Every surface exchanges heat with the air, and by radiation with all others.
//!
//! Two rooms of the building share the wall between them. Each has the stores on its
//! own side, and a [`Passage`] lets heat through from one to the other. A wall to a
//! space that is always as warm as the room lets none through.
//!
//! The air is a store of its own. It is small, so it answers within minutes,
//! while the walls take days.
//!
//! A door between two rooms is a [`Doorway`]. While it is open, cold air flows out at the
//! bottom and as much warm air flows in at the top, with its moisture and CO₂. Where there is no
//! wall at all, as between two parts of one hall, it is a doorway that is always open.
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

use std::time::Duration;

use chrono::{NaiveDateTime, Timelike};
use serde_json::{Map, Value as Json, json};

use crate::clock::STEP;
use crate::model::moment::{Keep, Stored, field};
use crate::model::occupancy::Week;
use crate::model::room::{self, Faces};
use crate::model::{Building, Id};

use super::balance::{HeatReport, Side};
use super::media::{AIR_DENSITY, AIR_HEAT_CAPACITY, Air};
use super::radiator::HeatToRoom;
use super::sun::{SunWindow, Sunshine};
use surface::{Links, Surface};
use wall::Wall;
use window::{Behind, Windows};

pub use surface::{Material, SurfaceTemperature};

/// Between a surface outdoors and the air, in m²·K/W, for wind and radiation
/// together (ISO 6946).
const OUTDOOR_RESISTANCE: f64 = 0.04;
/// The same indoors. It is part of the U-value of a frame.
const INDOOR_RESISTANCE: f64 = 0.13;

/// What acts on a room during one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inputs {
    pub outdoor: Outdoor,
    /// The air that is blown into the room. The same amount of room air leaves. What
    /// it carries besides heat is in [`super::air_content`].
    pub supply: Air,
    pub gains: Gains,
}

/// The weather outside the room. The sun is one of the [`Gains`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outdoor {
    /// In °C.
    pub temperature: f64,
}

/// Heat given off in the room, in W.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gains {
    pub people: f64,
    pub lighting: f64,
    /// Office equipment, such as computers.
    pub equipment: f64,
    /// How much of the lighting and the equipment has its electricity from the electrical
    /// network, which reports the same power. The rest has it from outside the building.
    pub from_network: f64,
    /// Heaters, electronics, and pipes and pumps with warm water. They are parts of the building,
    /// and report the same heat themselves.
    pub heaters: f64,
    /// Radiators, which know themselves how much is radiation. They report the same
    /// heat.
    pub radiators: HeatToRoom,
    /// What the current loses in the cables here. The electrical network reports the
    /// same heat.
    pub cables: f64,
    /// What comes in through the windows: see [`Room::heat_from_sun`].
    pub sun: f64,
    /// What goods in the room give to its air, or take from it when it is below zero. They
    /// report the same heat.
    pub goods: f64,
    /// What the air that comes in through doors brings, less what leaves with as much air
    /// from here. The next room reports the same heat.
    pub doors: f64,
    /// The same through the doors to the outdoors: see [`super::entrance`].
    pub entrances: f64,
}

impl Gains {
    /// The share that leaves as radiation and warms the surfaces. The rest warms
    /// the air. Assumptions: half for people, lighting and cables, less for things
    /// that air flows through, and nearly all for the sun, which warms the surfaces it
    /// falls on.
    const RADIANT_PEOPLE: f64 = 0.5;
    const RADIANT_LIGHTING: f64 = 0.5;
    const RADIANT_EQUIPMENT: f64 = 0.3;
    const RADIANT_HEATERS: f64 = 0.3;
    const RADIANT_CABLES: f64 = 0.5;
    const RADIANT_SUN: f64 = 0.9;

    fn total(&self) -> f64 {
        self.people
            + self.lighting
            + self.equipment
            + self.heaters
            + self.radiators.total()
            + self.cables
            + self.sun
            + self.goods
            + self.doors
            + self.entrances
    }

    fn radiant(&self) -> f64 {
        Self::RADIANT_PEOPLE * self.people
            + Self::RADIANT_LIGHTING * self.lighting
            + Self::RADIANT_EQUIPMENT * self.equipment
            + Self::RADIANT_HEATERS * self.heaters
            + self.radiators.radiant
            + Self::RADIANT_CABLES * self.cables
            + Self::RADIANT_SUN * self.sun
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
    /// The windows that face the outdoors.
    windows: Vec<SunWindow>,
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
    from_network: f64,
    goods: f64,
    doors: f64,
    other_gains: f64,
    from_outdoors: f64,
    from_next_rooms: f64,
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
    /// No heat passes to other rooms by itself: see [`Passage`].
    ///
    /// # Panics
    /// If `building` lacks a construction or window type of `room`, which cannot
    /// happen with a room of that building.
    pub fn new(building: &Building, room: &room::Room, temperature: f64) -> Self {
        let mut surfaces = Vec::new();
        let mut sun_windows = Vec::new();
        for (name, side, length, height) in room.sides.with_measures(room.size) {
            let behind = match side.faces {
                Faces::Outdoor => Behind::Outdoors,
                Faces::SameTemperature => Behind::SameTemperature,
                Faces::Room(_) => Behind::NextRoom,
                // The building is checked, so it has no windows there.
                Faces::SpaceAt(_) => Behind::SameTemperature,
            };
            let windows = Windows::of(&side.windows, building.window_types());
            let construction = building
                .constructions()
                .iter()
                .find(|it| it.id == side.construction)
                .expect("a building has the constructions of its rooms");
            let wall = if behind == Behind::Outdoors {
                sun_windows.extend(side.windows.iter().map(|window| {
                    let mut types = building.window_types().iter();
                    let window_type = types.find(|it| it.id == window.window_type);
                    let window_type = window_type.expect("a building has the types of its windows");
                    SunWindow::new(name, window, window_type)
                }));
                Wall::to_outdoors(&construction.layers)
            } else if let Faces::SpaceAt(_) = side.faces {
                Wall::to_space(&construction.layers)
            } else {
                Wall::to_next_room(&construction.layers)
            };
            let wall_area = length * height - windows.area();
            let surface = Surface::of_wall(name, wall_area, &wall, temperature);
            surfaces.push(match side.faces {
                Faces::SpaceAt(there) => surface.facing(there),
                _ => surface,
            });
            surfaces.extend(windows.surfaces(name, behind, temperature));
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
            windows: sun_windows,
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

    /// The heat that the sun sends in through the windows, in W.
    pub fn heat_from_sun(&self, sunshine: &Sunshine) -> f64 {
        self.windows.iter().map(|it| it.heat(sunshine)).sum()
    }

    /// The heat that came in through this side from the next room in the last step, in
    /// W. Below zero, it went out. `side` is named as in [`SurfaceTemperature`].
    pub fn heat_from_next_room(&self, side: &str) -> f64 {
        let surfaces = self.surfaces.iter();
        let surfaces = surfaces.filter(|it| it.temperature().side == side);
        surfaces.map(Surface::heat_from_next_part).sum()
    }

    /// Moves the room one [`STEP`] ahead.
    ///
    /// All temperatures at the end of the step are solved together (implicit
    /// Euler), so heat adds up exactly. Only the heat transfer at the surfaces,
    /// which changes slowly, is taken from the temperatures before the step.
    pub fn step(&mut self, inputs: &Inputs) {
        self.step_of(STEP, inputs);
    }

    /// The same with a step of another length, for a room that nothing else must keep
    /// pace with. `core/tests/ashrae140.rs` shows that a minute gives the same answer.
    /// Heat through a [`Passage`] is always for one [`STEP`].
    pub fn step_of(&mut self, length: Duration, inputs: &Inputs) {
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
        let air_store = self.air_capacity / length.as_secs_f64();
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
            } = surface.links(length, self.air, self.radiant, outdoor.temperature);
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
        let from_next_rooms = self.surfaces.iter().map(Surface::heat_from_next_part);
        self.flows = Flows {
            from_next_rooms: from_next_rooms.sum(),
            supply_air: supply.heat(),
            extract_air: supply_capacity * self.air,
            heaters: gains.heaters,
            radiators: gains.radiators.total(),
            cables: gains.cables,
            from_network: gains.from_network,
            goods: gains.goods,
            doors: gains.doors,
            other_gains: gains.total()
                - gains.heaters
                - gains.radiators.total()
                - gains.cables
                - gains.from_network
                - gains.goods
                - gains.doors,
            from_outdoors,
        };
    }

    /// Heat in and out in the last step. The unit that gives and takes the air,
    /// the heaters, the radiators, the cables, the goods and the next rooms must report the
    /// same heat.
    pub fn heat_report(&self) -> HeatReport {
        let in_walls: f64 = self.surfaces.iter().map(Surface::stored).sum();
        HeatReport::new(&self.name, self.air_capacity * self.air + in_walls)
            .heat_in(Side::Part, self.flows.supply_air)
            .heat_out(Side::Part, self.flows.extract_air)
            .heat_in(Side::Part, self.flows.heaters)
            .heat_in(Side::Part, self.flows.radiators)
            .heat_in(Side::Part, self.flows.cables)
            .heat_in(Side::Part, self.flows.from_network)
            .heat_in(Side::Part, self.flows.goods)
            .heat_in(Side::Part, self.flows.doors)
            .heat_in(Side::Part, self.flows.from_next_rooms)
            .heat_in(Side::Outside, self.flows.other_gains)
            .heat_in(Side::Outside, self.flows.from_outdoors)
    }
}

/// The way through a wall, a floor or a ceiling from one room to the next: the wall
/// itself, or the glass or the frames of its windows.
#[derive(Clone, Debug)]
pub struct Passage {
    /// The two rooms, by their place in the list of the building.
    pub rooms: [usize; 2],
    /// The surface in each, by its place in the list of the room.
    surfaces: [usize; 2],
}

impl Passage {
    /// All of them in `building`. `rooms` are its rooms, in the same order.
    pub fn all(building: &Building, rooms: &[&Room]) -> Vec<Self> {
        let mut passages = Vec::new();
        for (here, room) in building.rooms().iter().enumerate() {
            for (surface, it) in rooms[here].surfaces.iter().enumerate() {
                let SurfaceTemperature { side, material, .. } = it.temperature();
                let Faces::Room(next) = &room.sides.side(side).faces else {
                    continue;
                };
                let mut all = building.rooms().iter();
                let there = all.position(|it| it.id == *next);
                let there = there.expect("the building is checked");
                // Both rooms describe the wall, but it is there once.
                if there < here {
                    continue;
                }
                let opposite = room::opposite(side);
                let mut surfaces = rooms[there].surfaces.iter();
                let other = surfaces.position(|it| {
                    let it = it.temperature();
                    it.side == opposite && it.material == material
                });
                passages.push(Self {
                    rooms: [here, there],
                    surfaces: [surface, other.expect("the building is checked")],
                });
            }
        }
        passages
    }

    /// Lets heat pass during the next step. Call it with [`Self::rooms`] before they
    /// take the step.
    pub fn pass(&self, [here, there]: [&mut Room; 2]) {
        let [one, other] = self.surfaces;
        here.surfaces[one].exchange(&mut there.surfaces[other]);
    }
}

/// m/s².
const GRAVITY: f64 = 9.81;
/// 0 °C in K.
const ZERO_CELSIUS: f64 = 273.15;

/// The share of the full flow that gets through a door that is open for a short time. It
/// takes a while to begin (ASHRAE Handbook, Refrigeration, "Refrigeration Load").
const SHORT_OPENING: f64 = 0.8;

/// What gets through the seals of a door that is shut, as a share of the same door when it is
/// open. Assumption: about 3 m³/h for a cold room.
const SHUT: f64 = 0.002;

/// A door between two rooms, or an opening without one.
///
/// The air in the colder room is heavier, so it falls out at the bottom of the open door, and
/// warm air takes its place at the top. The flow is that of Gosney and Olama (1975), as in
/// the ASHRAE Handbook, Refrigeration.
///
/// Not included: that people push air through it, and a difference in pressure.
#[derive(Clone, Debug)]
pub struct Doorway {
    /// The room that has the door and the one that it leads to, by their place in the list of
    /// the building.
    pub rooms: [usize; 2],
    /// m².
    area: f64,
    /// m.
    height: f64,
    /// The share of the air that gets past the curtain.
    passes: f64,
    /// `None` for an opening without a door.
    door: Option<Door>,
    // The last step.
    is_open: bool,
    flow: f64,
    water: f64,
}

/// When a door is open.
#[derive(Clone, Copy, Debug)]
struct Door {
    /// It is opened this often, in s, and stays open for so long.
    every: f64,
    open: f64,
    in_use: Option<Week>,
}

impl Door {
    fn is_open(&self, time: NaiveDateTime) -> bool {
        let is_in_use = self.in_use.is_some_and(|it| it.is_in_use(time));
        let seconds =
            f64::from(time.num_seconds_from_midnight()) + f64::from(time.nanosecond()) / 1e9;
        // Without any openings, the time between two of them has no end.
        is_in_use && self.every.is_finite() && seconds % self.every < self.open
    }
}

impl Doorway {
    /// All of them in `building`.
    pub fn all(building: &Building) -> Vec<Self> {
        let place_of = |id: &Id| {
            let place = building.rooms().iter().position(|it| it.id == *id);
            place.expect("the building is checked")
        };
        let mut doorways = Vec::new();
        for (here, room) in building.rooms().iter().enumerate() {
            for (_, side, _, _) in room.sides.with_measures(room.size) {
                let Faces::Room(next) = &side.faces else {
                    continue;
                };
                let there = place_of(next);
                doorways.extend(side.doors.iter().map(|door| Self {
                    rooms: [here, there],
                    area: door.width_m * door.height_m,
                    height: door.height_m,
                    passes: 1.0 - door.held_back,
                    door: Some(Door {
                        every: 3600.0 / door.openings_per_h,
                        open: door.open_s,
                        in_use: room.in_use,
                    }),
                    is_open: false,
                    flow: 0.0,
                    water: 0.0,
                }));
            }
            doorways.extend(room.openings.iter().map(|opening| Self {
                rooms: [here, place_of(&opening.to)],
                area: opening.width_m * opening.height_m,
                height: opening.height_m,
                passes: 1.0 - opening.held_back,
                door: None,
                is_open: true,
                flow: 0.0,
                water: 0.0,
            }));
        }
        doorways
    }

    /// Whether there is a door in it. An opening in a hall has none.
    pub fn has_door(&self) -> bool {
        self.door.is_some()
    }

    /// Whether it was open in the last step.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The air that passed in each direction in the last step, in kg/s.
    pub fn flow(&self) -> f64 {
        self.flow
    }

    /// The water that the air brought to the first room in the last step, less what it took
    /// away, in kg/s. The second room lost it.
    pub fn water(&self) -> f64 {
        self.water
    }

    pub fn set_water(&mut self, water: f64) {
        self.water = water;
    }

    /// Finds the air that passes in each direction in a step, in kg/s. `time` is that on the
    /// clocks of the building, and `temperatures` are those of the two rooms in °C.
    pub fn step(&mut self, time: NaiveDateTime, temperatures: [f64; 2]) -> f64 {
        let full = flow_through_opening(self.area, self.height, temperatures);
        // Without a door, the flow never begins or ends.
        let (share, begins) = self.door.map_or((1.0, 1.0), |door| {
            self.is_open = door.is_open(time);
            (if self.is_open { 1.0 } else { SHUT }, SHORT_OPENING)
        });
        self.flow = share * self.passes * begins * full;
        self.flow
    }

    /// The heat that `flow` kg/s in each direction brings to the first room, in W. The second
    /// one loses it.
    pub fn heat(flow: f64, [one, other]: [f64; 2]) -> f64 {
        flow * AIR_HEAT_CAPACITY * (other - one)
    }
}

/// The air that passes in each direction through an opening of `area` m² and `height` m
/// between air of two temperatures in °C, when it has been open for some time and has no air
/// curtain. In kg/s, by Gosney and Olama.
pub(super) fn flow_through_opening(area: f64, height: f64, [one, other]: [f64; 2]) -> f64 {
    // How much heavier the cold air is than the warm.
    let heavier = (one.max(other) + ZERO_CELSIUS) / (one.min(other) + ZERO_CELSIUS);
    let speed = 0.221 * (GRAVITY * height * (1.0 - 1.0 / heavier)).sqrt();
    let shape = (2.0 / (1.0 + heavier.cbrt())).powf(1.5);
    AIR_DENSITY * area * speed * shape
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn door() -> Doorway {
        let week = r#"{ "monday": { "start": "07:00", "end": "15:00" } }"#;
        Doorway {
            rooms: [0, 1],
            area: 1.8,
            height: 2.0,
            passes: 1.0,
            door: Some(Door {
                every: 900.0,
                open: 30.0,
                in_use: Some(serde_json::from_str(week).expect("a week")),
            }),
            is_open: false,
            flow: 0.0,
            water: 0.0,
        }
    }

    /// 2026-01-12 is a Monday.
    fn at(hour: u32, minute: u32, second: u32) -> NaiveDateTime {
        let day = NaiveDate::from_ymd_opt(2026, 1, 12).expect("a date");
        day.and_hms_opt(hour, minute, second).expect("a time")
    }

    #[test]
    fn a_door_is_opened_only_while_its_room_is_in_use() {
        let mut door = door();
        for (time, is_open) in [
            (at(6, 45, 0), false),
            (at(7, 0, 0), true),
            (at(7, 0, 29), true),
            (at(7, 0, 30), false),
            (at(7, 15, 10), true),
            (at(15, 0, 0), false),
        ] {
            door.step(time, [3.0, 20.0]);
            assert_eq!(door.is_open(), is_open, "{time}");
        }
    }

    /// By hand for 3 and 20 °C: 0.221 · 1.8 m² · √(9.81 · 2 · 0.058) = 0.424 m³/s, and 0.8 of
    /// it.
    #[test]
    fn more_air_passes_the_larger_the_difference() {
        let mut door = door();
        let flow = door.step(at(7, 0, 0), [3.0, 20.0]);
        assert!((flow / AIR_DENSITY - 0.339).abs() < 0.01, "{flow} kg/s");
        assert!(door.step(at(7, 0, 0), [-20.0, 20.0]) > 1.3 * flow);
        assert_eq!(door.step(at(7, 0, 0), [20.0, 20.0]), 0.0);
        let same = door.step(at(7, 0, 0), [20.0, 3.0]);
        assert!((same - flow).abs() < 1e-12);
        assert!(door.step(at(7, 5, 0), [3.0, 20.0]) < 0.01 * flow);
        assert!(Doorway::heat(flow, [3.0, 20.0]) > 5000.0);
    }
}
