//! Changes of the building while it runs.
//!
//! An [`Edit`] makes a new [`Building`] and leaves the old one as it is. The new
//! one is checked in the same way as a building that is loaded, so a change that
//! would leave something wrong is refused as a whole. So is one that would cut off
//! equipment that is in use. Equipment that is added can have open ports until it is
//! connected, and does nothing before that.

use std::collections::BTreeMap;

use garde::Validate;
use schemars::JsonSchema;
use serde::Serialize;

use super::connection::{Connection, End, Port};
use super::equipment::Equipment;
use super::file::{CONNECTIONS, EQUIPMENT};
use super::room::Position;
use super::values::{Quantity, Value, ValueKind, ValueSpec, Values};
use super::weather::RealWeather;
use super::{Building, Id, Problem, check};
use crate::equipment::Library;
use crate::equipment::description::{LookSize, MovedBy, ProtocolName};
use crate::points::PointId;

/// One thing that a person can change in the building.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Gives equipment other sizes, for example a larger fan. Sizes that are not
    /// here stay as they are.
    Resize {
        equipment: Id,
        sizes: BTreeMap<Id, Value>,
    },
    /// Takes equipment from the library, with its connections. It gets the defaults of its
    /// type for the sizes and settings that it lacks. If it needs electricity and none of its
    /// connections bring that, it is plugged in at the nearest place. It does nothing until
    /// everything else that it needs is connected.
    Add {
        equipment: Equipment,
        connections: Vec<Connection>,
    },
    /// Puts another size or type in the place of equipment. It keeps the id, the name, the
    /// connections that fit and what else is the same in both. If the new one needs
    /// electricity and the old one had none, it is plugged in as with [`Self::Add`].
    Replace {
        equipment: Id,
        type_id: Id,
        /// Those that are not here stay as they are, or get the default of another type.
        sizes: BTreeMap<Id, Value>,
    },
    /// Puts equipment in another place, also in another room. It keeps its connections
    /// and its state, and its pipes and ducts are laid again.
    Move {
        equipment: Id,
        room: Option<Id>,
        position: Position,
        rotation_deg: f64,
    },
    /// Takes equipment away, together with its connections.
    Remove {
        equipment: Id,
    },
    Connect {
        connection: Connection,
    },
    /// Connects ports of equipment, by their ids, and lays the pipes and ducts. This takes
    /// the place of what was connected to them.
    ConnectTo {
        equipment: Id,
        ends: BTreeMap<Id, End>,
    },
    Disconnect {
        connection: Id,
    },
    /// Changes a setting. A setpoint that starts at it gets the same value.
    ChangeSetting {
        equipment: Id,
        setting: Id,
        value: Value,
    },
    /// Moves something that only a hand can move, for example opens or closes a
    /// hand valve. This changes the setting that says where it stands.
    MoveByHand {
        equipment: Id,
        actuator: Id,
        value: Value,
    },
    /// Lets equipment speak a protocol on the network, or not any more.
    SetProtocol {
        equipment: Id,
        protocol: ProtocolName,
        on: bool,
    },
    /// Gives the building real weather.
    UseWeather(RealWeather),
}

/// What a change of the building did, for the activity list.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum BuildingChange {
    /// Equipment got another size.
    Size {
        equipment: Id,
        size: Id,
        old: Value,
        new: Value,
    },
    /// Equipment got another setting. A hand valve was opened or closed, for example.
    Setting {
        equipment: Id,
        setting: Id,
        old: Value,
        new: Value,
    },
    /// Equipment was added, with its connections.
    Added {
        equipment: Id,
    },
    /// Equipment was put in another place.
    Moved {
        equipment: Id,
    },
    /// Equipment of another type took the place of the old one. Both are ids of types.
    Replaced {
        equipment: Id,
        old: Id,
        new: Id,
    },
    /// Equipment was removed, with its connections.
    Removed {
        equipment: Id,
    },
    Connected {
        connection: Id,
    },
    Disconnected {
        connection: Id,
    },
    /// Equipment speaks a protocol on the network from now on, or does not any more.
    Protocol {
        equipment: Id,
        protocol: ProtocolName,
        on: bool,
    },
    /// The building got other weather. `null` is weather that is set by hand.
    Weather {
        old: Option<RealWeather>,
        new: Option<RealWeather>,
    },
}

