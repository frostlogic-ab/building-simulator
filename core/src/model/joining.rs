//! What a port of equipment can be connected to, and what is not connected yet.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use super::connection::{Connection, Direction, End, Medium, Port};
use super::equipment::Equipment;
use super::file::CONNECTIONS;
use super::room::air_space_ports;
use super::routing::{Laid, route};
use super::values::{Quantity, Value};
use super::{Building, Id, OUTDOOR, Problem};
use crate::equipment::has_electricity;

/// A port of a piece of equipment, with everything that it can be connected to.
#[derive(Clone, Debug, PartialEq)]
pub struct PortPoints {
    pub port: Id,
    pub medium: Medium,
    pub direction: Direction,
    /// Whether the equipment does nothing until this is connected.
    pub required: bool,
    /// What it is connected to now.
    pub connected_to: Vec<End>,
    /// What suits it, the best first.
    pub points: Vec<ConnectionPoint>,
}

/// A place where a port can be connected.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionPoint {
    pub at: End,
    /// Of the pipe or the duct to there, in metres.
    pub length_m: f64,
    /// Whether what is there works. Otherwise it waits for a connection itself.
    pub is_at_work: bool,
}

impl Building {
    /// Whether everything that this equipment needs is connected. Without that, it does
    /// nothing, and neither do its pipes and ducts.
    pub fn is_connected(&self, equipment: &Equipment) -> bool {
        self.open_ports(equipment).next().is_none()
    }

    /// The ports of this equipment that must be connected and are not.
    pub fn open_ports<'a>(&'a self, equipment: &'a Equipment) -> impl Iterator<Item = &'a Port> {
        let ports = self.type_of(equipment).connections.iter();
        ports.filter(|it| it.required && !self.has_connection(&equipment.id, &it.id))
    }

    fn has_connection(&self, equipment: &Id, port: &Id) -> bool {
        let mut connections = self.connections.iter();
        let is_here = |it: &End| it.id == *equipment && it.port == *port;
        connections.any(|it| is_here(&it.from) || is_here(&it.to))
    }

    /// One problem for each port that must be connected and is not. The building can run
    /// with them: the equipment does nothing until it is connected.
    pub fn unconnected(&self) -> Vec<Problem> {
        let open = self.equipment.iter().flat_map(|equipment| {
            let ports = self.open_ports(equipment);
            ports.map(|port| (&equipment.id, &port.id))
        });
        let open: BTreeSet<_> = open.collect();
        open.into_iter().map(is_open).collect()
    }

    /// What `self` would cut off that is in use in `before`, straight or because all that it
    /// is connected to waits for a connection itself. It tells where that begins, and not
    /// what else stops then.
    pub(super) fn cut_off_since(&self, before: &Self) -> Vec<Problem> {
        let ids = |building: &Self| -> BTreeSet<Id> {
            let all = building.equipment.iter();
            all.map(|it| it.id.clone()).collect()
        };
        let (was_in_use, is_in_use) = (ids(&before.at_work()), ids(&self.at_work()));
        // Equipment that something else has taken the place of is new.
        let is_same = |equipment: &Equipment| {
            let mut all = before.equipment.iter();
            all.any(|it| it.id == equipment.id && it.type_id == equipment.type_id)
        };
        let waiting: BTreeSet<_> = ids(self).difference(&is_in_use).cloned().collect();
        let cut_off = self
            .equipment
            .iter()
            .filter(|it| waiting.contains(&it.id) && was_in_use.contains(&it.id) && is_same(it));
        let cut_off: Vec<_> = cut_off.collect();
        let has_waited = |id: &Id| !cut_off.iter().any(|it| it.id == *id);
        let mut problems = BTreeMap::new();
        for equipment in &cut_off {
            let ports = self.type_of(equipment).connections.iter();
            for port in ports.filter(|it| it.required) {
                let here = End {
                    id: equipment.id.clone(),
                    port: port.id.clone(),
                };
                let others: BTreeSet<_> = self.others_at(&here).map(|it| &it.id).collect();
                let begins_here = others.iter().any(|it| has_waited(it));
                if others.is_empty() {
                    problems.insert(here, is_open((&equipment.id, &port.id)));
                } else if begins_here && others.iter().all(|it| waiting.contains(*it)) {
                    let others: Vec<_> = others.iter().map(|it| format!("\"{it}\"")).collect();
                    let message = format!(
                        "the port \"{}\" of \"{}\", which is in use, would be connected only to {}, which waits for a connection itself",
                        port.id,
                        equipment.id,
                        others.join(" and ")
                    );
                    let problem = Problem::new(CONNECTIONS, "connections", message);
                    problems.insert(here, problem);
                }
            }
        }
        problems.into_values().collect()
    }

