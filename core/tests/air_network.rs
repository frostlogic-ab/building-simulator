//! Pressure and flow of the air, and the parts it passes.

#[path = "common/air_handling_unit.rs"]
mod air_handling_unit;
mod common;

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fs;
use std::path::Path;
use std::time::Duration;

use air_handling_unit::{air_handling_unit, part_id, set_dampers, set_fans};
use bsim_core::clock::{Clock, Moment, STEP, Simulated};
use bsim_core::equipment::library;
use bsim_core::model::connection::End;
use bsim_core::model::file::load;
use bsim_core::model::values::{Value, ValueSpec};
use bsim_core::model::{Building, Id};
use bsim_core::physics::air_network::{
    AirNetwork, AirTerminal, Branch, BranchId, ClothDuct, Damper, Duct, Fan, FanSize, Filter,
    LITRE_PER_SECOND, Part, Resistance,
};
use bsim_core::physics::balance::{Balanced, HeatReport, Side};
use bsim_core::points::{Access, Actuator, Kind, PointId, PointSpec, Points, SafePosition};
use bsim_core::random::Random;
use chrono::NaiveDate;
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

/// Mass must be conserved in each junction within this share: 0.01%.
const MASS_TOLERANCE: f64 = 1e-4;
/// What the unit is built for, in kg/s: 150 l/s.
const RATED_FLOW: f64 = 150.0 * LITRE_PER_SECOND;

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn duct_id(connection: &str) -> BranchId {
    BranchId::Connection(id(connection))
}

fn one_room() -> Building {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    load(&folder, &library()).expect("one-room should be valid")
}

/// `one-room` with `change` made to its list of connections.
fn one_room_with(change: impl FnOnce(&mut Vec<Json>)) -> Building {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    let folder = TempDir::new().expect("a temporary folder");
    for entry in fs::read_dir(from).expect("one-room should be readable") {
        let path = entry.expect("a folder entry").path();
        // The project of the BMS is in a folder of its own.
        if path.is_dir() {
            continue;
        }
        let copy = folder.path().join(path.file_name().expect("a file name"));
        fs::copy(&path, copy).expect("the copy should be writable");
    }
    let path = folder.path().join("connections.json");
    let text = fs::read_to_string(&path).expect("the file should be readable");
    let mut json: Json = serde_json::from_str(&text).expect("one-room should be JSON");
    let connections = json["connections"].as_array_mut();
    change(connections.expect("a list of connections"));
    fs::write(&path, json.to_string()).expect("the copy should be writable");
    load(folder.path(), &library()).expect("the changed building should be valid")
}

/// The unit joined with the ducts and the room of `one-room`, fans at full speed.
fn running() -> AirNetwork {
    let mut network = air_handling_unit();
    network.connect(&one_room());
    set_fans(&mut network, 1.0);
    solve(&mut network);
    network
}

/// Takes one step, and checks that there is a solution in which mass is conserved.
#[track_caller]
fn solve(network: &mut AirNetwork) {
    let outcome = network.step();
    assert!(outcome.is_solved(), "{outcome:?}");
    assert_mass_is_conserved(network);
}

/// Adds up the flows in and out of every junction, except the outdoors.
#[track_caller]
fn assert_mass_is_conserved(network: &AirNetwork) {
    let mut junctions: BTreeMap<&End, (f64, f64)> = BTreeMap::new();
    for (branch, flow) in network.flows() {
        let (from, to) = if flow < 0.0 {
            (&branch.to, &branch.from)
        } else {
            (&branch.from, &branch.to)
        };
        junctions.entry(from).or_default().1 += flow.abs();
        junctions.entry(to).or_default().0 += flow.abs();
    }
    for (junction, (inward, outward)) in junctions {
        if junction.id.as_str() == "outdoor" {
            continue;
        }
        // One millionth of a gram per second is still air.
        let allowed = MASS_TOLERANCE * inward.max(outward) + 1e-9;
        let missing = (inward - outward).abs();
        assert!(
            missing <= allowed,
            "{junction:?}: {inward} kg/s in, {outward} kg/s out"
        );
    }
}

fn flow(network: &AirNetwork, id: &BranchId) -> f64 {
    network.flow(id).expect("the branch exists")
}

fn pressure_drop(network: &AirNetwork, id: &BranchId) -> f64 {
    network.pressure_drop(id).expect("the branch exists")
}

