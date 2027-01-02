//! A saved moment: the complete state of a running building, in one JSON file.
//!
//! What is saved is what a step starts from: the physics, the controllers, the points
//! with their sensors, the random numbers and the clock. A run that goes on from a saved
//! moment is therefore the same as one that never stopped, to the last digit.
//!
//! The file has no copy of the building. It says for each room, piece of equipment and
//! connection what state it was in, by its id. If the building has changed since, what
//! still matches gets its state back, and the rest starts as in a new building. A
//! [`Difference`] says what that was.
//!
//! Every part writes and reads its own state, with [`Keep`]. To add state to a part, see
//! CONTRIBUTING.md.
//!
//! The list of changes, the trend logs and what can be undone are not in it. They are about
//! the past, and no step depends on them.

mod keep;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

pub(crate) use keep::{Keep, Stored, field, keep, stored};

use super::connection::End;
use super::file::{check_start, parse, write_text};
use super::{Building, Id, OUTDOOR, Problem};
use crate::clock::{self, steps_in};
use crate::physics::network::BranchId;
use crate::points::PointId;
use crate::random::Random;

/// The version of the format that this program reads and writes.
pub const FORMAT_VERSION: u32 = 1;

/// Longer than anyone runs a building, and far from where dates end.
const LONGEST_RUN: std::time::Duration = std::time::Duration::from_secs(1000 * 366 * 24 * 3600);

/// The state of one thing, by the names of its parts.
type State = Map<String, Json>;

/// The name that the state of a point has in that of its device.
pub(crate) fn point_state(point: &Id) -> String {
    format!("point {point}")
}

/// A saved moment, as it is in its file.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SavedMoment {
    format_version: u32,
    /// The [id](Building::id) of the building that it belongs to.
    building: Id,
    /// When the run started, and how many steps it has taken.
    start: NaiveDateTime,
    step: u64,
    /// Where the random numbers have come to.
    random: u64,
    outdoors: State,
    rooms: BTreeMap<Id, Thing>,
    equipment: BTreeMap<Id, Thing>,
    connections: BTreeMap<Id, Thing>,
    /// The last solution of each network. It is where the next one starts.
    networks: State,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Thing {
    /// What it was: the type of the equipment, or the medium of a connection. The state of
    /// something else with the same id would make no sense.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    state: State,
}

impl SavedMoment {
    /// Of `building`, with nothing in it yet.
    pub(crate) fn new(building: &Building, now: clock::Moment, random: &Random) -> Self {
        let empty = |(id, kind)| {
            let state = State::new();
            (id, Thing { kind, state })
        };
        let Things {
            rooms,
            equipment,
            connections,
        } = Things::of(building);
        Self {
            format_version: FORMAT_VERSION,
            building: building.id(),
            start: now.start(),
            step: now.step(),
            random: random.state(),
            outdoors: State::new(),
            rooms: rooms.into_iter().map(empty).collect(),
            equipment: equipment.into_iter().map(empty).collect(),
            connections: connections.into_iter().map(empty).collect(),
            networks: State::new(),
        }
    }

    /// Reads a file that [`Self::save`] wrote.
    ///
    /// # Errors
    /// If it cannot be read, or is not a saved moment that this version knows.
    pub fn load(file: &Path) -> Result<Self, Problem> {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let text = fs::read_to_string(file).map_err(|error| {
            let message = format!("cannot read {}: {error}", file.display());
            Problem::new(&name, "", message)
        })?;
        Self::read(&name, &text)
    }

