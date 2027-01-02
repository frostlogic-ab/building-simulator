//! The rules that involve more than one value: ids, ports, connections and sizes.

use std::collections::{BTreeMap, BTreeSet};

use super::connection::{Connection, Direction, End, Port};
use super::construction::Layer;
use super::exterior::{Entrance, Facade};
use super::file::{BUILDING, CONNECTIONS, CONSTRUCTIONS, EQUIPMENT, ROOMS};
use super::room::{self, Door, Faces, Opening, Position, Room, Side, Window};
use super::values::{Quantity, Value, ValueKind, ValueSpec, Values};
use super::{Building, Id, OUTDOOR, Problem};
use crate::equipment::description::{ModbusServer, OwnServer};
use crate::equipment::{self, Library};

/// Rounding in sums of decimal numbers, in metres.
const TOLERANCE_M: f64 = 1e-9;

/// Adds everything that is wrong with `building` to `problems`.
pub(super) fn check_all(building: &Building, problems: &mut Vec<Problem>) {
    problems.extend(check(building, &building.types));
    // Only a building without mistakes can be put together.
    if problems.is_empty() {
        problems.extend(equipment::problems_in(building));
    }
}

fn check(building: &Building, library: &Library) -> Vec<Problem> {
    let mut problems = Vec::new();
    let settings = Building::setting_specs();
    check_values(
        BUILDING,
        "settings",
        &building.settings,
        &settings,
        Missing::Refused,
        &mut problems,
    );
    let problem = building.weather.as_ref().and_then(|it| it.problem());
    problems.extend(
        problem.map(|(field, text)| Problem::new(BUILDING, format!("weather.{field}"), text)),
    );
    let shell = &building.shell;
    check_entrance(building, "entrance", &shell.entrance, &mut problems);
    check_entrance(building, "goods_door", &shell.goods_door, &mut problems);
    check_ids(building, &mut problems);
    check_window_types(building, &mut problems);
    check_rooms(building, &mut problems);
    check_equipment(building, library, &mut problems);
    check_own_servers(building, library, &mut problems);
    check_gateways(building, library, &mut problems);
    check_connections(building, library, &mut problems);
    problems
}

/// A door into the building must be in the side it is on, as it is above the ground.
fn check_entrance(
    building: &Building,
    field: &str,
    entrance: &Option<Entrance>,
    problems: &mut Vec<Problem>,
) {
    let Some(entrance) = entrance else {
        return;
    };
    let above = |it: &&Room| it.position.z_m + it.size.height_m > TOLERANCE_M;
    let ends = building.rooms.iter().filter(above).map(|it| {
        let (from, length) = match entrance.side {
            Facade::North | Facade::South => (it.position.x_m, it.size.width_m),
            Facade::East | Facade::West => (it.position.y_m, it.size.depth_m),
        };
        (from, from + length)
    });
    let (from, to) = ends.fold((f64::INFINITY, f64::NEG_INFINITY), |all, it| {
        (all.0.min(it.0), all.1.max(it.1))
    });
    let length = (to - from).max(0.0);
    if entrance.offset_m + entrance.width_m > length + TOLERANCE_M {
        let message = format!("must end within the side, which is {length} m long");
        problems.push(Problem::new(BUILDING, format!("shell.{field}"), message));
    }
}

/// Rooms and equipment share their ids, because a connection can end at either.
fn check_ids(building: &Building, problems: &mut Vec<Problem>) {
    let mut report_repeated =
        |file, list, ids: &mut dyn Iterator<Item = &Id>, seen: &mut BTreeSet<Id>| {
            for (index, id) in ids.enumerate() {
                if id.as_str() == OUTDOOR {
                    let message =
                        format!("\"{OUTDOOR}\" is reserved for the air outside the building");
                    problems.push(Problem::new(file, format!("{list}[{index}].id"), message));
                } else if !seen.insert(id.clone()) {
                    let message = format!("the id \"{id}\" is already used");
                    problems.push(Problem::new(file, format!("{list}[{index}].id"), message));
                }
            }
        };

    let mut places = BTreeSet::new();
    let mut rooms = building.rooms.iter().map(|room| &room.id);
    report_repeated(ROOMS, "rooms", &mut rooms, &mut places);
    let mut equipment = building.equipment.iter().map(|equipment| &equipment.id);
    report_repeated(EQUIPMENT, "equipment", &mut equipment, &mut places);

    let mut connections = building.connections.iter().map(|connection| &connection.id);
    report_repeated(
        CONNECTIONS,
        "connections",
        &mut connections,
        &mut BTreeSet::new(),
    );
    let mut constructions = building.constructions.iter().map(|it| &it.id);
    report_repeated(
        CONSTRUCTIONS,
        "constructions",
        &mut constructions,
        &mut BTreeSet::new(),
    );
    let mut window_types = building.window_types.iter().map(|it| &it.id);
    report_repeated(
        CONSTRUCTIONS,
        "window_types",
        &mut window_types,
        &mut BTreeSet::new(),
    );
}