impl BuildingChange {
    /// What changes when this is undone.
    #[must_use]
    pub fn reversed(self) -> Self {
        match self {
            Self::Size {
                equipment,
                size,
                old,
                new,
            } => Self::Size {
                equipment,
                size,
                old: new,
                new: old,
            },
            Self::Setting {
                equipment,
                setting,
                old,
                new,
            } => Self::Setting {
                equipment,
                setting,
                old: new,
                new: old,
            },
            Self::Added { equipment } => Self::Removed { equipment },
            Self::Moved { equipment } => Self::Moved { equipment },
            Self::Replaced {
                equipment,
                old,
                new,
            } => Self::Replaced {
                equipment,
                old: new,
                new: old,
            },
            Self::Removed { equipment } => Self::Added { equipment },
            Self::Connected { connection } => Self::Disconnected { connection },
            Self::Disconnected { connection } => Self::Connected { connection },
            Self::Protocol {
                equipment,
                protocol,
                on,
            } => Self::Protocol {
                equipment,
                protocol,
                on: !on,
            },
            Self::Weather { old, new } => Self::Weather { old: new, new: old },
        }
    }
}

/// A building after an [`Edit`].
#[derive(Debug)]
pub(crate) struct Edited {
    pub building: Building,
    /// Empty when everything was like that already.
    pub changes: Vec<BuildingChange>,
    pub setting: Option<ChangedSetting>,
}

/// The setting that an edit is about, also when it had that value already.
#[derive(Debug)]
pub(crate) struct ChangedSetting {
    pub equipment: Id,
    pub setting: Id,
    pub value: Value,
    /// What must get the same value in the running building.
    pub points: Vec<PointId>,
}

impl Building {
    /// This building with real weather from its start.
    ///
    /// # Errors
    /// Why there is no such weather.
    pub fn with_weather(&self, weather: RealWeather) -> Result<Self, String> {
        Ok(self.edited(Edit::UseWeather(weather))?.building)
    }

    /// This building with other types of equipment. Equipment that is there gets the
    /// defaults for sizes and settings that are new in its type, and loses those that are not
    /// there any more. Where the type needs electricity from now on, it is plugged in.
    ///
    /// # Errors
    /// Why the building cannot be with these types, in words for people.
    pub(crate) fn with_types(&self, types: Library) -> Result<Self, String> {
        let mut building = self.clone();
        let mut need_power = Vec::new();
        for equipment in &mut building.equipment {
            let its_type = types.get(&equipment.type_id);
            let Some(new) = its_type.filter(|it| self.types.get(&equipment.type_id) != Some(*it))
            else {
                continue;
            };
            for (values, specs, defaults) in [
                (&mut equipment.sizes, &new.sizes, &new.defaults.sizes),
                (
                    &mut equipment.settings,
                    &new.settings,
                    &new.defaults.settings,
                ),
            ] {
                values.retain(|id, _| specs.iter().any(|it| it.id == *id));
                add_defaults(values, defaults);
            }
            let old = self.types.get(&equipment.type_id);
            if new.power.is_some() && old.is_some_and(|it| it.power.is_none()) {
                need_power.push(equipment.id.clone());
            }
        }
        building.types = types;
        for equipment in need_power {
            building.plug_in(&equipment)?;
        }
        let mut problems = Vec::new();
        check::check_all(&building, &mut problems);
        if problems.is_empty() {
            problems.extend(building.cut_off_since(self));
        }
        if problems.is_empty() {
            Ok(building)
        } else {
            Err(reasons(&problems))
        }
    }