    /// Reads the text of a file with this name.
    ///
    /// # Errors
    /// If it is not a saved moment that this version knows.
    pub fn read(name: &str, text: &str) -> Result<Self, Problem> {
        /// Only the version, so that a file from another one is known for what it is.
        #[derive(Deserialize)]
        struct Version {
            format_version: u32,
        }

        let Version { format_version } = parse(name, text)?;
        let wrong = |field, message: String| Err(Problem::new(name, field, message));
        if format_version != FORMAT_VERSION {
            let message = if format_version > FORMAT_VERSION {
                format!(
                    "this moment was saved with a newer version of Building Simulator, in \
                     format {format_version}. This version reads format {FORMAT_VERSION}. \
                     Install the newest version to open it"
                )
            } else {
                format!(
                    "this moment was saved with an old version of Building Simulator, in \
                     format {format_version}. This version reads only format {FORMAT_VERSION}"
                )
            };
            return wrong("format_version", message);
        }
        let moment: Self = parse(name, text)?;
        if let Err(error) = check_start(&moment.start, &()) {
            return wrong("start", error.to_string());
        }
        if moment.step > steps_in(LONGEST_RUN) {
            return wrong("step", "no run is that long".to_owned());
        }
        Ok(moment)
    }

    /// The content of the file. The same state always gives the same text.
    pub fn to_text(&self) -> String {
        let json = serde_json::to_value(self).expect("the state fits in JSON");
        let mut text = String::new();
        write_lines(&json, 0, &mut text);
        text.push('\n');
        text
    }

    /// Writes the file. One that was there is replaced only when the new one is complete.
    ///
    /// # Errors
    /// If it cannot be written.
    pub fn save(&self, file: &Path) -> Result<(), Problem> {
        write_text(file, &self.to_text())
    }

    /// Checks that it belongs to `building`, which may have changed since.
    ///
    /// # Errors
    /// If it belongs to another one.
    pub fn check_is_of(&self, building: &Building) -> Result<(), String> {
        let id = building.id();
        if self.building == id {
            return Ok(());
        }
        Err(format!(
            "this moment belongs to the building \"{}\", and not to \"{id}\"",
            self.building
        ))
    }

    /// Makes it one of `building`, which is a copy of the one that it belongs to.
    pub(super) fn give_to(&mut self, building: &Building) {
        self.building = building.id();
    }

    /// Takes the state of a point out. The point then starts as in a new building.
    pub(super) fn forget_point(&mut self, point: &PointId) {
        let device = &point.device;
        let thing = self.equipment.get_mut(device);
        if let Some(thing) = thing.or_else(|| self.rooms.get_mut(device)) {
            thing.state.remove(&point_state(&point.point));
        }
    }

    pub(crate) fn now(&self) -> clock::Moment {
        clock::Moment::at(self.start, self.step)
    }

    pub(crate) fn random(&self) -> Random {
        Random::from_state(self.random)
    }

    /// Saves one part of `owner`, under a name that no other part of it has.
    pub(crate) fn put(&mut self, owner: Owner, name: String, part: &(impl Keep + ?Sized)) {
        self.put_json(owner, name, part.save());
    }

    /// The same for something that is all state.
    pub(crate) fn put_value(&mut self, owner: Owner, name: String, value: &impl Stored) {
        self.put_json(owner, name, value.store());
    }

    fn put_json(&mut self, owner: Owner, name: String, json: Json) {
        let state = match owner {
            Owner::Connection(id) => self.connections.get_mut(id).map(|it| &mut it.state),
            Owner::Place(id) if id.as_str() == OUTDOOR => Some(&mut self.outdoors),
            Owner::Place(id) => {
                let thing = self
                    .equipment
                    .get_mut(id)
                    .or_else(|| self.rooms.get_mut(id));
                thing.map(|it| &mut it.state)
            }
            Owner::Networks => Some(&mut self.networks),
        };
        let state = state.expect("the owner is in the building");
        let before = state.insert(name, json);
        debug_assert!(before.is_none(), "{owner:?} has two parts with one name");
    }
}

/// Whose state it is.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Owner<'a> {
    /// A room, a piece of equipment or the outdoors.
    Place(&'a Id),
    Connection(&'a Id),
    /// Nobody's own: it depends on everything that is joined.
    Networks,
}

impl<'a> From<&'a BranchId> for Owner<'a> {
    fn from(id: &'a BranchId) -> Self {
        match id {
            BranchId::Connection(id) => Self::Connection(id),
            BranchId::Inside { equipment, .. } => Self::Place(equipment),
            BranchId::Opening { from, .. } => Self::Place(from),
        }
    }
}

