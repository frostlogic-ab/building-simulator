//! The way that a pipe, a duct or a cable takes through the building.
//!
//! It is a simple one: pipes follow the walls of each room just above the floor, ducts
//! follow them just below the ceiling, and both go straight through a wall or a slab to the
//! next room. The shortest way of that kind is taken. Doors, furniture and other pipes are
//! not avoided.
//!
//! The length is that of the way as it is drawn, so the pressure loss, the water in the
//! pipe and the 3D view all follow from the same line.

use super::connection::{End, Medium};
use super::equipment::Equipment;
use super::room::{Faces, Position, Room};
use super::{Building, Id, OUTDOOR};

/// Two rooms with less than this between them share a wall, in metres.
const THICKEST_WALL: f64 = 0.8;
/// Floors that differ less than this are the same storey, in metres.
const SAME_STOREY: f64 = 0.5;
/// How far below the top of its box a pipe leaves equipment that hangs from the ceiling, in
/// metres. That is just below the ceiling.
const UNDER_CEILING: f64 = 0.04;
/// How far a pipe leaves the top of equipment before it turns, in metres.
const ABOVE: f64 = 0.15;
/// The same for a duct at the side of it.
const ASIDE: f64 = 0.4;
/// How far a duct reaches out of the outside wall, in metres.
const OUTSIDE: f64 = 0.5;
/// Equipment that is higher above the floor than this hangs, and pipes join it from below,
/// unless it hangs from the ceiling.
const HANGS: f64 = 0.05;
/// No connection is shorter than this, in metres.
const SHORTEST: f64 = 0.1;
/// From the middle of a room, a pipe can go to each wall that is at most this much further
/// away than the nearest one, in metres.
const ABOUT_AS_NEAR: f64 = 1.0;
/// Places closer than this are the same one, in metres.
const SAME: f64 = 0.0005;

/// The way that a connection takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// Where it starts, each bend, and where it ends.
    pub points: Vec<Position>,
    /// All of it, in metres.
    pub length_m: f64,
}

/// What is laid.
#[derive(Clone, Copy, Debug)]
pub struct Laid {
    pub medium: Medium,
    /// Without insulation, in metres.
    pub diameter_m: f64,
    /// Connections in different lanes lie beside each other, and not in the same place. 0
    /// is the closest to the wall.
    pub lane: usize,
}

/// The shortest way from one place to another along the floors and walls.
///
/// Where a pipe joins equipment follows from the box around it: on top, or from below when
/// it hangs on a wall. Equipment under the ceiling is joined in the middle of its box, from
/// above. The 3D view knows the exact place, and moves the end of the route there.
pub fn route(building: &Building, from: &End, to: &End, laid: Laid) -> Route {
    let rings = building.rooms().iter().map(|it| Ring::of(it, laid));
    let rings: Vec<_> = rings.collect();
    let start = Terminal::of(building, from, laid);
    let end = Terminal::of(building, to, laid);
    let mut best = direct(&start, &end, laid);
    let (starts, ends) = (
        start.legs(building, &rings, &end),
        end.legs(building, &rings, &start),
    );
    let along = along_the_walls(&rings, &starts, &ends, [&start, &end]);
    if let Some(along) = along
        && best
            .as_ref()
            .is_none_or(|it| length(&along) < length(it) - SAME)
    {
        best = Some(along);
    }
    // Rooms that nothing joins, for example in two houses.
    let points = best.unwrap_or_else(|| {
        let (a, b) = (start.at(), end.at());
        joined([vec![a], square(a, b), vec![b]])
    });
    finished(&points)
}

