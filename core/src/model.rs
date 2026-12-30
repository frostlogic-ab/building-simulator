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
pub mod exterior;
pub mod file;
pub mod film;
mod id;
pub mod joining;
mod location;
pub mod moment;
pub mod occupancy;
mod problem;
pub mod room;
pub mod routing;
pub mod template;
pub mod tour;
pub mod upgrade;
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
use exterior::{Shell, Surroundings};
use film::Film;
use room::{Room, Stairs};
use template::TemplateVersion;
use tour::Tours;
use values::{ValueSpec, Values};
use weather::RealWeather;

use crate::equipment::description::ProtocolName;
use crate::equipment::{EquipmentType, Library};

/// The id that stands for the air outside the building in a connection.
pub const OUTDOOR: &str = "outdoor";

/// A complete building.
#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    /// `None` when the files do not say one, so that saving does not add it.
    id: Option<Id>,
    name: String,
    description: Option<String>,
    start: NaiveDateTime,
    random_seed: u32,
    location: Option<Location>,
    settings: Values,
    weather: Option<RealWeather>,
    template: Option<TemplateVersion>,
    shell: Shell,
    surroundings: Surroundings,
    constructions: Vec<Construction>,
    window_types: Vec<WindowType>,
    rooms: Vec<Room>,
    stairs: Vec<Stairs>,
    equipment: Vec<Equipment>,
    connections: Vec<Connection>,
    /// `None` when there is no file with shots, so that saving does not add one.
    film: Option<Film>,
    /// `None` when there is no file with tours.
    tours: Option<Tours>,
    /// The types that its equipment can have, as they were when it was loaded.
    types: Library,
}

impl Building {
    /// Says which building this is, for its saved moments. Without one in its files, it is
    /// made from the name: `One room` is `one-room`.
    pub fn id(&self) -> Id {
        self.id.clone().unwrap_or_else(|| Id::from_name(&self.name))
    }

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

    /// The template that it was copied from.
    pub fn template(&self) -> Option<&TemplateVersion> {
        self.template.as_ref()
    }

    /// How it looks from outside.
    pub fn shell(&self) -> &Shell {
        &self.shell
    }

    /// What is around it.
    pub fn surroundings(&self) -> &Surroundings {
        &self.surroundings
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

    /// The shots of the film view. `None` when nobody has made any.
    pub fn film(&self) -> Option<&Film> {
        self.film.as_ref()
    }

    /// The guided tours of it. `None` when nobody has made any.
    pub fn tours(&self) -> Option<&Tours> {
        self.tours.as_ref()
    }

    /// This building with other shots. They have no effect on anything else in it.
    pub(crate) fn with_film(&self, film: Option<Film>) -> Self {
        Self {
            film,
            ..self.clone()
        }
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

    /// Whether both give the same files. The types of equipment are not in them, and your own
    /// can change while the building stays as it is.
    pub(crate) fn is_same_in_files(&self, other: &Self) -> bool {
        let with_same_types = Self {
            types: other.types.clone(),
            ..self.clone()
        };
        with_same_types == *other
    }

    /// The settings every building has.
    pub fn setting_specs() -> Vec<ValueSpec> {
        vec![
            ValueSpec::number("outdoor-temperature", "°C", -50.0, 50.0),
            ValueSpec::number("winter-design-temperature", "°C", -50.0, 20.0),
        ]
    }
}