impl<'a> From<&'a End> for Owner<'a> {
    fn from(end: &'a End) -> Self {
        Self::Place(&end.id)
    }
}

/// The things in a building that have a state, each with what it is.
struct Things {
    rooms: Vec<(Id, Option<String>)>,
    equipment: Vec<(Id, Option<String>)>,
    connections: Vec<(Id, Option<String>)>,
}

impl Things {
    fn of(building: &Building) -> Self {
        let rooms = building.rooms().iter().map(|it| (it.id.clone(), None));
        let equipment = building.equipment().iter();
        let equipment = equipment.map(|it| (it.id.clone(), Some(it.type_id.to_string())));
        let connections = building.connections().iter();
        let connections = connections.map(|it| (it.id.clone(), Some(it.medium.to_string())));
        Self {
            rooms: rooms.collect(),
            equipment: equipment.collect(),
            connections: connections.collect(),
        }
    }
}

/// Gives the parts of a building their state from a saved moment, and finds out what does
/// not match.
pub(crate) struct Restoring<'a> {
    moment: &'a SavedMoment,
    differences: BTreeMap<(What, Id), Why>,
}

impl<'a> Restoring<'a> {
    pub fn new(moment: &'a SavedMoment, building: &Building) -> Self {
        let mut differences = BTreeMap::new();
        let Things {
            rooms,
            equipment,
            connections,
        } = Things::of(building);
        for (what, saved, now) in [
            (What::Room, &moment.rooms, rooms),
            (What::Equipment, &moment.equipment, equipment),
            (What::Connection, &moment.connections, connections),
        ] {
            let ids: BTreeSet<_> = now.iter().map(|(id, _)| id).collect();
            for id in saved.keys().filter(|it| !ids.contains(it)) {
                differences.insert((what, id.clone()), Why::Gone);
            }
            for (id, kind) in now {
                match saved.get(&id) {
                    None => differences.insert((what, id), Why::New),
                    Some(it) if it.kind != kind => differences.insert((what, id), Why::Other),
                    Some(_) => None,
                };
            }
        }
        Self {
            moment,
            differences,
        }
    }

    /// Gives one part of `owner` its state back. What is not in the moment or does not fit
    /// stays as it is, and `owner` is listed.
    pub fn restore(&mut self, owner: Owner, name: &str, part: &mut (impl Keep + ?Sized)) {
        if let Some(json) = self.find(owner, name)
            && part.restore(json).is_none()
        {
            self.does_not_fit(owner);
        }
    }

    /// Whether the moment has a state with this name. Nothing is listed when it has none.
    pub fn has(&self, owner: Owner, name: &str) -> bool {
        let (Owner::Place(id) | Owner::Connection(id)) = owner else {
            return self.moment.networks.contains_key(name);
        };
        let thing = self.thing(owner, id);
        thing.is_some_and(|(_, it)| it.state.contains_key(name))
    }

    /// Reads something that is all state. `None` when it is not there or does not fit, and
    /// `owner` is then listed.
    pub fn read<T: Stored>(&mut self, owner: Owner, name: &str) -> Option<T> {
        let value = T::read(self.find(owner, name)?);
        if value.is_none() {
            self.does_not_fit(owner);
        }
        value
    }

