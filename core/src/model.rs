//! Rooms, equipment and connections. The only place where the building is changed.
//!
//! A [`Building`] is always valid: it can only be made by [`file::load`], which
//! refuses a building with problems, or from another one with a
//! [`commands::Edit`], which is refused for the same problems. Its parts can be read
//! but not changed from outside this module.

mod check;
pub mod commands;
pub mod connection;
pub mod construction;
pub mod equipment;
pub mod file;
mod id;
mod location;
pub mod occupancy;
mod problem;
pub mod room;
pub mod values;
pub mod weather;

pub(crate) use check::check_quantity;
pub use id::Id;
pub use location::Location;
pub use problem::Problem;

use std::collections::BTreeSet;

use chrono::NaiveDateTime;
use connection::Connection;
use construction::{Construction, WindowType};
use equipment::Equipment;
use room::{Room, Stairs};
use values::{ValueSpec, Values};
use weather::RealWeather;

use crate::equipment::description::ProtocolName;
use crate::equipment::{EquipmentType, Library};

/// The id that stands for the air outside the building in a connection.
pub const OUTDOOR: &str = "outdoor";

/// A complete building.
#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    name: String,
    description: Option<String>,
    start: NaiveDateTime,
    random_seed: u32,
    location: Option<Location>,
    settings: Values,
    weather: Option<RealWeather>,
    constructions: Vec<Construction>,
    window_types: Vec<WindowType>,
    rooms: Vec<Room>,
    stairs: Vec<Stairs>,
    equipment: Vec<Equipment>,
    connections: Vec<Connection>,
    /// The types that its equipment can have, as they were when it was loaded.
    types: Library,
}

impl Building {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// The simulated date and time at which a run starts. It is local standard
    /// time: there is no summer time in the simulation.
    pub fn start(&self) -> NaiveDateTime {
        self.start
    }

    /// Where the random numbers of a run start. The same seed gives the same run.
    pub fn random_seed(&self) -> u32 {
        self.random_seed
    }

    /// Where it stands. Without a location, the sun never shines on it.
    pub fn location(&self) -> Option<&Location> {
        self.location.as_ref()
    }

    /// Settings for the whole building, such as the outdoor temperature.
    pub fn settings(&self) -> &Values {
        &self.settings
    }

    /// The real weather outdoors. `None` when the outdoor temperature is set by hand.
    pub fn weather(&self) -> Option<&RealWeather> {
        self.weather.as_ref()
    }

    pub fn constructions(&self) -> &[Construction] {
        &self.constructions
    }

    pub fn window_types(&self) -> &[WindowType] {
        &self.window_types
    }

    pub fn rooms(&self) -> &[Room] {
        &self.rooms
    }

    pub fn stairs(&self) -> &[Stairs] {
        &self.stairs
    }

    pub fn equipment(&self) -> &[Equipment] {
        &self.equipment
    }

    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// The type of a piece of equipment in this building.
    ///
    /// # Panics
    /// If the equipment is not in this building.
    pub fn type_of(&self, equipment: &Equipment) -> &EquipmentType {
        &self.types[&equipment.type_id]
    }

    /// The protocols that a piece of equipment in this building speaks on the network. They
    /// count for nothing when its own program answers there.
    pub fn protocols_of(&self, equipment: &Equipment) -> BTreeSet<ProtocolName> {
        let chosen = equipment.protocols.clone();
        chosen.unwrap_or_else(|| self.type_of(equipment).usual_protocols())
    }

    /// Every type of equipment that it can have, by id.
    pub fn types(&self) -> &Library {
        &self.types
    }

    /// The settings every building has.
    pub fn setting_specs() -> Vec<ValueSpec> {
        vec![
            ValueSpec::number("outdoor-temperature", "°C", -50.0, 50.0),
            ValueSpec::number("winter-design-temperature", "°C", -50.0, 20.0),
        ]
    }
}