fn check_window_types(building: &Building, problems: &mut Vec<Problem>) {
    for (index, window) in building.window_types.iter().enumerate() {
        let (panes, gaps) = (window.panes.len(), window.gaps.len());
        if panes != gaps + 1 {
            problems.push(Problem::new(
                CONSTRUCTIONS,
                format!("window_types[{index}].gaps"),
                format!("there must be one gap between each pair of panes, but there are {panes} panes and {gaps} gaps"),
            ));
        }
        if building.location.is_some() && window.g_value.is_none() {
            problems.push(Problem::new(
                CONSTRUCTIONS,
                format!("window_types[{index}].g_value"),
                "missing: the building has a location, so the sun shines on it",
            ));
        }
    }
}

fn check_rooms(building: &Building, problems: &mut Vec<Problem>) {
    let settings = Room::setting_specs();
    for (index, room) in building.rooms.iter().enumerate() {
        let path = format!("rooms[{index}]");
        check_values(
            ROOMS,
            &format!("{path}.settings"),
            &room.settings,
            &settings,
            Missing::Allowed,
            problems,
        );
        for (name, side, length, height) in room.sides.with_measures(room.size) {
            let path = format!("{path}.sides.{name}");
            let id = &side.construction;
            if !building.constructions.iter().any(|it| it.id == *id) {
                problems.push(Problem::new(
                    ROOMS,
                    format!("{path}.construction"),
                    format!("there is no construction with the id \"{id}\""),
                ));
            }
            if let Faces::Room(id) = &side.faces {
                let message = if *id == room.id {
                    Some("a room cannot face itself".to_owned())
                } else {
                    match building.rooms.iter().find(|it| it.id == *id) {
                        Some(other) => {
                            check_shared_side(building, room, (name, side), other, (length, height))
                        }
                        None => Some(no_room(id)),
                    }
                };
                problems.extend(
                    message.map(|text| Problem::new(ROOMS, format!("{path}.faces.room"), text)),
                );
            }
            if let Faces::SpaceAt(temperature) = side.faces {
                if !(-50.0..=100.0).contains(&temperature) {
                    let message = "must be from -50 to 100 °C";
                    problems.push(Problem::new(
                        ROOMS,
                        format!("{path}.faces.space-at"),
                        message,
                    ));
                }
                if !side.windows.is_empty() {
                    let message = "a side that faces a space outside the model has no windows";
                    problems.push(Problem::new(ROOMS, format!("{path}.windows"), message));
                }
            }
            check_windows(building, &path, &side.windows, (length, height), problems);
            check_doors(&path, name, side, (length, height), problems);
        }
        for (number, opening) in room.openings.iter().enumerate() {
            let message = problem_with_opening(building, index, number, opening);
            problems.extend(message.map(|(field, text)| {
                Problem::new(ROOMS, format!("{path}.openings[{number}].{field}"), text)
            }));
        }
    }
}

/// How far apart two rooms of one hall can be, for the thickness that a wall would have.
const NEARLY_TOUCHING_M: f64 = 0.5;