/// The middle of the room, or the port of the equipment, in the coordinates of the building.
fn port_place(building: &Building, equipment: &Equipment, port: &Id, medium: Medium) -> Place {
    let its_type = building.type_of(equipment);
    let size = its_type.box_around(equipment);
    let ports = its_type.connections.iter();
    let same: Vec<_> = ports.filter(|it| it.medium == medium).collect();
    let index = same.iter().position(|it| it.id == *port).unwrap_or(0);
    let at = equipment.position;
    let (sin, cos) = equipment.rotation_deg.to_radians().sin_cos();
    let along = |x: f64, z: f64| [at.x_m + x * cos, at.y_m + x * sin, at.z_m + z];
    if medium == Medium::Air {
        // Air enters on the left and leaves on the right, as in the 3D view.
        let is_out =
            |it: &super::connection::Port| it.direction == super::connection::Direction::Out;
        let side = if same.get(index).is_some_and(|it| is_out(it)) {
            1.0
        } else {
            -1.0
        };
        let height = size.height_m / 2.0;
        let port = along(side * size.width_m / 2.0, height);
        let out = along(side * (size.width_m / 2.0 + ASIDE), height);
        return Place { port, out };
    }
    let share = if same.len() > 1 {
        index as f64 / (same.len() - 1) as f64 - 0.5
    } else {
        0.0
    };
    let x = share * 0.8 * size.width_m;
    if its_type.look.below_ceiling_m.is_some() {
        let half = size.height_m / 2.0;
        let port = along(x, half);
        let out = along(x, (size.height_m - UNDER_CEILING).max(half));
        return Place { port, out };
    }
    let floor = building.rooms().iter();
    let floor = floor.filter(|it| Some(&it.id) == equipment.room.as_ref());
    let hangs = floor
        .map(|it| at.z_m - it.position.z_m > HANGS)
        .next()
        .unwrap_or(false);
    let port = along(x, if hangs { 0.0 } else { size.height_m });
    let mut out = port;
    if !hangs {
        out[2] += ABOVE;
    }
    Place { port, out }
}

type Point = [f64; 3];

/// Where a connection joins something, and where it can turn after that.
#[derive(Clone, Copy)]
struct Place {
    port: Point,
    out: Point,
}

/// One end of a connection.
enum Terminal {
    /// Equipment, with the place of its room in the list. `None` stands in no room.
    Equipment {
        place: Place,
        room: Option<usize>,
        hangs: bool,
    },
    /// The air of a room, which a duct reaches below the ceiling.
    Room {
        room: usize,
        at: Point,
    },
    Outdoor,
}

impl Terminal {
    fn of(building: &Building, end: &End, laid: Laid) -> Self {
        if end.id.as_str() == OUTDOOR {
            return Self::Outdoor;
        }
        let mut rooms = building.rooms().iter().enumerate();
        if let Some((index, room)) = rooms.find(|(_, it)| it.id == end.id) {
            // What enters and what leaves are far apart, so that fresh air passes the room.
            let share = if laid.lane.is_multiple_of(2) {
                0.3
            } else {
                0.7
            };
            let (at, size) = (room.position, room.size);
            let is_wide = size.width_m >= size.depth_m;
            let (x, y) = if is_wide { (share, 0.5) } else { (0.5, share) };
            let height = Ring::of(room, laid).height;
            let at = [at.x_m + x * size.width_m, at.y_m + y * size.depth_m, height];
            return Self::Room { room: index, at };
        }
        let mut all = building.equipment().iter();
        let equipment = all.find(|it| it.id == end.id).expect("the end exists");
        let room = equipment.room.as_ref();
        let place = port_place(building, equipment, &end.port, laid.medium);
        Self::Equipment {
            place,
            room: room.and_then(|id| building.rooms().iter().position(|it| it.id == *id)),
            hangs: place.port == place.out && laid.medium != Medium::Air,
        }
    }

    fn at(&self) -> Point {
        match self {
            Self::Equipment { place, .. } => place.port,
            Self::Room { at, .. } => *at,
            Self::Outdoor => [0.0; 3],
        }
    }