    /// Gives equipment the settings that have come to its type since the building was written,
    /// where the type has a default for them.
    pub(super) fn add_new_settings(&mut self) {
        for equipment in &mut self.equipment {
            if let Some(its_type) = self.types.get(&equipment.type_id) {
                add_defaults(&mut equipment.settings, &its_type.defaults.settings);
            }
        }
    }

    /// This building after `edit`.
    ///
    /// # Errors
    /// Why it cannot be made, in words for the person who asked.
    pub(crate) fn edited(&self, edit: Edit) -> Result<Edited, String> {
        let mut building = self.clone();
        let mut problems = Vec::new();
        let mut setting = None;
        // Only for what is put somewhere now. A building that was made before this was
        // checked must still open, and must be possible to change.
        let mut placed = None;
        let changes = match edit {
            Edit::Resize { equipment, sizes } => {
                let index = building.place_of(&equipment)?;
                let before = building.box_of(index);
                let (it, specs) = building.with_specs(&equipment, |it| &it.sizes)?;
                let mut changes = Vec::new();
                for (size, new) in sizes {
                    if let Some(old) = change_value(&mut it.sizes, &specs, "size", &size, new)? {
                        let equipment = equipment.clone();
                        changes.push(BuildingChange::Size {
                            equipment,
                            size,
                            old,
                            new,
                        });
                    }
                }
                if building.box_of(index) != before {
                    // It is longer or shorter now, so its ports are in other places.
                    building.keep_between_walls(index);
                    building.lay_again(&equipment);
                    placed = Some(index);
                }
                changes
            }
            Edit::Add {
                mut equipment,
                connections,
            } => {
                if let Some(its_type) = building.types.get(&equipment.type_id) {
                    let defaults = &its_type.defaults;
                    add_defaults(&mut equipment.sizes, &defaults.sizes);
                    add_defaults(&mut equipment.settings, &defaults.settings);
                }
                problems.extend(problems_with(&equipment));
                let id = equipment.id.clone();
                placed = Some(building.equipment.len());
                building.equipment.push(equipment);
                building.connections.extend(connections);
                building.plug_in(&id)?;
                vec![BuildingChange::Added { equipment: id }]
            }
            Edit::Move {
                equipment,
                room,
                position,
                rotation_deg,
            } => {
                let index = building.place_of(&equipment)?;
                let it = &mut building.equipment[index];
                let before = it.clone();
                it.room = room;
                it.position = position;
                it.rotation_deg = rotation_deg;
                problems.extend(problems_with(it));
                placed = Some(index);
                if *it == before {
                    vec![]
                } else {
                    if problems.is_empty() {
                        building.lay_again(&equipment);
                    }
                    vec![BuildingChange::Moved { equipment }]
                }
            }
            Edit::Replace {
                equipment,
                type_id,
                sizes,
            } => {
                let index = building.place_of(&equipment)?;
                let old = building.equipment[index].type_id.clone();
                if old == type_id {
                    let edit = Edit::Resize { equipment, sizes };
                    return self.edited(edit);
                }
                building.replace(index, &type_id, sizes)?;
                placed = Some(index);
                vec![BuildingChange::Replaced {
                    equipment,
                    old,
                    new: type_id,
                }]
            }
            Edit::Remove { equipment } => {
                let index = building.place_of(&equipment)?;
                building.equipment.remove(index);
                let its_own = |it: &Connection| it.from.id == equipment || it.to.id == equipment;
                building.connections.retain(|it| !its_own(it));
                for gateway in &mut building.equipment {
                    gateway.devices.retain(|it| it.device != equipment);
                }
                vec![BuildingChange::Removed { equipment }]
            }
            Edit::Connect { connection } => {
                let id = connection.id.clone();
                building.connections.push(connection);
                vec![BuildingChange::Connected { connection: id }]
            }
            Edit::ConnectTo { equipment, ends } => {
                let (gone, new) = building.connect_ports(&equipment, ends)?;
                let gone = gone.into_iter();
                let gone = gone.map(|connection| BuildingChange::Disconnected { connection });
                let new = new.into_iter();
                let new = new.map(|connection| BuildingChange::Connected { connection });
                gone.chain(new).collect()
            }
            Edit::Disconnect { connection } => {
                let mut all = building.connections.iter();
                let index = all.position(|it| it.id == connection);
                let index = index.ok_or_else(|| {
                    format!("there is no connection with the id \"{connection}\"")
                })?;
                building.connections.remove(index);
                vec![BuildingChange::Disconnected { connection }]
            }
            Edit::ChangeSetting {
                equipment,
                setting: id,
                value,
            } => {
                let (changes, changed) = building.change_setting(equipment, id, value)?;
                setting = Some(changed);
                changes
            }
            Edit::MoveByHand {
                equipment,
                actuator,
                value,
            } => {
                let id = building.moved_by_hand(&equipment, &actuator)?;
                let (changes, changed) = building.change_setting(equipment, id, value)?;
                setting = Some(changed);
                changes
            }
            Edit::SetProtocol {
                equipment,
                protocol,
                on,
            } => {
                let is_change = building.set_protocol(&equipment, protocol, on)?;
                let change = is_change.then_some(BuildingChange::Protocol {
                    equipment,
                    protocol,
                    on,
                });
                change.into_iter().collect()
            }
            Edit::UseWeather(weather) => {
                let new = Some(weather);
                let old = building.weather.clone();
                building.weather.clone_from(&new);
                let is_change = old != new;
                let change = is_change.then_some(BuildingChange::Weather { old, new });
                change.into_iter().collect()
            }
        };
        check::check_all(&building, &mut problems);
        if problems.is_empty() {
            problems.extend(building.cut_off_since(self));
        }
        if let Some(index) = placed.filter(|_| problems.is_empty()) {
            problems.extend(check::check_place(&building, index));
        }
        if problems.is_empty() {
            Ok(Edited {
                building,
                changes,
                setting,
            })
        } else {
            Err(reasons(&problems))
        }
    }