/// What is wrong with an opening, and in which field: it must lead to another room that stands
/// beside this one, and may be there only once.
fn problem_with_opening(
    building: &Building,
    index: usize,
    number: usize,
    opening: &Opening,
) -> Option<(&'static str, String)> {
    let room = &building.rooms[index];
    let Opening {
        to,
        width_m,
        height_m,
        ..
    } = opening;
    if *to == room.id {
        return Some(("to", "a room cannot be open to itself".to_owned()));
    }
    let Some(there) = building.rooms.iter().position(|it| it.id == *to) else {
        return Some(("to", no_room(to)));
    };
    let other = &building.rooms[there];
    let before = room.openings[..number].iter().any(|it| it.to == *to);
    let is_there_too = there < index && other.openings.iter().any(|it| it.to == room.id);
    if before || is_there_too {
        let message = format!("the opening between this room and \"{to}\" is already described");
        return Some(("to", message));
    }

    // How much they have in common along each axis. Below zero, it is a gap between them.
    let shared = |from: [f64; 2], length: [f64; 2]| {
        (from[0] + length[0]).min(from[1] + length[1]) - from[0].max(from[1])
    };
    let (here, its) = (room.position, other.position);
    let (size, its_size) = (room.size, other.size);
    let x = shared([here.x_m, its.x_m], [size.width_m, its_size.width_m]);
    let y = shared([here.y_m, its.y_m], [size.depth_m, its_size.depth_m]);
    let z = shared([here.z_m, its.z_m], [size.height_m, its_size.height_m]);
    let (gap, width) = (x.min(y), x.max(y));
    if gap < -NEARLY_TOUCHING_M || width <= 0.0 || z <= 0.0 {
        let message = format!("\"{to}\" does not stand beside this room");
        return Some(("to", message));
    }
    if *width_m > width + TOLERANCE_M {
        let message = format!("the two rooms stand beside each other for only {width:.2} m");
        return Some(("width_m", message));
    }
    if *height_m > z + TOLERANCE_M {
        let message = format!("the two rooms have only {z:.2} m of height in common");
        return Some(("height_m", message));
    }
    None
}

/// What is wrong with a side between two rooms. Both rooms describe it, and it must be
/// the same wall, or heat that leaves one room does not enter the other.
fn check_shared_side(
    building: &Building,
    room: &Room,
    (name, side): (&str, &Side),
    other: &Room,
    size: (f64, f64),
) -> Option<String> {
    let opposite = room::opposite(name);
    let place = format!("the {opposite} side of \"{}\"", other.id);
    let mut sides = other.sides.with_measures(other.size).into_iter();
    let (_, its_side, length, height) = sides.find(|it| it.0 == opposite).expect("six sides");
    if its_side.faces != Faces::Room(room.id.clone()) {
        return Some(format!("{place} does not face \"{}\"", room.id));
    }
    let differs = |a: f64, b: f64| (a - b).abs() > TOLERANCE_M;
    if differs(length, size.0) || differs(height, size.1) {
        return Some(format!(
            "{place} is {length} × {height} m, but this one is {} × {} m",
            size.0, size.1
        ));
    }
    let measures = |windows: &[Window]| -> Vec<_> {
        let windows = windows.iter();
        let windows = windows.map(|it| {
            let place = [it.offset_m, it.sill_m, it.width_m, it.height_m];
            (it.window_type.clone(), place)
        });
        windows.collect()
    };
    if measures(&side.windows) != measures(&its_side.windows) {
        return Some(format!("{place} has other windows"));
    }
    let layers = |id: &Id| {
        let mut all = building.constructions.iter();
        all.find(|it| it.id == *id).map(|it| &it.layers)
    };
    // One that does not exist is reported on its own.
    let (here, there) = (layers(&side.construction)?, layers(&its_side.construction)?);
    let measures = |it: &Layer| {
        [
            it.thickness_m,
            it.conductivity_w_mk,
            it.density_kg_m3,
            it.heat_capacity_j_kgk,
        ]
    };
    let is_same = here
        .iter()
        .map(measures)
        .eq(there.iter().rev().map(measures));
    (!is_same).then(|| format!("{place} does not have the same layers in the other order"))
}

fn check_windows(
    building: &Building,
    side: &str,
    windows: &[Window],
    (length, height): (f64, f64),
    problems: &mut Vec<Problem>,
) {
    for (index, window) in windows.iter().enumerate() {
        let path = format!("{side}.windows[{index}]");
        let id = &window.window_type;
        if !building.window_types.iter().any(|it| it.id == *id) {
            problems.push(Problem::new(
                ROOMS,
                format!("{path}.window_type"),
                format!("there is no window type with the id \"{id}\""),
            ));
        }
        for (field, start, extent, available) in [
            ("width_m", window.offset_m, window.width_m, length),
            ("height_m", window.sill_m, window.height_m, height),
        ] {
            if start + extent > available + TOLERANCE_M {
                problems.push(Problem::new(
                    ROOMS,
                    format!("{path}.{field}"),
                    format!("the window does not fit: it starts at {start} m and is {extent} m, but the side is {available} m"),
                ));
            }
        }
        if let Some(other) = windows[..index].iter().position(|it| overlap(it, window)) {
            problems.push(Problem::new(
                ROOMS,
                path,
                format!("the window overlaps windows[{other}]"),
            ));
        }
    }
}