    /// The state of one part. `None` when there is none that can be used.
    fn find(&mut self, owner: Owner, name: &str) -> Option<&'a Json> {
        let state = match owner {
            Owner::Networks => &self.moment.networks,
            Owner::Place(id) if id.as_str() == OUTDOOR => &self.moment.outdoors,
            Owner::Place(id) | Owner::Connection(id) => {
                let (what, thing) = self.thing(owner, id)?;
                match self.differences.get(&(what, id.clone())) {
                    // The state is of something else.
                    Some(Why::Other) => return None,
                    _ => &thing.state,
                }
            }
        };
        let found = state.get(name);
        if found.is_none() {
            self.does_not_fit(owner);
        }
        found
    }

    /// Says that a part of `owner` could not get its state back.
    fn does_not_fit(&mut self, owner: Owner) {
        if let Owner::Place(id) | Owner::Connection(id) = owner
            && let Some((what, _)) = self.thing(owner, id)
        {
            let why = self.differences.entry((what, id.clone()));
            why.or_insert(Why::Changed);
        }
    }

    /// Says that the building does not have the weather of the moment.
    pub fn has_other_weather(&mut self) {
        let id = Id::try_from(OUTDOOR.to_owned()).expect("a valid id");
        self.differences.insert((What::Weather, id), Why::Changed);
    }

    /// Says that a program of your own is the controller of `equipment`.
    pub fn has_program(&mut self, equipment: &Id) {
        let why = self.differences.entry((What::Equipment, equipment.clone()));
        why.or_insert(Why::Program);
    }

    fn thing(&self, owner: Owner, id: &Id) -> Option<(What, &'a Thing)> {
        let SavedMoment {
            rooms,
            equipment,
            connections,
            ..
        } = self.moment;
        if matches!(owner, Owner::Connection(_)) {
            return Some((What::Connection, connections.get(id)?));
        }
        let equipment = equipment.get(id).map(|it| (What::Equipment, it));
        equipment.or_else(|| Some((What::Room, rooms.get(id)?)))
    }

    pub fn differences(self) -> Vec<Difference> {
        let differences = self.differences.into_iter();
        let differences = differences.map(|((what, id), why)| Difference { what, id, why });
        differences.collect()
    }
}

/// Something in a building that did not get its complete state back from a saved moment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Difference {
    pub what: What,
    pub id: Id,
    pub why: Why,
}

/// What it is about.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum What {
    /// Outdoors. There is only one.
    Weather,
    Room,
    Equipment,
    Connection,
}

/// Why it has no state, or not all of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Why {
    /// It is in the building, but not in the moment.
    New,
    /// It is in the moment, but no longer in the building.
    Gone,
    /// It has the id of something else in the moment.
    Other,
    /// Some of its parts have changed.
    Changed,
    /// A program of your own is its controller, and nobody knows what that remembers.
    Program,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { what, id, why } = self;
        let what = match what {
            What::Weather => {
                return f.write_str("The weather outdoors is another one now, and changes to that");
            }
            What::Room => "The room",
            What::Equipment => "The equipment",
            What::Connection => "The connection",
        };
        let why = match why {
            Why::New => "is new, and starts from normal values",
            Why::Gone => "is no longer in the building",
            Why::Other => "is of another type now, and starts from normal values",
            Why::Changed => {
                "is built differently now, and the parts that changed start from normal values"
            }
            Why::Program => "has a program of your own, which starts anew",
        };
        write!(f, "{what} \"{id}\" {why}")
    }
}

/// Writes one line for each part of each thing. A line for each number would make the file
/// many times as long, and a single line would make every change look like a new file.
fn write_lines(json: &Json, depth: usize, text: &mut String) {
    /// Of a part: file, equipment, one of them, its state.
    const DEEPEST: usize = 4;

    match json {
        Json::Object(fields) if depth < DEEPEST && !fields.is_empty() => {
            text.push_str("{\n");
            for (index, (name, value)) in fields.iter().enumerate() {
                if index > 0 {
                    text.push_str(",\n");
                }
                text.push_str(&"  ".repeat(depth + 1));
                text.push_str(&Json::from(name.as_str()).to_string());
                text.push_str(": ");
                write_lines(value, depth + 1, text);
            }
            text.push('\n');
            text.push_str(&"  ".repeat(depth));
            text.push('}');
        }
        _ => text.push_str(&json.to_string()),
    }
}