    /// Puts equipment of another type in the place of that with this `index`.
    fn replace(
        &mut self,
        index: usize,
        type_id: &Id,
        sizes: BTreeMap<Id, Value>,
    ) -> Result<(), String> {
        let new = self.types.get(type_id).cloned();
        let new =
            new.ok_or_else(|| format!("there is no equipment type with the id \"{type_id}\""))?;
        let old = self.type_of(&self.equipment[index]).clone();
        let it = &mut self.equipment[index];
        it.type_id = type_id.clone();
        it.sizes = new.defaults.sizes.clone();
        for (size, value) in sizes {
            change_value(&mut it.sizes, &new.sizes, "size", &size, value)?;
        }
        let same = |id: &Id| {
            let kind = |specs: &[ValueSpec]| {
                let spec = specs.iter().find(|it| it.id == *id);
                spec.map(|it| it.kind.clone())
            };
            kind(&new.settings).is_some_and(|it| kind(&old.settings) == Some(it))
        };
        it.settings.retain(|id, _| same(id));
        add_defaults(&mut it.settings, &new.defaults.settings);
        let mut rooms = self.rooms.iter();
        let room = rooms.find(|room| it.room.as_ref() == Some(&room.id));
        match room {
            Some(room)
                if old
                    .look
                    .below_ceiling_m
                    .or(new.look.below_ceiling_m)
                    .is_some() =>
            {
                it.position.z_m = room.position.z_m + new.look.height_in(room.size.height_m);
            }
            _ => it.position.z_m += new.look.above_floor_m - old.look.above_floor_m,
        }
        // Its back stays where it was, which is against the wall for most equipment.
        let backwards = (old.look.size.depth_m - new.look.size.depth_m) / 2.0;
        let (sin, cos) = it.rotation_deg.to_radians().sin_cos();
        it.position.x_m -= backwards * sin;
        it.position.y_m += backwards * cos;
        self.keep_between_walls(index);

        // The new port for each old one: the same one, or else the only one that is like it.
        let mut ports = BTreeMap::new();
        for port in &old.connections {
            let is_like_it = |it: &&Port| {
                let has_same_line =
                    it.line.is_none() || port.line.is_none() || it.line == port.line;
                it.medium == port.medium && it.direction == port.direction && has_same_line
            };
            let like_it: Vec<_> = new.connections.iter().filter(is_like_it).collect();
            let same = like_it.iter().find(|it| it.id == port.id);
            let only = || (like_it.len() == 1).then(|| &like_it[0]);
            if let Some(found) = same.or_else(only) {
                ports.insert(port.id.clone(), found.id.clone());
            }
        }
        let id = self.equipment[index].id.clone();
        self.connections.retain_mut(|connection| {
            let ends = [&mut connection.from, &mut connection.to];
            ends.into_iter().all(|end| {
                if end.id != id {
                    return true;
                }
                let port = ports.get(&end.port);
                port.map(|it| end.port = it.clone()).is_some()
            })
        });
        self.lay_again(&id);
        self.plug_in(&id)
    }