/// A door leads to another room, and stands in its wall.
fn check_doors(
    path: &str,
    name: &str,
    side: &Side,
    (length, height): (f64, f64),
    problems: &mut Vec<Problem>,
) {
    let is_wall = !matches!(name, "floor" | "ceiling");
    for (index, door) in side.doors.iter().enumerate() {
        let path = format!("{path}.doors[{index}]");
        let mut report = |field: &str, message: String| {
            problems.push(Problem::new(ROOMS, format!("{path}{field}"), message));
        };
        if !is_wall || !matches!(side.faces, Faces::Room(_)) {
            let message = "only a wall that faces another room can have a door";
            report("", message.to_owned());
        }
        let Door {
            offset_m,
            width_m,
            height_m,
            openings_per_h,
            open_s,
            ..
        } = door;
        if offset_m + width_m > length + TOLERANCE_M {
            let message = format!(
                "the door does not fit: it starts at {offset_m} m and is {width_m} m, but the \
                 wall is {length} m long"
            );
            report(".width_m", message);
        }
        if *height_m > height + TOLERANCE_M {
            let message = format!("the door is higher than the wall, which is {height} m");
            report(".height_m", message);
        }
        if openings_per_h * open_s > 3600.0 {
            let message = format!(
                "open {openings_per_h} times in an hour for {open_s} s is more than an hour"
            );
            report(".open_s", message);
        }
    }
}

fn overlap(a: &Window, b: &Window) -> bool {
    let meet = |a_start: f64, a_extent: f64, b_start: f64, b_extent: f64| {
        a_start + a_extent > b_start + TOLERANCE_M && b_start + b_extent > a_start + TOLERANCE_M
    };
    meet(a.offset_m, a.width_m, b.offset_m, b.width_m)
        && meet(a.sill_m, a.height_m, b.sill_m, b.height_m)
}

fn check_equipment(building: &Building, library: &Library, problems: &mut Vec<Problem>) {
    for (index, equipment) in building.equipment.iter().enumerate() {
        let path = format!("equipment[{index}]");
        if let Some(room) = &equipment.room
            && !building.rooms.iter().any(|it| it.id == *room)
        {
            problems.push(Problem::new(
                EQUIPMENT,
                format!("{path}.room"),
                no_room(room),
            ));
        }
        let type_id = &equipment.type_id;
        let Some(equipment_type) = library.get(type_id) else {
            problems.push(Problem::new(
                EQUIPMENT,
                format!("{path}.type"),
                format!("there is no equipment type with the id \"{type_id}\""),
            ));
            continue;
        };
        if equipment_type.needs_room && equipment.room.is_none() {
            problems.push(Problem::new(
                EQUIPMENT,
                format!("{path}.room"),
                format!("equipment of the type \"{type_id}\" must stand in a room"),
            ));
        }
        for (field, values, specs) in [
            ("sizes", &equipment.sizes, &equipment_type.sizes),
            ("settings", &equipment.settings, &equipment_type.settings),
        ] {
            let path = format!("{path}.{field}");
            check_values(EQUIPMENT, &path, values, specs, Missing::Refused, problems);
        }
    }
}

/// Two programs cannot listen at the same address.
fn check_own_servers(building: &Building, library: &Library, problems: &mut Vec<Problem>) {
    let mut listening = BTreeMap::new();
    for (index, equipment) in building.equipment.iter().enumerate() {
        let equipment_type = library.get(&equipment.type_id);
        let Some(server) = equipment_type.and_then(|it| it.network.own()) else {
            continue;
        };
        let OwnServer::ModbusTcp(ModbusServer { address, .. }) = server;
        if let Some(other) = listening.get(address) {
            let message = format!(
                "its program answers on the network at {address}, but \"{other}\" is there already"
            );
            problems.push(Problem::new(
                EQUIPMENT,
                format!("equipment[{index}].type"),
                message,
            ));
        } else {
            listening.insert(*address, &equipment.id);
        }
    }
}