    /// This building without the equipment that is not connected, and without the pipes
    /// and ducts of that. What is connected only to such equipment does nothing either, so
    /// it is not here. It is what the physics has.
    pub(crate) fn at_work(&self) -> Cow<'_, Self> {
        let mut building = Cow::Borrowed(self);
        loop {
            let all = building.equipment.iter();
            let open = all.filter(|it| !building.is_connected(it));
            let open: BTreeSet<_> = open.map(|it| it.id.clone()).collect();
            if open.is_empty() {
                return building;
            }
            let rest = building.to_mut();
            rest.equipment.retain(|it| !open.contains(&it.id));
            let is_open = |it: &End| open.contains(&it.id);
            rest.connections
                .retain(|it| !is_open(&it.from) && !is_open(&it.to));
        }
    }

    /// What each port of this equipment can be connected to. What is on the same line of
    /// the building comes first, then what works, and of those the nearest.
    ///
    /// # Errors
    /// If there is no such equipment.
    pub fn connection_points(&self, equipment: &Id) -> Result<Vec<PortPoints>, String> {
        let index = self.place_of(equipment)?;
        let equipment = &self.equipment[index];
        let ports = self.type_of(equipment).connections.iter();
        let ports = ports.map(|port| {
            let here = End {
                id: equipment.id.clone(),
                port: port.id.clone(),
            };
            PortPoints {
                port: port.id.clone(),
                medium: port.medium,
                direction: port.direction,
                required: port.required,
                connected_to: self.others_at(&here).cloned().collect(),
                points: self.points_for(equipment, port),
            }
        });
        let is_shown = |it: &PortPoints| it.required || !it.points.is_empty();
        Ok(ports.filter(is_shown).collect())
    }

    fn points_for(&self, equipment: &Equipment, port: &Port) -> Vec<ConnectionPoint> {
        let here = End {
            id: equipment.id.clone(),
            port: port.id.clone(),
        };
        // Heat and the network have no pipes that can be laid.
        if matches!(port.medium, Medium::Heat | Medium::Network) {
            return Vec::new();
        }
        let line = self.line_of(&here);
        let laid = self.laid(equipment, port);
        let spaces = std::iter::once(OUTDOOR).chain(self.rooms.iter().map(|it| it.id.as_str()));
        let spaces = spaces.flat_map(|id| {
            let id = Id::try_from(id.to_owned()).expect("a valid id");
            air_space_ports()
                .into_iter()
                .map(move |it| (id.clone(), it, true))
        });
        let at_work = self.at_work();
        let others = self.equipment.iter().filter(|it| it.id != equipment.id);
        let others = others.flat_map(|it| {
            let works = at_work.equipment.iter().any(|other| other.id == it.id);
            let ports = self.type_of(it).connections.iter().cloned();
            ports.map(move |port| (it.id.clone(), port, works))
        });
        let mut points: Vec<_> = others
            .chain(spaces)
            .filter(|(_, it, _)| {
                it.medium == port.medium
                    && (it.direction == Direction::Both || it.direction != port.direction)
            })
            .filter_map(|(id, it, works)| {
                let at = End { id, port: it.id };
                let its_line = self.line_of(&at);
                if line.is_some() && its_line.is_some() && line != its_line {
                    return None;
                }
                let length_m = route(self, &here, &at, laid).length_m;
                let order = (line.is_some() && its_line.is_none(), !works);
                let point = ConnectionPoint {
                    at,
                    length_m,
                    is_at_work: works,
                };
                Some((order, point))
            })
            .collect();
        points.sort_by(|(a, one), (b, other)| {
            let far = one.length_m.total_cmp(&other.length_m);
            a.cmp(b).then(far).then_with(|| one.at.cmp(&other.at))
        });
        points.into_iter().map(|(_, it)| it).collect()
    }

    /// The line of the building that a port is on, such as `heating-supply`. A port whose
    /// type does not say it, such as that of a valve, is on the line of what it is
    /// connected to, straight or through other valves. `None` when nothing tells.
    pub fn line_of(&self, end: &End) -> Option<Id> {
        let mut seen = BTreeSet::from([end.clone()]);
        let mut now = vec![end.clone()];
        while !now.is_empty() {
            let lines = now.iter().filter_map(|it| self.port_at(it)?.line.clone());
            let lines: BTreeSet<_> = lines.collect();
            match lines.len() {
                0 => {}
                1 => return lines.into_iter().next(),
                _ => return None,
            }
            let next = now.iter().flat_map(|it| {
                let other = self.other_side_of(it);
                self.others_at(it).cloned().chain(other)
            });
            now = next.filter(|it| seen.insert(it.clone())).collect();
        }
        None
    }

    /// What is connected to this port.
    fn others_at<'a>(&'a self, end: &'a End) -> impl Iterator<Item = &'a End> {
        self.connections.iter().filter_map(move |it| {
            if it.from == *end {
                Some(&it.to)
            } else {
                (it.to == *end).then_some(&it.from)
            }
        })
    }

    fn port_at(&self, end: &End) -> Option<&Port> {
        let equipment = self.equipment.iter().find(|it| it.id == end.id)?;
        let mut ports = self.type_of(equipment).connections.iter();
        ports.find(|it| it.id == end.port)
    }

    /// The other port of equipment that only lets something through, such as a valve: it
    /// has two ports for it, and says of neither which line it is on.
    fn other_side_of(&self, end: &End) -> Option<End> {
        let equipment = self.equipment.iter().find(|it| it.id == end.id)?;
        let ports = &self.type_of(equipment).connections;
        let medium = ports.iter().find(|it| it.id == end.port)?.medium;
        let same: Vec<_> = ports.iter().filter(|it| it.medium == medium).collect();
        let [a, b] = same[..] else {
            return None;
        };
        let other = if a.id == end.port { b } else { a };
        (a.line.is_none() && b.line.is_none()).then(|| End {
            id: end.id.clone(),
            port: other.id.clone(),
        })
    }

    /// The pipe or duct for this port: as wide as that of the same port of other equipment of
    /// the same type, and beside those of the other ports.
    fn laid(&self, equipment: &Equipment, port: &Port) -> Laid {
        let ports = self.type_of(equipment).connections.iter();
        let same = ports.filter(|it| it.medium == port.medium);
        let lane = same.map(|it| &it.id).position(|it| *it == port.id);
        let width = match self.width(equipment, port).value {
            Value::Number(width) => width / 1000.0,
            Value::Switch(_) => unreachable!("the values are checked"),
        };
        Laid {
            medium: port.medium,
            // A cable is given by its area, and is always thin.
            diameter_m: if port.medium == Medium::Electricity {
                0.01
            } else {
                width
            },
            lane: lane.unwrap_or(0),
        }
    }

    /// The size of a new connection that is not its length.
    fn width(&self, equipment: &Equipment, port: &Port) -> Quantity {
        let is_like_it = |end: &End| {
            let mut all = self.equipment.iter();
            let other = all.find(|it| it.id == end.id);
            end.port == port.id && other.is_some_and(|it| it.type_id == equipment.type_id)
        };
        let id = width_of(port.medium);
        let mut connections = self.connections.iter();
        let like_it = connections.find(|it| is_like_it(&it.from) || is_like_it(&it.to));
        if let Some(width) = like_it.and_then(|it| it.sizes.get(id)) {
            return Quantity {
                source: Some("The same as for other equipment of this type".to_owned()),
                ..width.clone()
            };
        }
        let (value, unit, reason) = match port.medium {
            Medium::Air => (160.0, "mm", "about 2.5 m/s at 50 l/s"),
            Medium::Electricity => (2.5, "mm²", "common for one group of 16 A"),
            Medium::Refrigerant => (10.0, "mm", "common for a few kW"),
            Medium::Drain => (32.0, "mm", "common for the melted frost of one unit"),
            _ => (16.0, "mm", "about 0.2 m/s at 1.5 kW and 55/45 °C"),
        };
        Quantity {
            value: Value::Number(value),
            unit: Some(unit.to_owned()),
            source: Some(format!("Assumption: {reason}")),
        }
    }

    /// Connects these ports of `equipment` in place of what was connected to them, and lays
    /// the pipes and ducts. Gives the ids of the connections that went and of those that came.
    pub(super) fn connect_ports(
        &mut self,
        equipment: &Id,
        ends: BTreeMap<Id, End>,
    ) -> Result<(Vec<Id>, Vec<Id>), String> {
        let index = self.place_of(equipment)?;
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        for (port, to) in ends {
            let here = End {
                id: equipment.clone(),
                port: port.clone(),
            };
            let now: Vec<_> = self.others_at(&here).cloned().collect();
            if now == [to.clone()] {
                continue;
            }
            let found = self.port_at(&here).cloned();
            let found = found.ok_or_else(|| format!("\"{equipment}\" has no port \"{port}\""))?;
            if matches!(found.medium, Medium::Heat | Medium::Network) {
                return Err(format!(
                    "nothing can be laid to the port \"{port}\" of \"{equipment}\", which is for {}",
                    found.medium
                ));
            }
            self.check_exists(&to)?;
            if to.id == *equipment {
                return Err(format!("\"{equipment}\" cannot be connected to itself"));
            }
            let of_port = |it: &Connection| it.from == here || it.to == here;
            let old = self.connections.iter().filter(|it| of_port(it));
            gone.extend(old.map(|it| it.id.clone()));
            self.connections.retain(|it| !of_port(it));

            let id = self.free_connection_id(&here, found.medium);
            let is_from = match found.direction {
                Direction::In => false,
                Direction::Out => true,
                Direction::Both => self
                    .port_at(&to)
                    .is_some_and(|it| it.direction == Direction::In),
            };
            let (from, to) = if is_from { (here, to) } else { (to, here) };
            let laid = self.laid(&self.equipment[index], &found);
            let width = self.width(&self.equipment[index], &found);
            let mut connection = Connection {
                id: id.clone(),
                medium: found.medium,
                from,
                to,
                sizes: [(id_of(width_of(found.medium)), width)].into(),
                route: Vec::new(),
            };
            self.lay(&mut connection, laid);
            self.connections.push(connection);
            new.push(id);
        }
        Ok((gone, new))
    }

    /// Connects `equipment` to the electricity, if it needs any and has none. Nothing happens
    /// in a building without an electricity supply, where everything has power.
    pub(super) fn plug_in(&mut self, equipment: &Id) -> Result<(), String> {
        let place = self.equipment.iter().find(|it| it.id == *equipment);
        // What is wrong with it, the check of the building says.
        let Some(place) = place.filter(|it| self.types.contains_key(&it.type_id)) else {
            return Ok(());
        };
        let its_type = self.type_of(place);
        let is_inlet = |port: &&Port| {
            let power = its_type.power.as_ref();
            port.medium == Medium::Electricity && power.is_some_and(|it| it.from == port.id)
        };
        let Some(port) = its_type.connections.iter().find(is_inlet) else {
            return Ok(());
        };
        if !has_electricity(self) || self.has_connection(equipment, &port.id) {
            return Ok(());
        }
        let points = self.points_for(place, port);
        let Some(nearest) = points.into_iter().next() else {
            return Ok(());
        };
        let ends = [(port.id.clone(), nearest.at)].into();
        self.connect_ports(equipment, ends).map(|_| ())
    }

    /// Lays everything that is connected to `equipment` again, from where that stands now.
    pub(super) fn lay_again(&mut self, equipment: &Id) {
        for index in 0..self.connections.len() {
            let mut connection = self.connections[index].clone();
            let end = [&connection.from, &connection.to];
            let Some(end) = end.into_iter().find(|it| it.id == *equipment) else {
                continue;
            };
            let known = self.equipment.iter().find(|it| it.id == *equipment);
            let (Some(known), Some(port)) = (known, self.port_at(end)) else {
                continue;
            };
            if matches!(port.medium, Medium::Heat | Medium::Network) {
                continue;
            }
            let mut laid = self.laid(known, port);
            let width = connection.sizes.get("diameter").map(|it| it.value);
            if let Some(Value::Number(width)) = width {
                laid.diameter_m = width / 1000.0;
            }
            self.lay(&mut connection, laid);
            self.connections[index] = connection;
        }
    }

    fn lay(&self, connection: &mut Connection, laid: Laid) {
        let route = route(self, &connection.from, &connection.to, laid);
        connection.route = route.points;
        let length = Quantity {
            value: Value::Number(route.length_m),
            unit: Some("m".to_owned()),
            source: Some("Calculated: the length of the route".to_owned()),
        };
        connection.sizes.insert(id_of("length"), length);
    }

    /// Whether something is there. What else is wrong with it, the check of the building
    /// says.
    fn check_exists(&self, end: &End) -> Result<(), String> {
        let is_space = end.id.as_str() == OUTDOOR || self.rooms.iter().any(|it| it.id == end.id);
        if is_space || self.equipment.iter().any(|it| it.id == end.id) {
            Ok(())
        } else {
            let id = &end.id;
            Err(format!(
                "there is no room or equipment with the id \"{id}\""
            ))
        }
    }

    fn free_connection_id(&self, end: &End, medium: Medium) -> Id {
        let kind = match medium {
            Medium::Air => "duct",
            Medium::Electricity => "cable",
            _ => "pipe",
        };
        let name = format!("{}-{}-{kind}", end.id, end.port);
        let is_free = |name: &str| !self.connections.iter().any(|it| it.id.as_str() == name);
        let mut names =
            std::iter::once(name.clone()).chain((2..).map(|number| format!("{name}-{number}")));
        id_of(&names.find(|it| is_free(it)).expect("there is always one"))
    }
}

/// The size of a connection beside its length.
fn width_of(medium: Medium) -> &'static str {
    match medium {
        Medium::Electricity => "cross-section",
        _ => "diameter",
    }
}

fn is_open((equipment, port): (&Id, &Id)) -> Problem {
    let message = format!("nothing is connected to the port \"{port}\" of \"{equipment}\"");
    Problem::new(CONNECTIONS, "connections", message)
}

fn id_of(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}