    /// The box around the equipment with this `index`, before it is turned.
    fn box_of(&self, index: usize) -> LookSize {
        let equipment = &self.equipment[index];
        self.type_of(equipment).box_around(equipment)
    }

    /// How far equipment reaches from its middle, towards the east and towards the north.
    pub(super) fn reach(&self, equipment: &Equipment) -> [f64; 2] {
        let size = self.type_of(equipment).box_around(equipment);
        let (sin, cos) = equipment.rotation_deg.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        [
            (size.width_m * cos + size.depth_m * sin) / 2.0,
            (size.width_m * sin + size.depth_m * cos) / 2.0,
        ]
    }

    /// Moves equipment that reaches into a wall of its room just far enough out of it. What
    /// is larger than the room stays where it is, and `check_place` refuses it.
    fn keep_between_walls(&mut self, index: usize) {
        let [east, north] = self.reach(&self.equipment[index]);
        let it = &mut self.equipment[index];
        let room = self
            .rooms
            .iter()
            .find(|room| it.room.as_ref() == Some(&room.id));
        let Some(room) = room else { return };
        let (corner, size) = (room.position, room.size);
        for (at, start, length, reach) in [
            (&mut it.position.x_m, corner.x_m, size.width_m, east),
            (&mut it.position.y_m, corner.y_m, size.depth_m, north),
        ] {
            let (first, last) = (start + reach, start + length - reach);
            if first <= last {
                *at = at.clamp(first, last);
            }
        }
    }

    fn change_setting(
        &mut self,
        equipment: Id,
        setting: Id,
        value: Value,
    ) -> Result<(Vec<BuildingChange>, ChangedSetting), String> {
        let (it, specs) = self.with_specs(&equipment, |it| &it.settings)?;
        let old = change_value(&mut it.settings, &specs, "setting", &setting, value)?;
        let change = old.map(|old| BuildingChange::Setting {
            equipment: equipment.clone(),
            setting: setting.clone(),
            old,
            new: value,
        });
        let its_type = self.type_of(&self.equipment[self.place_of(&equipment)?]);
        let points = its_type.points_set_by(&setting);
        let points = points.map(|it| PointId::new(equipment.clone(), it.clone()));
        let points = points.collect();
        let changed = ChangedSetting {
            equipment,
            setting,
            value,
            points,
        };
        Ok((change.into_iter().collect(), changed))
    }

    /// Returns whether it was not like that already.
    fn set_protocol(
        &mut self,
        equipment: &Id,
        protocol: ProtocolName,
        on: bool,
    ) -> Result<bool, String> {
        let index = self.place_of(equipment)?;
        let its_type = self.type_of(&self.equipment[index]);
        if its_type.network.own().is_some() {
            return Err(format!(
                "the program of \"{equipment}\" answers on the network itself, so only that can change what it speaks"
            ));
        }
        if its_type.points.is_empty() {
            return Err(format!("\"{equipment}\" has no points on the network"));
        }
        let usual = its_type.usual_protocols();
        let mut protocols = self.protocols_of(&self.equipment[index]);
        let is_change = if on {
            protocols.insert(protocol)
        } else {
            protocols.remove(&protocol)
        };
        // Nobody has chosen anything when it is as it would be anyway.
        self.equipment[index].protocols = (protocols != usual).then_some(protocols);
        Ok(is_change)
    }