fn fan<'a>(network: &'a mut AirNetwork, name: &str) -> &'a mut Fan {
    match network.part_mut(&part_id(name)) {
        Some(Part::Fan(fan)) => fan,
        other => panic!("{name} is {other:?}"),
    }
}

fn damper<'a>(network: &'a mut AirNetwork, name: &str) -> &'a mut Damper {
    match network.part_mut(&part_id(name)) {
        Some(Part::Damper(damper)) => damper,
        other => panic!("{name} is {other:?}"),
    }
}

#[track_caller]
fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    let off = (actual - expected).abs();
    assert!(
        off <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

/// Parts between places with these names. `outdoor` is the outdoors.
fn network(parts: Vec<(&str, &str, &str, Part)>) -> AirNetwork {
    let end = |name: &str| match name {
        "outdoor" => End {
            id: id("outdoor"),
            port: id("air"),
        },
        name => End {
            id: id("ahu-1"),
            port: id(name),
        },
    };
    let branches = parts.into_iter().map(|(name, from, to, part)| Branch {
        id: part_id(name),
        from: end(from),
        to: end(to),
        part,
    });
    AirNetwork::new(branches.collect())
}

fn fan_size(pressure: f64) -> FanSize {
    FanSize {
        flow: RATED_FLOW,
        pressure,
        efficiency: 0.5,
    }
}

fn running_fan(pressure: f64) -> Part {
    let mut fan = Fan::new(fan_size(pressure), 20.0);
    fan.set_speed(1.0);
    Part::Fan(fan)
}

/// A fan that feeds two branches, each with a damper and an air terminal.
fn two_branches() -> AirNetwork {
    let branch = || Part::Damper(Damper::new(0.02));
    let terminal = || Part::AirTerminal(AirTerminal::new(0.16));
    let mut network = network(vec![
        ("fan", "outdoor", "start", running_fan(200.0)),
        ("duct", "start", "split", Part::Duct(Duct::new(10.0, 0.25))),
        ("damper-1", "split", "end-1", branch()),
        ("damper-2", "split", "end-2", branch()),
        ("terminal-1", "end-1", "outdoor", terminal()),
        ("terminal-2", "end-2", "outdoor", terminal()),
    ]);
    solve(&mut network);
    network
}

// The network.

#[test]
fn the_unit_in_one_room_gives_the_flow_it_is_built_for() {
    let network = running();
    for (_, flow) in network.flows() {
        assert_close(flow / LITRE_PER_SECOND, 150.0, 1.5);
    }
    assert_close(
        pressure_drop(&network, &part_id("supply-filter")),
        80.0,
        1.0,
    );
    assert_close(pressure_drop(&network, &part_id("supply-fan")), -286.0, 3.0);

    // The room lies between the two fans, so it stays close to the outdoors.
    let room = End {
        id: id("room-1"),
        port: id("air"),
    };
    let pressure = network.pressure(&room).expect("the room is there");
    assert_close(pressure, 0.0, 5.0);
    let outdoors = network.flows().find(|(it, _)| it.from.id == id("outdoor"));
    let (duct, _) = outdoors.expect("a duct from outdoors");
    assert_eq!(network.pressure(&duct.from), Some(0.0));
}

#[test]
fn mass_is_conserved_while_everything_moves() {
    let mut network = running();
    for step in 0..=240 {
        let share = f64::from(step) / 240.0;
        set_fans(&mut network, 1.0 - share);
        set_dampers(&mut network, (1.0 - 2.0 * share).abs());
        solve(&mut network);
    }
}

#[test]
fn closing_one_damper_raises_the_flow_in_the_other_branch() {
    let mut network = two_branches();
    let flows = |network: &AirNetwork| {
        ["damper-1", "damper-2", "fan"].map(|it| flow(network, &part_id(it)))
    };
    let first = flows(&network);
    assert_close(first[0], first[1], 1e-6);

    let mut before = first;
    for tenths in (0..10).rev() {
        damper(&mut network, "damper-1").set_position(f64::from(tenths) / 10.0);
        solve(&mut network);
        let now = flows(&network);
        assert!(now[0] < before[0], "less through the damper that closes");
        assert!(now[1] > before[1], "more through the other");
        assert!(now[2] < before[2], "less through the fan");
        before = now;
    }
    assert!(before[0] < 0.001 * first[0], "a closed damper hardly leaks");
    assert!(before[1] > 1.2 * first[1], "{before:?} after {first:?}");
}

/// The fan laws hold exactly when all losses rise with the square of the flow, as
/// the next test shows. In a real unit, half the air still takes more than a quarter
/// of the pressure in the filter, so the flow falls to about 46%. The test allows
/// 5 percentage points for the flow, and 0.5 for the power.
#[test]
fn half_the_fan_speed_gives_half_the_flow_and_an_eighth_of_the_power() {
    let measure = |network: &mut AirNetwork| {
        ["supply-fan", "extract-fan"].map(|name| {
            let flow = flow(network, &part_id(name));
            (flow, fan(network, name).power(flow))
        })
    };
    let mut network = running();
    let full = measure(&mut network);
    set_fans(&mut network, 0.5);
    solve(&mut network);
    let half = measure(&mut network);

    for ((full_flow, full_power), (half_flow, half_power)) in full.into_iter().zip(half) {
        let (flow, power) = (half_flow / full_flow, half_power / full_power);
        println!(
            "{:.1}% of the flow, {:.2}% of the power",
            flow * 100.0,
            power * 100.0
        );
        assert_close(flow, 0.5, 0.05);
        assert_close(power, 0.125, 0.005);
    }
}

#[test]
fn without_a_filter_or_duct_the_fan_laws_hold_exactly() {
    let resistance = Part::Resistance(Resistance::new(RATED_FLOW, 200.0));
    let mut network = network(vec![
        ("fan", "outdoor", "middle", running_fan(200.0)),
        ("resistance", "middle", "outdoor", resistance),
    ]);
    solve(&mut network);
    let full = flow(&network, &part_id("fan"));
    let power = fan(&mut network, "fan").power(full);
    fan(&mut network, "fan").set_speed(0.5);
    solve(&mut network);
    let half = flow(&network, &part_id("fan"));
    assert_close(half / full, 0.5, 0.001);
    assert_close(fan(&mut network, "fan").power(half) / power, 0.125, 0.001);
}

#[test]
fn still_air_is_a_solution_too() {
    // From full flow, and from the start.
    let mut fresh = air_handling_unit();
    fresh.connect(&one_room());
    for mut network in [running(), fresh] {
        set_fans(&mut network, 0.0);
        set_dampers(&mut network, 0.0);
        solve(&mut network);
        for (branch, flow) in network.flows() {
            assert!(flow.abs() < 1e-6 * RATED_FLOW, "{:?}: {flow}", branch.id);
        }
    }
}

#[test]
fn closed_dampers_stop_running_fans_except_for_a_leak() {
    let mut network = running();
    set_dampers(&mut network, 0.0);
    solve(&mut network);
    for (branch, flow) in network.flows() {
        let share = flow / RATED_FLOW;
        assert!((0.0..0.002).contains(&share), "{:?}: {share}", branch.id);
    }
    let pressure = pressure_drop(&network, &part_id("supply-fan"));
    assert_close(pressure, -1.5 * 286.0, 1.0);
}

#[test]
fn one_fan_alone_pulls_the_air_through_the_other() {
    let mut network = running();
    fan(&mut network, "supply-fan").set_speed(0.0);
    solve(&mut network);
    let share = flow(&network, &duct_id("supply-air-duct")) / RATED_FLOW;
    assert!((0.4..0.8).contains(&share), "{share}");
    assert!(pressure_drop(&network, &part_id("supply-fan")) > 0.0);
}

#[test]
fn parts_without_a_way_outdoors_have_a_solution_too() {
    // The unit before any duct is connected: two rows of parts with open ends.
    let mut network = air_handling_unit();
    set_fans(&mut network, 1.0);
    solve(&mut network);
    for (branch, flow) in network.flows() {
        assert!(flow.abs() < 1e-6 * RATED_FLOW, "{:?}: {flow}", branch.id);
    }
    assert_close(
        pressure_drop(&network, &part_id("supply-fan")),
        -1.5 * 286.0,
        0.01,
    );
}

#[test]
fn it_starts_from_the_last_solution() {
    let mut fresh = air_handling_unit();
    fresh.connect(&one_room());
    set_fans(&mut fresh, 1.0);
    let from_still_air = fresh.step().rounds;

    let mut network = running();
    assert_eq!(network.step().rounds, 0, "nothing has changed");
    set_fans(&mut network, 0.99);
    let after_a_small_change = network.step().rounds;
    assert!(
        (1..from_still_air).contains(&after_a_small_change),
        "{after_a_small_change} rounds, and {from_still_air} from still air"
    );
}

/// The solution may not depend on where the solver starts. This also tries many
/// networks that nobody would build.
#[test]
fn random_networks_have_one_solution() {
    let mut random = Random::new(1);
    let mut between = |low: f64, high: f64| low + (high - low) * random.next_f64();
    for _ in 0..300 {
        let places = between(2.0, 15.0) as usize;
        let name = |number: usize| match number {
            0 => "outdoor".to_owned(),
            number => format!("place-{number}"),
        };
        let mut branches = Vec::new();
        for number in 0..2 * places {
            // The first ones join every place with one before it.
            let (from, to) = if number + 1 < places {
                (between(0.0, number as f64 + 1.0) as usize, number + 1)
            } else {
                let mut any = || between(0.0, places as f64) as usize;
                (any(), any())
            };
            let flow = 10_f64.powf(between(-2.0, 1.0));
            let pressure = between(5.0, 1000.0);
            let part = match between(0.0, 5.0) as u32 {
                0 => {
                    let size = FanSize {
                        flow,
                        pressure,
                        efficiency: 0.6,
                    };
                    let mut fan = Fan::new(size, 20.0);
                    fan.set_speed((between(-0.2, 1.2)).clamp(0.0, 1.0));
                    Part::Fan(fan)
                }
                1 => {
                    let mut damper = Damper::new(flow / 5.0);
                    damper.set_position((between(-0.5, 1.2)).clamp(0.0, 1.0));
                    Part::Damper(damper)
                }
                2 => Part::Filter(Filter::new(flow, pressure)),
                3 => Part::Duct(Duct::new(between(0.1, 50.0), between(0.05, 1.0))),
                _ => Part::Resistance(Resistance::new(flow, pressure)),
            };
            branches.push((format!("part-{number}"), name(from), name(to), part));
        }
        let parts = branches.iter();
        let parts = parts.map(|(id, from, to, part)| (&**id, &**from, &**to, part.clone()));
        let mut network = network(parts.collect());
        solve(&mut network);
        let first: Vec<_> = network.flows().map(|(_, flow)| flow).collect();

        // Somewhere else, and back again.
        let set_all = |network: &mut AirNetwork, change: &dyn Fn(&mut Fan, &Fan)| {
            for (id, _, _, part) in &branches {
                if let (Some(Part::Fan(fan)), Part::Fan(old)) =
                    (network.part_mut(&part_id(id)), part)
                {
                    change(fan, old);
                }
            }
        };
        set_all(&mut network, &|fan, old| fan.set_speed(1.0 - old.speed()));
        solve(&mut network);
        set_all(&mut network, &|fan, old| fan.set_speed(old.speed()));
        solve(&mut network);
        for (first, (_, second)) in first.iter().zip(network.flows()) {
            assert_close(second, *first, 1e-6 * first.abs() + 1e-6);
        }
    }
}

// Changes while the building runs.

#[test]
fn new_connections_leave_the_parts_as_they_are() {
    let mut network = running();
    set_fans(&mut network, 0.8);
    set_dampers(&mut network, 0.6);
    solve(&mut network);
    let supply = flow(&network, &part_id("supply-fan"));
    fan(&mut network, "supply-fan").step(supply, 10.0);
    let parts = |network: &AirNetwork| -> Vec<(BranchId, Part)> {
        let inside = network
            .flows()
            .map(|(it, _)| (it.id.clone(), it.part.clone()));
        inside
            .filter(|(id, _)| matches!(id, BranchId::Inside { .. }))
            .collect()
    };
    let before = parts(&network);

    // A second supply air duct beside the first.
    let bigger = one_room_with(|connections| {
        let duct = connections.iter().find(|it| it["id"] == "supply-air-duct");
        let mut second = duct.expect("the supply air duct").clone();
        second["id"] = json!("supply-air-duct-2");
        connections.push(second);
    });
    network.connect(&bigger);
    assert_eq!(parts(&network), before);
    solve(&mut network);
    let ducts = ["supply-air-duct", "supply-air-duct-2"];
    let [first, second] = ducts.map(|it| flow(&network, &duct_id(it)));
    assert_close(first, second, 1e-6);
    assert!(first + second > supply, "two ducts take less pressure");

    // And without it again.
    network.connect(&one_room());
    assert_eq!(parts(&network), before);
    solve(&mut network);
    assert_eq!(network.flow(&duct_id("supply-air-duct-2")), None);
    assert_close(flow(&network, &part_id("supply-fan")), supply, 1e-6);
}

#[test]
fn a_bigger_fan_gives_more_air_at_the_same_speed() {
    let mut network = running();
    let before = flow(&network, &part_id("supply-fan"));
    let temperature = fan(&mut network, "supply-fan").temperature();
    let bigger = FanSize {
        flow: 2.0 * RATED_FLOW,
        ..fan_size(400.0)
    };
    fan(&mut network, "supply-fan").resize(bigger);
    solve(&mut network);
    let after = flow(&network, &part_id("supply-fan"));
    assert!(after > 1.1 * before, "{after} after {before}");
    let fan = fan(&mut network, "supply-fan");
    assert_eq!((fan.speed(), fan.temperature()), (1.0, temperature));
}

/// The actuator that moves a damper is a point. The flow follows where the blades
/// really are, not where they are asked to be.
#[test]
fn a_damper_closes_in_its_travel_time() {
    let actuator = Actuator {
        travel_time: Duration::from_secs(60),
        safe_position: SafePosition::At(Value::Number(0.0)),
        position_sensor: None,
        access: Access::ReadWrite,
    };
    let percent = ValueSpec::number("damper-1", "%", 0.0, 100.0);
    let spec = PointSpec::new(percent, Kind::Actuator(actuator));
    let point: PointId = "ahu-1/damper-1".parse().expect("a point");
    let mut points = Points::default();
    points.add(id("ahu-1"), spec, Value::Number(100.0));
    // Without power, the spring closes it.
    points.set_driven(&point, false);

    let mut network = two_branches();
    let mut last = flow(&network, &part_id("damper-2"));
    for second in 1..=60 {
        for _ in 0..2 {
            points.move_actuators();
            let position = points.values(&point).and_then(|it| it.true_value);
            let Some(Value::Number(percent)) = position else {
                panic!("the damper is at {position:?}");
            };
            damper(&mut network, "damper-1").set_position(percent / 100.0);
            solve(&mut network);
        }
        let open = 1.0 - f64::from(second) / 60.0;
        assert_close(damper(&mut network, "damper-1").position(), open, 1e-9);
        let now = flow(&network, &part_id("damper-2"));
        assert!(now > last, "the other branch gets more in second {second}");
        last = now;
    }
}

// The parts, one by one.

/// The pressure that `part` takes at `flow`, with a very strong fan to force it.
fn loss(part: Part, flow: f64) -> f64 {
    // This fan gives twice the rated flow without any pressure, and its pressure
    // is so high that the part hardly changes the flow.
    let size = FanSize {
        flow,
        pressure: 1e7,
        efficiency: 0.5,
    };
    let mut fan = Fan::new(size, 20.0);
    fan.set_speed(1.0);
    let wall = Part::Resistance(Resistance::new(flow, 1e7));
    let mut network = network(vec![
        ("fan", "outdoor", "a", Part::Fan(fan)),
        ("wall", "a", "b", wall),
        ("part", "b", "outdoor", part),
    ]);
    solve(&mut network);
    assert_close(self::flow(&network, &part_id("part")) / flow, 1.0, 1e-3);
    pressure_drop(&network, &part_id("part"))
}

#[test]
fn a_fan_gives_its_rated_pressure_and_uses_its_rated_power() {
    let resistance = Part::Resistance(Resistance::new(RATED_FLOW, 300.0));
    let mut network = network(vec![
        ("fan", "outdoor", "middle", running_fan(300.0)),
        ("resistance", "middle", "outdoor", resistance),
    ]);
    solve(&mut network);
    let flow = flow(&network, &part_id("fan"));
    assert_close(flow / RATED_FLOW, 1.0, 1e-4);
    assert_close(pressure_drop(&network, &part_id("fan")), -300.0, 0.05);
    // 150 l/s against 300 Pa is 45 W of air power, at 50% efficiency.
    assert_close(fan(&mut network, "fan").power(flow), 90.0, 0.05);
}

#[test]
fn the_efficiency_of_a_fan_is_never_above_its_best() {
    let mut fan = Fan::new(fan_size(300.0), 20.0);
    for speed in [0.2, 0.6, 1.0] {
        fan.set_speed(speed);
        for percent in 0..200 {
            let share = f64::from(percent) / 100.0;
            let pressure = 300.0 * speed * speed * (1.5 - 0.5 * share * share);
            let flow = share * speed * RATED_FLOW;
            let useful = pressure * flow / 1.2;
            assert!(useful <= 0.5 * fan.power(flow) + 1e-9, "at {percent}%");
        }
    }
    fan.set_speed(0.0);
    assert_eq!(fan.power(RATED_FLOW), 0.0);
}

#[test]
fn losses_follow_the_flow() {
    let filter = || Part::Filter(Filter::new(RATED_FLOW, 80.0));
    assert_close(loss(filter(), RATED_FLOW), 80.0, 0.2);
    // Half of it creeps through: 0.7 · 1/2 + 0.3 · 1/4 of the pressure.
    assert_close(loss(filter(), RATED_FLOW / 2.0), 34.0, 0.2);

    let coil = || Part::Resistance(Resistance::new(RATED_FLOW, 40.0));
    assert_close(loss(coil(), RATED_FLOW), 40.0, 0.1);
    assert_close(loss(coil(), RATED_FLOW / 2.0), 10.0, 0.1);

    // At 3 m/s, moving air has a pressure of 5.4 Pa.
    let area = PI * 0.25 * 0.25 / 4.0;
    let terminal = Part::AirTerminal(AirTerminal::new(0.25));
    assert_close(loss(terminal, 3.0 * area * 1.2), 5.0 * 5.4, 0.1);
}

/// Loss coefficients that ASHRAE 825-RP gives for the straight part of the curve,
/// and those of an open and a closed damper.
#[test]
fn a_damper_follows_its_curve() {
    let area = 0.05;
    let coefficient = |position: f64| {
        let mut damper = Damper::new(area);
        damper.set_position(position);
        // 5.4 Pa again.
        loss(Part::Damper(damper), 3.0 * area * 1.2) / 5.4
    };
    assert_close(coefficient(1.0), 0.45, 0.002);
    for position in [0.25_f64, 0.5] {
        let expected = (-1.51 + 0.105 * 90.0 * (1.0 - position)).exp();
        assert_close(coefficient(position) / expected, 1.0, 0.005);
    }
    let mut last = f64::INFINITY;
    for percent in 20..=100 {
        let now = coefficient(f64::from(percent) / 100.0);
        assert!(now < last, "at {percent}%: {now} after {last}");
        last = now;
    }
}

/// Against the Colebrook equation, which the common duct charts are drawn with.
#[test]
fn a_duct_takes_the_pressure_that_the_charts_give() {
    for (diameter, speed) in [(0.1, 2.0), (0.25, 3.0), (0.25, 8.0), (1.0, 6.0)] {
        let area = PI * diameter * diameter / 4.0;
        let reynolds = 1.2 * speed * diameter / 1.8e-5;
        let mut factor = 0.02_f64;
        for _ in 0..50 {
            let wall = 9e-5 / diameter / 3.7 + 2.51 / (reynolds * factor.sqrt());
            factor = (-2.0 * wall.log10()).powi(-2);
        }
        let expected = factor * 10.0 / diameter * 1.2 * speed * speed / 2.0;
        let duct = Part::Duct(Duct::new(10.0, diameter));
        let found = loss(duct, speed * area * 1.2);
        assert_close(found / expected, 1.0, 0.03);
    }
    // Slow air: 32 · viscosity · length · speed / diameter².
    let (diameter, speed) = (0.1, 0.1);
    let duct = Part::Duct(Duct::new(100.0, diameter));
    let found = loss(duct, speed * PI * diameter * diameter / 4.0 * 1.2);
    assert_close(found / (32.0 * 1.8e-5 * 100.0 * speed / 0.01), 1.0, 0.01);
}

/// Its cloth takes what it is built for. Friction takes a third of that in a duct with an end, since
/// less and less air is left on the way.
#[test]
fn a_duct_of_cloth_takes_the_pressure_of_its_holes_and_some_friction() {
    let flow = 0.6;
    let end = |it: f64| loss(Part::Duct(Duct::new(it, 0.4)), flow);
    let cloth = loss(Part::ClothDuct(ClothDuct::new(30.0, 0.4, flow, 80.0)), flow);
    assert_close(cloth, 80.0 + end(30.0) / 3.0, 0.01);
    let half = loss(
        Part::ClothDuct(ClothDuct::new(30.0, 0.4, flow, 80.0)),
        flow / 2.0,
    );
    assert!(half < 0.3 * cloth, "{half} and {cloth} Pa");
}

#[test]
fn a_duct_has_an_air_terminal_where_it_ends_in_a_room_or_outdoors() {
    let network = running();
    let through = flow(&network, &duct_id("supply-air-duct"));
    let plain = loss(Part::Duct(Duct::new(6.0, 0.25)), through);
    let terminal = loss(Part::AirTerminal(AirTerminal::new(0.25)), through);
    let found = pressure_drop(&network, &duct_id("supply-air-duct"));
    assert_close(found, plain + terminal, 0.1);
}

// Fan heat.

/// Outdoor air that passes a fan and goes out again.
struct Blown {
    network: AirNetwork,
    air_in: f64,
    air_out: f64,
}

impl Blown {
    fn start() -> Clock<Self> {
        let resistance = Part::Resistance(Resistance::new(RATED_FLOW, 300.0));
        let blown = Self {
            network: network(vec![
                ("fan", "outdoor", "middle", running_fan(300.0)),
                ("resistance", "middle", "outdoor", resistance),
            ]),
            air_in: 10.0,
            air_out: 20.0,
        };
        let monday = NaiveDate::from_ymd_opt(2026, 1, 12).and_then(|it| it.and_hms_opt(0, 0, 0));
        Clock::new(blown, monday.expect("a valid time"), 1)
    }
}

impl Simulated for Blown {
    type Command = ();

    fn apply(&mut self, _: Moment, _: u64, (): ()) {}

    fn step(&mut self, now: Moment, _: &mut Random) {
        // A fan that stops after five minutes, and starts again after ten.
        let stands = (600..1200).contains(&now.step());
        let speed = if stands { 0.0 } else { 1.0 };
        fan(&mut self.network, "fan").set_speed(speed);
        solve(&mut self.network);
        let flow = flow(&self.network, &part_id("fan"));
        self.air_out = fan(&mut self.network, "fan").step(flow, self.air_in);
    }
}

impl Balanced for Blown {
    fn heat_reports(&self) -> Vec<HeatReport> {
        let flow = flow(&self.network, &part_id("fan"));
        let Some(Part::Fan(fan)) = self.network.part(&part_id("fan")) else {
            panic!("there is a fan");
        };
        // The air outside, which brings its heat in and takes it out again.
        let (heat_in, heat_out) = (flow * 1006.0 * self.air_in, flow * 1006.0 * self.air_out);
        let outdoors = HeatReport::new("outdoor air", 0.0)
            .heat_in(Side::Outside, heat_in)
            .heat_out(Side::Part, heat_in)
            .heat_in(Side::Part, heat_out)
            .heat_out(Side::Outside, heat_out);
        vec![fan.heat_report("fan"), outdoors]
    }
}

#[test]
fn all_electricity_of_a_fan_ends_as_heat_in_the_air() {
    let mut clock = Blown::start();
    assert_balance(&mut clock, Duration::from_secs(300));
    // 90 W in 0.18 kg/s.
    let warmer = clock.simulated().air_out - clock.simulated().air_in;
    assert_close(warmer, 90.0 / (0.18 * 1006.0), 0.001);

    // It stops, gives off its last heat, and starts again.
    assert_balance(&mut clock, Duration::from_secs(600));
    assert_eq!(
        STEP,
        Duration::from_millis(500),
        "the times above are in steps"
    );
}

#[test]
fn a_fan_without_any_air_gets_warm_slowly() {
    let mut fan = Fan::new(fan_size(300.0), 20.0);
    fan.set_speed(1.0);
    let mut last = 20.0;
    for _ in 0..120 {
        let now = fan.step(0.0, 20.0);
        assert!(now > last && now < 25.0, "{now} °C after {last} °C");
        last = now;
    }
}