    /// Every way from here to the wall of a room.
    fn legs(&self, building: &Building, rings: &[Ring], other: &Self) -> Vec<Leg> {
        match self {
            Self::Equipment { place, room, hangs } => {
                let to = |index: usize, along: f64| {
                    let ring = &rings[index];
                    let station = Station { ring: index, along };
                    let wall = ring.at(station.along);
                    // It goes to the wall at the height where it can turn, and then up or
                    // down along the wall. From below, it first goes down to the floor.
                    let turn = if *hangs {
                        [place.out[0], place.out[1], wall[2]]
                    } else {
                        place.out
                    };
                    let there = [wall[0], wall[1], turn[2]];
                    let points = joined([
                        vec![place.port, turn],
                        square(turn, there),
                        vec![there, wall],
                    ]);
                    Leg { station, points }
                };
                let rooms = room.map_or(0..rings.len(), |room| room..room + 1);
                let walls = |index: usize| {
                    let near = rings[index].near(place.out).into_iter();
                    near.map(move |along| to(index, along))
                };
                rooms.flat_map(walls).collect()
            }
            Self::Room { room, at } => {
                let ring = &rings[*room];
                let to = |along: f64| {
                    let wall = ring.at(along);
                    Leg {
                        station: Station { ring: *room, along },
                        points: joined([vec![*at], square(*at, wall), vec![wall]]),
                    }
                };
                ring.near(*at).into_iter().map(to).collect()
            }
            Self::Outdoor => {
                let towards = other.at();
                let rooms = building.rooms().iter().enumerate();
                let legs = rooms.flat_map(|(index, room)| {
                    let ring = &rings[index];
                    let walls = [
                        (&room.sides.north, [towards[0], ring.north], [0.0, 1.0]),
                        (&room.sides.east, [ring.east, towards[1]], [1.0, 0.0]),
                        (&room.sides.south, [towards[0], ring.south], [0.0, -1.0]),
                        (&room.sides.west, [ring.west, towards[1]], [-1.0, 0.0]),
                    ];
                    let outside = walls
                        .into_iter()
                        .filter(|(side, _, _)| side.faces == Faces::Outdoor);
                    outside.map(move |(_, [x, y], [east, north])| {
                        let along = ring.nearest([x, y, ring.height]);
                        let wall = ring.at(along);
                        let far = ring.inset + OUTSIDE;
                        let out = [wall[0] + east * far, wall[1] + north * far, wall[2]];
                        Leg {
                            station: Station { ring: index, along },
                            points: vec![out, wall],
                        }
                    })
                });
                legs.collect()
            }
        }
    }
}

/// A way that needs no wall. `None` when there is none.
fn direct(start: &Terminal, end: &Terminal, laid: Laid) -> Option<Vec<Point>> {
    use Terminal::{Equipment, Outdoor, Room};
    match (start, end) {
        // Both stand outside the rooms, for example on the roof.
        (
            Equipment {
                place: a,
                room: None,
                ..
            },
            Equipment {
                place: b,
                room: None,
                ..
            },
        ) => {
            let high = a.out[2].max(b.out[2]) + laid.lane as f64 * 2.0 * outside_of(laid);
            let over = |it: &Place| [it.out[0], it.out[1], high];
            let (from, to) = (over(a), over(b));
            Some(joined([
                vec![a.port, a.out, from],
                square(from, to),
                vec![to, b.out, b.port],
            ]))
        }
        // A duct needs no wall to hang below the ceiling.
        (
            Equipment {
                place,
                room: Some(a),
                ..
            },
            Room { room: b, at },
        ) if a == b => Some(from_equipment(place, *at)),
        (
            Room { room: b, at },
            Equipment {
                place,
                room: Some(a),
                ..
            },
        ) if a == b => Some(from_equipment(place, *at).into_iter().rev().collect()),
        (
            Equipment {
                place, room: None, ..
            },
            Outdoor,
        ) => Some(into_the_open(place)),
        (
            Outdoor,
            Equipment {
                place, room: None, ..
            },
        ) => Some(into_the_open(place).into_iter().rev().collect()),
        _ => None,
    }
}

fn from_equipment(place: &Place, at: Point) -> Vec<Point> {
    let up = [place.out[0], place.out[1], at[2]];
    joined([vec![place.port, place.out, up], square(up, at), vec![at]])
}

fn into_the_open(place: &Place) -> Vec<Point> {
    let further = |axis: usize| place.out[axis] + (place.out[axis] - place.port[axis]);
    vec![place.port, place.out, [further(0), further(1), further(2)]]
}

/// The line along the walls of a room where pipes lie, or ducts hang.
struct Ring {
    west: f64,
    east: f64,
    south: f64,
    north: f64,
    height: f64,
    /// From the walls, in metres.
    inset: f64,
    /// Of the floor, in metres.
    floor: f64,
}