    /// The setting that says where `actuator` stands.
    fn moved_by_hand(&self, equipment: &Id, actuator: &Id) -> Result<Id, String> {
        let its_type = self.type_of(&self.equipment[self.place_of(equipment)?]);
        let mut actuators = its_type.actuators.iter();
        match actuators.find(|it| it.id == *actuator).map(|it| &it.by) {
            Some(MovedBy::Hand { setting }) => Ok(setting.clone()),
            Some(MovedBy::Motor(_)) => Err(format!(
                "\"{actuator}\" of \"{equipment}\" has a motor, so a hand cannot move it"
            )),
            None => Err(format!("\"{equipment}\" has no actuator \"{actuator}\"")),
        }
    }

    pub(super) fn place_of(&self, equipment: &Id) -> Result<usize, String> {
        let place = self.equipment.iter().position(|it| it.id == *equipment);
        place.ok_or_else(|| format!("there is no equipment with the id \"{equipment}\""))
    }

    /// A piece of equipment, and what its type says about its sizes or settings.
    fn with_specs(
        &mut self,
        equipment: &Id,
        specs: impl Fn(&crate::equipment::EquipmentType) -> &Vec<ValueSpec>,
    ) -> Result<(&mut Equipment, Vec<ValueSpec>), String> {
        let index = self.place_of(equipment)?;
        let specs = specs(self.type_of(&self.equipment[index])).clone();
        Ok((&mut self.equipment[index], specs))
    }
}

/// What is wrong with the values of `equipment` themselves.
fn problems_with(equipment: &Equipment) -> Vec<Problem> {
    let Err(report) = equipment.validate() else {
        return Vec::new();
    };
    let problems = report
        .iter()
        .map(|(path, error)| Problem::new(EQUIPMENT, format!("equipment.{path}"), error.message()));
    problems.collect()
}

/// Fills in what `values` lack.
fn add_defaults(values: &mut Values, defaults: &Values) {
    for (id, default) in defaults {
        let value = values.entry(id.clone());
        value.or_insert_with(|| default.clone());
    }
}

/// Sets one of `values`, and returns the old one. `None` when it was the same.
fn change_value(
    values: &mut Values,
    specs: &[ValueSpec],
    what: &str,
    id: &Id,
    new: Value,
) -> Result<Option<Value>, String> {
    let Some(spec) = specs.iter().find(|it| it.id == *id) else {
        let known: Vec<_> = specs.iter().map(|it| it.id.as_str()).collect();
        return Err(format!(
            "there is no {what} \"{id}\" here. Known: {}",
            if known.is_empty() {
                "none".to_owned()
            } else {
                known.join(", ")
            }
        ));
    };
    if let Some(problem) = spec.kind.problem_with(new) {
        return Err(format!("the {what} \"{id}\": {problem}"));
    }
    let unit = match &spec.kind {
        ValueKind::Number { unit, .. } => Some(unit.clone()),
        ValueKind::Switch => None,
    };
    let quantity = Quantity {
        value: new,
        unit,
        // The old source says nothing about the new value.
        source: None,
    };
    let old = values.get(id).map(|it| it.value);
    if old == Some(new) {
        return Ok(None);
    }
    values.insert(id.clone(), quantity);
    Ok(old)
}

fn reasons(problems: &[Problem]) -> String {
    let texts: Vec<_> = problems.iter().map(reason).collect();
    texts.join("; ")
}

/// What is wrong, for someone who does not see the files. The place in a list says
/// nothing to them, but the field within it does.
fn reason(problem: &Problem) -> String {
    let lists = [EQUIPMENT, CONNECTIONS].contains(&problem.file.as_str());
    match problem.field.split_once('.') {
        Some((_, field)) if lists => format!("{field}: {}", problem.message),
        _ => problem.message.clone(),
    }
}