/// Each device behind a gateway must be there, and must be the only one with its number.
fn check_gateways(building: &Building, library: &Library, problems: &mut Vec<Problem>) {
    // Which gateway each device is behind.
    let mut behind = BTreeMap::new();
    for (index, gateway) in building.equipment.iter().enumerate() {
        let path = format!("equipment[{index}].devices");
        let gateway_type = library.get(&gateway.type_id);
        // One of an unknown type is already reported.
        if !gateway.devices.is_empty()
            && gateway_type.is_some_and(|it| it.network.gateway().is_none())
        {
            let message = format!(
                "only a Modbus gateway has devices behind it, and \"{}\" is not one",
                gateway.type_id
            );
            problems.push(Problem::new(EQUIPMENT, path, message));
            continue;
        }
        let mut numbers = BTreeMap::new();
        for (place, it) in gateway.devices.iter().enumerate() {
            let (number, id) = (it.unit_number, &it.device);
            let mut report = |field: &str, message: String| {
                let field = format!("{path}[{place}].{field}");
                problems.push(Problem::new(EQUIPMENT, field, message));
            };
            if let Some(other) = numbers.get(&number) {
                report(
                    "unit_number",
                    format!("\"{other}\" has the unit number {number} already"),
                );
            } else {
                numbers.insert(number, id);
            }
            let Some(device) = building.equipment.iter().find(|it| it.id == *id) else {
                report(
                    "device",
                    format!("there is no equipment with the id \"{id}\""),
                );
                continue;
            };
            if let Some(other) = behind.insert(id, &gateway.id) {
                report("device", format!("\"{id}\" is already behind \"{other}\""));
            }
            let device_type = library.get(&device.type_id);
            if device_type.is_some_and(|it| it.points.is_empty()) {
                let message = format!(
                    "\"{id}\" has no points that the simulator offers on the network, so it \
                     cannot be behind a gateway"
                );
                report("device", message);
            }
        }
    }
}

/// Whether the equipment with this `index` fits in its room where it stands: all of it
/// must be between the walls, and between the floor and the ceiling. There is nothing to
/// check for equipment that stands in no room.
pub(super) fn check_place(building: &Building, index: usize) -> Option<Problem> {
    let equipment = &building.equipment[index];
    let id = equipment.room.as_ref()?;
    let room = building.rooms.iter().find(|it| it.id == *id)?;
    let (at, corner) = (equipment.position, room.position);
    let inside = [
        (at.x_m - corner.x_m, room.size.width_m),
        (at.y_m - corner.y_m, room.size.depth_m),
        (at.z_m - corner.z_m, room.size.height_m),
    ];
    let problem = |text: String| {
        let field = format!("equipment[{index}].position");
        Some(Problem::new(EQUIPMENT, field, text))
    };
    let is_within = |(at, length)| (-TOLERANCE_M..=length + TOLERANCE_M).contains(&at);
    if !inside.into_iter().all(is_within) {
        return problem(format!("this is outside the room \"{}\"", room.name));
    }

    let size = building.type_of(equipment).box_around(equipment);
    for ((at, length), reach) in inside.into_iter().zip(building.reach(equipment)) {
        if at < reach - TOLERANCE_M || at > length - reach + TOLERANCE_M {
            return problem("here it would stand in a wall".to_owned());
        }
    }
    let (from_floor, height) = inside[2];
    if from_floor + size.height_m > height + TOLERANCE_M {
        return problem("here it would reach into the ceiling".to_owned());
    }
    None
}

fn check_connections(building: &Building, library: &Library, problems: &mut Vec<Problem>) {
    // The ports at each place, or `None` when they are unknown because the
    // equipment type is. That is already reported.
    let mut places: BTreeMap<&str, Option<Vec<Port>>> = BTreeMap::new();
    places.insert(OUTDOOR, Some(room::air_space_ports()));
    for room in &building.rooms {
        places.insert(room.id.as_str(), Some(room::air_space_ports()));
    }
    for equipment in &building.equipment {
        let ports = library
            .get(&equipment.type_id)
            .map(|it| it.connections.clone());
        // When an id is used twice, connections mean the first owner.
        places.entry(equipment.id.as_str()).or_insert(ports);
    }

    for (index, connection) in building.connections.iter().enumerate() {
        let path = format!("connections[{index}]");
        for (field, end, refused) in [
            ("from", &connection.from, Direction::In),
            ("to", &connection.to, Direction::Out),
        ] {
            problems.extend(
                check_end(connection, end, refused, &places).map(|(part, text)| {
                    Problem::new(CONNECTIONS, format!("{path}.{field}{part}"), text)
                }),
            );
        }
        if connection.from == connection.to {
            let message = "the connection ends where it starts";
            problems.push(Problem::new(CONNECTIONS, format!("{path}.to"), message));
        }
        if let Some(message) = wrong_route(connection) {
            problems.push(Problem::new(CONNECTIONS, format!("{path}.route"), message));
        }
        check_values(
            CONNECTIONS,
            &format!("{path}.sizes"),
            &connection.sizes,
            &connection.medium.size_specs(),
            Missing::Refused,
            problems,
        );
    }
}