/// A place on a ring.
#[derive(Clone, Copy)]
struct Station {
    ring: usize,
    /// How far along the ring it is, from the corner in the south-west, first to the east.
    along: f64,
}

/// The way from one end of the connection to a wall.
struct Leg {
    station: Station,
    points: Vec<Point>,
}

/// The way from one ring to another.
struct Crossing {
    from: usize,
    to: usize,
    points: Vec<Point>,
}

/// From the middle to the outside, with the insulation that the 3D view shows.
fn outside_of(laid: Laid) -> f64 {
    let is_insulated =
        matches!(laid.medium, Medium::Water | Medium::Refrigerant) && laid.diameter_m >= 0.015;
    let insulation = if is_insulated {
        laid.diameter_m.clamp(0.02, 0.1)
    } else {
        0.0
    };
    laid.diameter_m / 2.0 + insulation
}

impl Ring {
    fn of(room: &Room, laid: Laid) -> Self {
        let outside = outside_of(laid);
        // Lanes differ in both directions, so that they are apart along a wall and also in a
        // corner where they go up.
        let away = outside + 0.01 + laid.lane as f64 * (2.0 * outside + 0.005);
        let (at, size) = (room.position, room.size);
        let inset = away.min(size.width_m / 2.0).min(size.depth_m / 2.0);
        let up = away.min(size.height_m / 2.0);
        let height = if laid.medium == Medium::Air {
            at.z_m + size.height_m - up
        } else {
            at.z_m + up
        };
        Self {
            west: at.x_m + inset,
            east: at.x_m + size.width_m - inset,
            south: at.y_m + inset,
            north: at.y_m + size.depth_m - inset,
            height,
            inset,
            floor: at.z_m,
        }
    }

    fn width(&self) -> f64 {
        self.east - self.west
    }

    fn depth(&self) -> f64 {
        self.north - self.south
    }

    fn around(&self) -> f64 {
        2.0 * (self.width() + self.depth())
    }

    fn at(&self, along: f64) -> Point {
        let (width, depth) = (self.width(), self.depth());
        let [x, y] = if along <= width {
            [self.west + along, self.south]
        } else if along <= width + depth {
            [self.east, self.south + along - width]
        } else if along <= 2.0 * width + depth {
            [self.east - (along - width - depth), self.north]
        } else {
            [self.west, self.north - (along - 2.0 * width - depth)]
        };
        [x, y, self.height]
    }

    fn corners(&self) -> [f64; 4] {
        let (width, depth) = (self.width(), self.depth());
        [0.0, width, width + depth, 2.0 * width + depth]
    }

    /// The place on it that is closest to `point`, seen from above.
    fn nearest(&self, point: Point) -> f64 {
        let ways = self.to_walls(point).into_iter();
        let nearest = ways.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.expect("there are four walls").1
    }

    /// The same for each wall that is about as near as the nearest one.
    fn near(&self, point: Point) -> Vec<f64> {
        let ways = self.to_walls(point);
        let least = ways.iter().map(|it| it.0).fold(f64::INFINITY, f64::min);
        let near = ways.into_iter().filter(|it| it.0 <= least + ABOUT_AS_NEAR);
        near.map(|it| it.1).collect()
    }

    /// How far it is to each wall, and the place there.
    fn to_walls(&self, [x, y, _]: Point) -> [(f64, f64); 4] {
        let (width, depth) = (self.width(), self.depth());
        let east = x.clamp(self.west, self.east) - self.west;
        let north = y.clamp(self.south, self.north) - self.south;
        [
            (y - self.south, east),
            (self.east - x, width + north),
            (self.north - y, 2.0 * width + depth - east),
            (x - self.west, self.around() - north),
        ]
    }

    /// The shorter way round from one place on it to another.
    fn between(&self, from: f64, to: f64) -> Vec<Point> {
        let around = self.around();
        let forward = (to - from).rem_euclid(around);
        let is_forward = forward <= around - forward;
        let far = if is_forward {
            forward
        } else {
            around - forward
        };
        let passed = |corner: f64| {
            let way = if is_forward {
                corner - from
            } else {
                from - corner
            };
            way.rem_euclid(around)
        };
        let mut corners: Vec<_> = self
            .corners()
            .into_iter()
            .map(|it| (passed(it), it))
            .filter(|(way, _)| *way > 0.0 && *way < far)
            .collect();
        corners.sort_by(|a, b| a.0.total_cmp(&b.0));
        let corners = corners.into_iter().map(|(_, it)| self.at(it)).collect();
        joined([vec![self.at(from)], corners, vec![self.at(to)]])
    }
}

