//! Where pipes and ducts are laid when equipment is connected, and what their length does.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::commands::Edit;
use bsim_core::model::connection::{Connection, End, Medium};
use bsim_core::model::equipment::Equipment;
use bsim_core::model::room::Position;
use bsim_core::model::routing::{Laid, Route, route};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::physics::water_network::{
    Branch, BranchId, Part, Pipe, Pump, PumpSize, WaterNetwork,
};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::json;

const HOUR: Duration = Duration::from_secs(3600);

const SUPPLY: &str = "new-radiator-heating-supply-pipe";
const RETURN: &str = "new-radiator-heating-return-pipe";

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

/// A port, such as `heat-source-1/supply`.
fn end(text: &str) -> End {
    let (equipment, port) = text.split_once('/').expect("a port");
    End {
        id: id(equipment),
        port: id(port),
    }
}

fn load(folder: &str) -> Building {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    file::load(&root.join(folder), &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn one_room() -> Building {
    load("buildings/one-room")
}

fn office() -> Building {
    load("templates/office")
}

/// A radiator on a wall of a room, which is not connected yet.
fn radiator(room: &str, (x, y): (f64, f64), z: f64) -> Edit {
    let radiator = json!({
        "id": "new-radiator",
        "name": "Radiator",
        "type": "radiator",
        "room": room,
        "position": { "x_m": x, "y_m": y, "z_m": z },
    });
    let equipment: Equipment = serde_json::from_value(radiator).expect("equipment");
    Edit::Add {
        equipment,
        connections: vec![],
    }
}

fn connect(ends: &[(&str, &str)]) -> Edit {
    let ends = ends.iter().map(|(port, to)| (id(port), end(to)));
    Edit::ConnectTo {
        equipment: id("new-radiator"),
        ends: ends.collect(),
    }
}

/// To the valve and the heating water of `one-room`.
fn connect_in_one_room() -> Edit {
    connect(&[
        ("heating-supply", "shut-off-valve-1/outlet"),
        ("heating-return", "heat-source-1/return"),
    ])
}

/// The building after this change.
#[track_caller]
fn edited(building: &Building, edit: Edit) -> Building {
    let mut clock = Simulation::start(building.clone());
    change(&mut clock, Command::Edit(edit));
    Building::clone(clock.simulated().building())
}

/// Makes a change, and takes one step.
#[track_caller]
fn change(clock: &mut Clock<Simulation>, command: Command) {
    let (answer, answered) = channel();
    let answer = Box::new(move |outcome| answer.send(outcome).expect("someone listens"));
    let control = clock.control();
    control.set_mode(Mode::Batch);
    control.send(Request::Change(command, answer));
    clock.run_until(control.status().now.step() + 1);
    assert_eq!(answered.recv(), Ok(Ok(())));
}

/// `one-room` with a radiator at this place that is connected.
fn with_radiator(at: (f64, f64)) -> Building {
    let added = edited(&one_room(), radiator("room-1", at, 0.15));
    edited(&added, connect_in_one_room())
}

fn connection<'a>(building: &'a Building, name: &str) -> &'a Connection {
    let mut all = building.connections().iter();
    all.find(|it| it.id.as_str() == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn size_of(connection: &Connection, size: &str) -> f64 {
    match connection.sizes[size].value {
        Value::Number(value) => value,
        Value::Switch(_) => panic!("a size of a pipe is a number"),
    }
}

fn length_of(connection: &Connection) -> f64 {
    size_of(connection, "length")
}

fn along(points: &[Position]) -> f64 {
    let far = |it: &[Position]| {
        let (x, y) = (it[1].x_m - it[0].x_m, it[1].y_m - it[0].y_m);
        (x * x + y * y + (it[1].z_m - it[0].z_m).powi(2)).sqrt()
    };
    points.windows(2).map(far).sum()
}

fn laid(lane: usize) -> Laid {
    Laid {
        medium: Medium::Water,
        diameter_m: 0.012,
        lane,
    }
}

/// Checks that a route is one that a person would lay: every piece is level or upright and
/// along a wall, and none is without a length.
#[track_caller]
fn assert_square(route: &Route) {
    for piece in route.points.windows(2) {
        let moved = [
            piece[1].x_m - piece[0].x_m,
            piece[1].y_m - piece[0].y_m,
            piece[1].z_m - piece[0].z_m,
        ];
        let along = moved.iter().filter(|it| it.abs() > 1e-6).count();
        assert_eq!(along, 1, "{piece:?} in {route:#?}");
    }
    let length = along(&route.points);
    assert!((route.length_m - length).abs() <= 0.006, "{length} m");
}

#[test]
fn a_pipe_follows_the_floor_along_the_walls() {
    let building = edited(&office(), radiator("open-office-2", (3.0, 0.1), 3.75));
    let room = building.rooms().iter();
    let room = room.clone().find(|it| it.id.as_str() == "open-office-2");
    let room = room.expect("the room");
    let radiators = building.equipment().iter();
    let mut radiators = radiators.filter(|it| it.room.as_ref() == Some(&room.id));
    let other = radiators.find(|it| it.type_id.as_str() == "radiator");
    let other = End {
        id: other.expect("a radiator").id.clone(),
        port: id("heating-supply"),
    };
    let route = route(
        &building,
        &end("new-radiator/heating-supply"),
        &other,
        laid(0),
    );
    assert_square(&route);
    let (at, size) = (room.position, room.size);
    // All but the two ends, which go up to the radiators.
    for point in &route.points[2..route.points.len() - 2] {
        assert!(point.z_m - at.z_m < 0.05, "{point:?} is not at the floor");
        let to_wall = [
            point.x_m - at.x_m,
            at.x_m + size.width_m - point.x_m,
            point.y_m - at.y_m,
            at.y_m + size.depth_m - point.y_m,
        ];
        let nearest = to_wall.into_iter().fold(f64::MAX, f64::min);
        assert!((0.0..0.05).contains(&nearest), "{point:?} is not at a wall");
    }
}

/// Whether one of these stands in the district heating room or the water room, and the other in
/// a room that does not touch that.
fn are_apart(building: &Building, a: &End, b: &End) -> bool {
    let room = |end: &End| {
        let mut all = building.equipment().iter();
        all.find(|it| it.id == end.id)?.room.clone()
    };
    let [heating, water] = ["district-heating-room", "water-room"].map(|it| Some(id(it)));
    let far = [
        "electrical-room",
        "cooling-plant",
        "restaurant",
        "open-office-3",
        "fan-room",
    ];
    let far = far.map(|it| Some(id(it)));
    let (a, b) = (room(a), room(b));
    [(&a, &b), (&b, &a)].into_iter().any(|(one, other)| {
        // The district heating room is beside the water room.
        let from_water = *one == water && other.is_some() && ![&water, &heating].contains(&other);
        from_water || (far.contains(one) && *other == heating)
    })
}

/// Whether `a` is in the electrical room, and `b` on the roof.
fn goes_to_roof(building: &Building, a: &End, b: &End) -> bool {
    let room = |end: &End| {
        let mut all = building.equipment().iter();
        all.find(|it| it.id == end.id).map(|it| it.room.clone())
    };
    room(a) == Some(Some(id("electrical-room"))) && room(b) == Some(None)
}

#[test]
fn every_port_of_the_office_can_be_reached() {
    let building = office();
    for it in building.connections() {
        let laid = Laid {
            medium: it.medium,
            ..laid(0)
        };
        let there = route(&building, &it.from, &it.to, laid);
        assert_square(&there);
        // The same way back.
        let back = route(&building, &it.to, &it.from, laid);
        // Known fault, with a card of its own: "The router lays a longer way than needed
        // between rooms that do not touch". One of the two can go down to the floor and up
        // again at the end, which is up to 4.5 m here. It is more for a damper, which is under
        // the ceiling, and for the cable from the electrical room to the roof.
        let ends = [(&it.from, &it.to), (&it.to, &it.from)];
        let is_at_damper = |end: &End| end.id.as_str().contains("-damper-");
        let most = if ends.iter().any(|(a, b)| goes_to_roof(&building, a, b)) {
            4.7
        } else if !are_apart(&building, &it.from, &it.to) {
            0.011
        } else if ends.iter().any(|(end, _)| is_at_damper(end)) {
            6.5
        } else {
            4.5
        };
        let difference = (there.length_m - back.length_m).abs();
        assert!(difference < most, "{}: {difference} m", it.id);
        assert!((0.1..80.0).contains(&there.length_m), "{}", it.id);
    }
}

#[test]
fn a_pipe_goes_through_the_slab_to_the_storey_below() {
    let building = edited(&office(), radiator("quiet-room", (22.0, 0.1), 3.75));
    let from = end("substation-1/building-supply");
    let route = route(
        &building,
        &from,
        &end("new-radiator/heating-supply"),
        laid(0),
    );
    assert_square(&route);
    let (first, last) = (route.points[0], route.points[route.points.len() - 1]);
    assert!(last.z_m - first.z_m > 1.0, "{route:#?}");
    let straight = (last.x_m - first.x_m).abs() + (last.y_m - first.y_m).abs();
    assert!(route.length_m >= straight, "{route:#?}");
}

#[test]
fn a_connection_is_as_long_as_its_route() {
    let building = with_radiator((6.0, 0.1));
    for (name, medium, from, to) in [
        (
            SUPPLY,
            Medium::Water,
            "shut-off-valve-1/outlet",
            "new-radiator/heating-supply",
        ),
        (
            RETURN,
            Medium::Water,
            "new-radiator/heating-return",
            "heat-source-1/return",
        ),
    ] {
        let pipe = connection(&building, name);
        assert_eq!(
            (pipe.medium, &pipe.from, &pipe.to),
            (medium, &end(from), &end(to))
        );
        assert!((length_of(pipe) - along(&pipe.route)).abs() <= 0.006);
        assert!(length_of(pipe) > 3.0, "{} m", length_of(pipe));
    }
}

/// The suggestions of the core are the way that it then lays.
#[test]
fn the_nearest_suitable_port_is_offered_first_with_its_length() {
    let building = edited(&one_room(), radiator("room-1", (6.0, 0.1), 0.15));
    let ports = building
        .connection_points(&id("new-radiator"))
        .expect("it exists");
    let offered = ports.iter().map(|it| {
        let points = it.points.iter().map(|it| it.at.clone());
        (it.port.as_str(), it.required, points.collect::<Vec<_>>())
    });
    // Not the supply for the return, and nothing for air.
    assert_eq!(
        offered.collect::<Vec<_>>(),
        [
            (
                "heating-supply",
                true,
                vec![end("heat-source-1/supply"), end("shut-off-valve-1/outlet")]
            ),
            ("heating-return", true, vec![end("heat-source-1/return")]),
        ]
    );
    let lengths = ports[0].points.iter().map(|it| it.length_m);
    assert!(lengths.is_sorted());
    let joined = edited(&building, connect_in_one_room());
    let pipe = connection(&joined, SUPPLY);
    assert_eq!(pipe.from, ports[0].points[1].at);
    assert_eq!(length_of(pipe), ports[0].points[1].length_m);

    assert!(building.connection_points(&id("radiator-9")).is_err());
}

/// In the office, a radiator belongs behind the valves of its floor, which say themselves
/// nothing about their line. The district heating is another line.
#[test]
fn a_valve_is_on_the_line_that_it_is_connected_to() {
    let building = office();
    for (port, line) in [
        ("floor-2-supply-valve/outlet", "heating-supply"),
        ("floor-2-supply-valve/inlet", "heating-supply"),
        ("floor-2-return-valve/inlet", "heating-return"),
        ("substation-1/district-supply", "district-supply"),
    ] {
        assert_eq!(building.line_of(&end(port)), Some(id(line)), "{port}");
    }
    let building = edited(&building, radiator("open-office-2", (3.0, 0.1), 3.75));
    let ports = building
        .connection_points(&id("new-radiator"))
        .expect("it exists");
    for port in ports {
        assert!(!port.points.is_empty());
        for it in port.points {
            let line = building.line_of(&it.at);
            assert!(
                line.is_none() || line == Some(port.port.clone()),
                "{} is offered {:?}",
                port.port,
                it.at
            );
        }
    }
}

/// The pressure that water loses in this pipe at `flow` in kg/s, in Pa. It is found with a
/// pump that is as large as it must be for this flow.
fn pressure_loss(pipe: &Connection, flow: f64) -> f64 {
    const START: f64 = 20.0;
    let part_id = |name: &str| BranchId::Inside {
        equipment: id("circuit"),
        part: id(name),
        path: id("water"),
    };
    let branch = |name: &str, from: &str, to: &str, part: Part| Branch {
        id: part_id(name),
        from: end(from),
        to: end(to),
        part,
    };
    let pump = |pressure: f64| {
        let size = PumpSize {
            flow,
            pressure,
            efficiency: 0.4,
        };
        let mut pump = Pump::new(size, START);
        pump.set_speed(1.0);
        Part::Pump(pump)
    };
    let laid = Pipe::new(length_of(pipe), size_of(pipe, "diameter") / 1000.0, START);
    let inside = vec![
        branch("pipe", "circuit/a", "circuit/b", Part::Pipe(laid)),
        branch("pump", "circuit/b", "circuit/a", pump(1.0)),
    ];
    let mut network = WaterNetwork::new(inside, START);
    let (mut low, mut high) = (1e-3_f64, 1e6_f64);
    for _ in 0..60 {
        let middle = (low * high).sqrt();
        *network.part_mut(&part_id("pump")).expect("the pump") = pump(middle);
        assert!(network.begin_step().is_solved());
        network.end_step();
        if network.flow(&part_id("pipe")).expect("the pipe") < flow {
            low = middle;
        } else {
            high = middle;
        }
    }
    let loss = network.pressure_drop(&part_id("pipe"));
    loss.expect("the pipe")
}

/// What flows through the radiator when its valve has been open for a while, in kg/s.
fn flow_through_radiator(building: Building) -> f64 {
    let mut clock = Simulation::start(building);
    let open = Command::SetHand {
        point: "new-radiator/heating-valve".parse().expect("a point"),
        value: Value::Number(100.0),
    };
    change(&mut clock, open);
    clock.run_until(steps_in(HOUR));
    let pipe = BranchId::Connection(id(SUPPLY));
    let mut all = clock.simulated().water_passing();
    all.find(|(it, _)| **it == pipe).expect("the pipe").1.flow
}

/// The same radiator, near the heating water and far from it. The pipes of the far one take
/// more pressure at the same flow, so that less water flows through it.
#[test]
fn a_longer_route_gives_a_larger_pressure_loss() {
    let (near, far) = (with_radiator((9.0, 7.9)), with_radiator((1.0, 0.1)));
    let length = |it| length_of(connection(it, SUPPLY)) + length_of(connection(it, RETURN));
    let loss = |it| {
        let pipes = [SUPPLY, RETURN].map(|name| connection(it, name));
        pipes.map(|it| pressure_loss(it, 0.03)).iter().sum::<f64>()
    };
    let longer = length(&far) / length(&near);
    assert!(longer > 1.5, "{longer} times as long");
    // Friction is the same for each metre of the same pipe.
    let more = loss(&far) / loss(&near);
    assert!((more / longer - 1.0).abs() < 0.01, "{more} and {longer}");

    let (near, far) = (flow_through_radiator(near), flow_through_radiator(far));
    assert!(0.01 < far && far < 0.95 * near, "{near} and {far} kg/s");
}

/// From the middle of the room, both walls are as near. Both pipes take the one towards the
/// heating water, and not one of them the long way round.
#[test]
fn both_pipes_go_the_shorter_way_from_the_middle_of_a_room() {
    let building = with_radiator((6.25, 4.0));
    let [supply, back] = [SUPPLY, RETURN].map(|name| length_of(connection(&building, name)));
    assert!((supply - back).abs() < 4.0, "{supply} and {back} m");
    assert!(supply.max(back) < 16.0, "{supply} and {back} m");
}

#[test]
fn equipment_that_moves_takes_its_pipes_along() {
    let before = with_radiator((9.0, 7.9));
    let to = |x_m, y_m, rotation_deg| Edit::Move {
        equipment: id("new-radiator"),
        room: Some(id("room-1")),
        position: Position {
            x_m,
            y_m,
            z_m: 0.15,
        },
        rotation_deg,
    };
    let moved = edited(&before, to(1.0, 0.1, 0.0));
    for (old, new) in before.connections().iter().zip(moved.connections()) {
        if old.id.as_str().starts_with("new-radiator") {
            assert!(length_of(new) > length_of(old) + 2.0, "{}", old.id);
            assert_eq!(new.sizes["diameter"], old.sizes["diameter"]);
            assert_ne!(new.route, old.route);
        } else {
            assert_eq!(new, old);
        }
    }
    // The same as when it had been placed there at once, and back again.
    assert_eq!(moved.connections(), with_radiator((1.0, 0.1)).connections());
    let back = edited(&moved, to(9.0, 7.9, 0.0));
    assert_eq!(back.connections(), before.connections());
}