/// What is wrong with the way that a connection takes through the building. One without a
/// route is fine.
fn wrong_route(connection: &Connection) -> Option<&'static str> {
    let route = &connection.route;
    let is_far = |at: &Position| {
        [at.x_m, at.y_m, at.z_m]
            .iter()
            .any(|it| it.abs() > 10_000.0)
    };
    if route.len() == 1 {
        Some("a route needs the place where it starts and the place where it ends")
    } else if route.iter().any(is_far) {
        Some("this is further than 10000 m from the middle of the building")
    } else {
        None
    }
}

/// What is wrong with one end of a connection, and in which part of it.
fn check_end(
    connection: &Connection,
    end: &End,
    refused: Direction,
    places: &BTreeMap<&str, Option<Vec<Port>>>,
) -> Option<(&'static str, String)> {
    let End { id, port } = end;
    let Some(ports) = places.get(id.as_str()) else {
        return Some((
            ".id",
            format!("there is no room or equipment with the id \"{id}\""),
        ));
    };
    let ports = ports.as_ref()?;
    let Some(found) = ports.iter().find(|it| it.id == *port) else {
        return Some((".port", format!("\"{id}\" has no port \"{port}\"")));
    };
    if found.medium != connection.medium {
        return Some((
            ".port",
            format!(
                "the port \"{port}\" of \"{id}\" is for {}, but the connection is for {}",
                found.medium, connection.medium
            ),
        ));
    }
    if found.direction == refused {
        let message = match refused {
            Direction::In => {
                format!("the port \"{port}\" of \"{id}\" is an inlet, so nothing can come from it")
            }
            _ => format!("the port \"{port}\" of \"{id}\" is an outlet, so nothing can go to it"),
        };
        return Some((".port", message));
    }
    None
}

#[derive(Clone, Copy, PartialEq)]
enum Missing {
    Allowed,
    Refused,
}

fn check_values(
    file: &str,
    path: &str,
    values: &Values,
    specs: &[ValueSpec],
    missing: Missing,
    problems: &mut Vec<Problem>,
) {
    for (id, quantity) in values {
        let problem = match specs.iter().find(|spec| spec.id == *id) {
            Some(spec) => check_quantity(quantity, &spec.kind),
            None => {
                let known: Vec<_> = specs.iter().map(|spec| spec.id.as_str()).collect();
                let known = if known.is_empty() {
                    "none".to_owned()
                } else {
                    known.join(", ")
                };
                Some(("", format!("not known here. Known: {known}")))
            }
        };
        problems.extend(
            problem.map(|(part, text)| Problem::new(file, format!("{path}.{id}{part}"), text)),
        );
    }
    if missing == Missing::Refused {
        for spec in specs.iter().filter(|spec| !values.contains_key(&spec.id)) {
            problems.push(Problem::new(file, format!("{path}.{}", spec.id), "missing"));
        }
    }
}

/// What is wrong with a value, and in which part of it.
pub(crate) fn check_quantity(
    quantity: &Quantity,
    kind: &ValueKind,
) -> Option<(&'static str, String)> {
    let Quantity { value, unit, .. } = quantity;
    match (kind, value) {
        (ValueKind::Number { unit: expected, .. }, Value::Number(_))
            if unit.as_ref() != Some(expected) =>
        {
            Some((".unit", format!("the unit must be \"{expected}\"")))
        }
        (ValueKind::Switch, Value::Switch(_)) if unit.is_some() => {
            Some((".unit", "a switch has no unit".to_owned()))
        }
        _ => kind.problem_with(*value).map(|text| (".value", text)),
    }
}

fn no_room(id: &Id) -> String {
    format!("there is no room with the id \"{id}\"")
}