/// The shortest way that follows the walls, from one of the `starts` to one of the `ends`.
fn along_the_walls(
    rings: &[Ring],
    starts: &[Leg],
    ends: &[Leg],
    terminals: [&Terminal; 2],
) -> Option<Vec<Point>> {
    let mut stations: Vec<Station> = Vec::new();
    let mut add = |ring: usize, along: f64| {
        stations.push(Station { ring, along });
        stations.len() - 1
    };
    let starts: Vec<_> = starts
        .iter()
        .map(|it| (add(it.station.ring, it.station.along), &it.points))
        .collect();
    let ends: Vec<_> = ends
        .iter()
        .map(|it| (add(it.station.ring, it.station.along), &it.points))
        .collect();
    let mut crossings = Vec::new();
    for a in 0..rings.len() {
        for b in a + 1..rings.len() {
            for (from, to) in places_to_cross(&rings[a], &rings[b], terminals) {
                let points = across(rings[a].at(from), rings[b].at(to));
                crossings.push(Crossing {
                    from: add(a, from),
                    to: add(b, to),
                    points,
                });
            }
        }
    }

    // Dijkstra. There are few places, so a list is fast enough.
    let mut found: Vec<Option<(f64, Vec<Point>)>> = vec![None; stations.len()];
    let mut is_done = vec![false; stations.len()];
    let offer = |found: &mut Vec<Option<(f64, Vec<Point>)>>, at: usize, way: Vec<Point>| {
        let far = length(&way);
        if found[at].as_ref().is_none_or(|(old, _)| far < *old) {
            found[at] = Some((far, way));
        }
    };
    for (at, points) in &starts {
        offer(&mut found, *at, (*points).clone());
    }
    loop {
        let open = found.iter().enumerate().filter(|(it, _)| !is_done[*it]);
        let open = open.filter_map(|(at, it)| it.as_ref().map(|(far, _)| (at, *far)));
        let Some((at, _)) = open.min_by(|a, b| a.1.total_cmp(&b.1)) else {
            break;
        };
        is_done[at] = true;
        let (_, way) = found[at].clone().expect("it is found");
        let here = stations[at];
        for (next, station) in stations.iter().enumerate() {
            if station.ring == here.ring && !is_done[next] {
                let along = rings[here.ring].between(here.along, station.along);
                offer(&mut found, next, joined([way.clone(), along]));
            }
        }
        for it in &crossings {
            if it.from == at {
                offer(&mut found, it.to, joined([way.clone(), it.points.clone()]));
            } else if it.to == at {
                let back = it.points.iter().rev().copied().collect();
                offer(&mut found, it.from, joined([way.clone(), back]));
            }
        }
    }
    let ways = ends.iter().filter_map(|(at, points)| {
        let (_, way) = found[*at].clone()?;
        Some(joined([way, points.iter().rev().copied().collect()]))
    });
    ways.min_by(|a, b| length(a).total_cmp(&length(b)))
}

/// Where a pipe can go from one room straight to another: through the wall between them, or
/// through the slab when one is above the other. Each is a place on both rings.
fn places_to_cross(a: &Ring, b: &Ring, terminals: [&Terminal; 2]) -> Vec<(f64, f64)> {
    let near = terminals.map(Terminal::at);
    let overlap = |a: (f64, f64), b: (f64, f64)| (a.0.max(b.0), a.1.min(b.1));
    let x = overlap((a.west, a.east), (b.west, b.east));
    let y = overlap((a.south, a.north), (b.south, b.north));
    let (meets_x, meets_y) = (x.0 <= x.1, y.0 <= y.1);
    let place = |x: f64, y: f64| {
        let point = [x, y, 0.0];
        (a.nearest(point), b.nearest(point))
    };
    // At both ends of what they share, and where the connection starts and ends.
    let along = |(low, high): (f64, f64), axis: usize| {
        let near = near.map(|it| it[axis].clamp(low, high));
        [low, high, near[0], near[1]]
    };
    if (a.floor - b.floor).abs() >= SAME_STOREY {
        if !meets_x || !meets_y {
            return Vec::new();
        }
        let corners = [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)];
        let near = near.map(|it| (it[0].clamp(x.0, x.1), it[1].clamp(y.0, y.1)));
        return corners
            .into_iter()
            .chain(near)
            .map(|(x, y)| place(x, y))
            .collect();
    }
    let thickest = THICKEST_WALL + a.inset + b.inset;
    let is_wall = |low: f64, high: f64| (0.0..=thickest).contains(&(high - low));
    if meets_y && (is_wall(a.east, b.west) || is_wall(b.east, a.west)) {
        let (from, to) = if is_wall(a.east, b.west) {
            (a.east, b.west)
        } else {
            (a.west, b.east)
        };
        let ways = along(y, 1).into_iter();
        return ways
            .map(|y| (a.on_side(from, y), b.on_side(to, y)))
            .collect();
    }
    if meets_x && (is_wall(a.north, b.south) || is_wall(b.north, a.south)) {
        let (from, to) = if is_wall(a.north, b.south) {
            (a.north, b.south)
        } else {
            (a.south, b.north)
        };
        let ways = along(x, 0).into_iter();
        return ways
            .map(|x| (a.on_front(x, from), b.on_front(x, to)))
            .collect();
    }
    Vec::new()
}

impl Ring {
    /// The place on the wall in the west or the east, which is at `x`.
    fn on_side(&self, x: f64, y: f64) -> f64 {
        if x == self.east {
            self.width() + y - self.south
        } else {
            self.around() - (y - self.south)
        }
    }

    /// The place on the wall in the south or the north, which is at `y`.
    fn on_front(&self, x: f64, y: f64) -> f64 {
        if y == self.south {
            x - self.west
        } else {
            2.0 * self.width() + self.depth() - (x - self.west)
        }
    }
}

/// From one ring to another: up or down along the wall first, and then level.
fn across(from: Point, to: Point) -> Vec<Point> {
    let turn = [from[0], from[1], to[2]];
    joined([vec![from, turn], square(turn, to), vec![to]])
}

/// The corner of a level way along the axes. Empty when it goes straight.
fn square(from: Point, to: Point) -> Vec<Point> {
    vec![[to[0], from[1], from[2]]]
}

fn joined<const N: usize>(pieces: [Vec<Point>; N]) -> Vec<Point> {
    pieces.concat()
}

fn distance(a: Point, b: Point) -> f64 {
    let squares = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b));
    squares.sum::<f64>().sqrt()
}

fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|it| distance(it[0], it[1])).sum()
}

/// The way in whole millimetres, without what is no bend.
fn finished(points: &[Point]) -> Route {
    let mut tidy: Vec<Point> = Vec::new();
    for point in points {
        let point = point.map(|it| (it * 1000.0).round() / 1000.0 + 0.0);
        if tidy.last().is_some_and(|it| distance(*it, point) < SAME) {
            continue;
        }
        // Also where it would go back along the same line.
        while let [.., before, last] = tidy[..]
            && is_on_line(before, last, point)
        {
            tidy.pop();
        }
        if tidy.last().is_none_or(|it| distance(*it, point) >= SAME) {
            tidy.push(point);
        }
    }
    let length_m = (length(&tidy) * 100.0).round() / 100.0;
    // A route needs two places.
    if let [only] = tidy[..] {
        tidy.push([only[0], only[1], only[2] + SHORTEST]);
    }
    let points = tidy
        .into_iter()
        .map(|[x_m, y_m, z_m]| Position { x_m, y_m, z_m });
    Route {
        points: points.collect(),
        length_m: length_m.max(SHORTEST),
    }
}

fn is_on_line(a: Point, b: Point, c: Point) -> bool {
    let first = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let second = [c[0] - b[0], c[1] - b[1], c[2] - b[2]];
    let across = [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ];
    across.iter().all(|it| it.abs() < 1e-9)
}
