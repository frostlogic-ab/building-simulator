//! Voltage, current and power, and the parts of the electrical network.

mod common;
#[path = "common/hand_calculations.rs"]
mod hand_calculations;
#[path = "common/switchboards.rs"]
mod switchboards;

use std::path::Path;
use std::time::Duration;

use bsim_core::clock::{Clock, Moment, STEP, Simulated};
use bsim_core::equipment::library;
use bsim_core::model::file::load;
use bsim_core::physics::balance::{Balanced, HeatReport, Side};
use bsim_core::physics::electric_network::{
    Branch, Breaker, BreakerState, Cable, Curve, ElectricNetwork, Flow, LOWEST_VOLTAGE, Lighting,
    Load, LoadAt, Meter, Motor, MotorSize, Part, PartId, Phase, Sockets, Wiring,
};
use bsim_core::physics::media::Air;
use bsim_core::physics::room::{Gains, Inputs, Outdoor, Room};
use bsim_core::random::Random;
use chrono::NaiveDate;
use common::{assert_balance, assert_balance_within};
use num_complex::Complex64;
use switchboards::{
    BOARDS, branch, breaker, cable, cable_id, end, id, load_id, part_id, supply, switchboards,
};

/// Power in must be power used and lost within this share: 0.1%.
const POWER_TOLERANCE: f64 = 1e-3;

#[track_caller]
fn assert_near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected} ± {tolerance}"
    );
}

#[track_caller]
fn solve(network: &mut ElectricNetwork) {
    let outcome = network.step();
    assert!(outcome.is_solved(), "{outcome:?}");
}

fn sockets(power: f64, power_factor: f64) -> Load {
    let mut sockets = Sockets::new(power_factor);
    sockets.set_power(power);
    Load::Sockets(sockets)
}

fn motor(load: f64) -> Load {
    let mut motor = Motor::new(MotorSize {
        power: 4000.0,
        efficiency: 0.88,
        power_factor: 0.85,
    });
    motor.set_running(true);
    motor.set_load(load);
    Load::Motor(motor)
}

fn load_at(name: &str, wiring: Wiring, load: Load) -> LoadAt {
    LoadAt {
        id: part_id(name, "load"),
        at: end("loads", "in"),
        wiring,
        load,
    }
}

const WAY: &str = "way";

/// One part between the supply and all loads.
fn behind(part: Part, loads: Vec<LoadAt>) -> ElectricNetwork {
    let way = branch(
        cable_id(WAY),
        end("supply", "out"),
        end("loads", "in"),
        part,
    );
    ElectricNetwork::new(supply(), vec![way], loads).expect("a tree")
}

fn flow(network: &ElectricNetwork, id: &PartId) -> Flow {
    network.flow(id).expect("the part exists")
}

fn breaker_in<'a>(network: &'a mut ElectricNetwork, id: &PartId) -> &'a mut Breaker {
    match network.part_mut(id) {
        Some(Part::Breaker(it)) => it,
        other => panic!("{id:?} is {other:?}"),
    }
}

#[test]
fn a_cable_that_is_drawn_towards_the_supply_has_power_the_other_way() {
    let load = || load_at("sockets", Wiring::Three, sockets(3000.0, 1.0));
    let (outside, inside) = (|| end("supply", "out"), || end("loads", "in"));
    for (from, to, sign) in [(outside(), inside(), 1.0), (inside(), outside(), -1.0)] {
        let way = branch(cable_id(WAY), from, to, cable(20.0, 2.5, "room"));
        let network = ElectricNetwork::new(supply(), vec![way], vec![load()]);
        let mut network = network.expect("a tree");
        solve(&mut network);
        let flows: Vec<_> = network.flows().collect();
        let [(id, passing)] = flows[..] else {
            panic!("{flows:?}");
        };
        let entering = flow(&network, id);
        assert!(entering.power > 3000.0);
        assert_eq!(passing.power, sign * entering.power);
        assert_eq!(passing.currents, entering.currents);
    }
}

/// A breaker with sockets on L1 that take `times` its rated current.
fn overloaded(rating: f64, curve: Curve, times: f64) -> ElectricNetwork {
    let load = sockets(times * rating * 230.0, 1.0);
    behind(
        breaker(rating, curve),
        vec![load_at("sockets", Wiring::Single(Phase::L1), load)],
    )
}

/// The time in s until the breaker trips, if it does within `most`.
fn time_to_trip(network: &mut ElectricNetwork, most: f64) -> Option<f64> {
    let mut time = 0.0;
    while time < most {
        solve(network);
        time += STEP.as_secs_f64();
        if breaker_in(network, &cable_id(WAY)).state() == BreakerState::Tripped {
            return Some(time);
        }
    }
    None
}

// Power and heat.

#[test]
fn power_in_is_what_the_loads_use_and_the_cables_lose() {
    let mut network = switchboards();
    solve(&mut network);
    let circuits = (0..BOARDS).flat_map(|board| (0..20).map(move |it| (board, it)));
    let used: f64 = circuits
        .map(|(board, circuit)| flow(&network, &load_id(board, circuit)).power)
        .sum();
    let rooms = (0..BOARDS).map(|it| network.heat_to(&id(&format!("room-{it}"))));
    let lost: f64 = rooms.sum();
    let supplied = network.supplied().power;
    assert!(used > 200_000.0, "{used}");
    assert!(lost > 0.01 * used, "{lost}");
    assert_near(used + lost, supplied, POWER_TOLERANCE * supplied);
}

/// A room, with a network whose cable runs through it.
struct HeatedByCable {
    network: ElectricNetwork,
    room: Room,
    /// Whether the room gets the heat.
    is_warmed: bool,
}

impl Simulated for HeatedByCable {
    type Command = ();

    fn apply(&mut self, _: Moment, _: u64, (): ()) {}

    fn step(&mut self, _: Moment, _: &mut Random) {
        solve(&mut self.network);
        let heat = self.network.heat_to(&id("room-1"));
        self.room.step(&Inputs {
            outdoor: Outdoor { temperature: 20.0 },
            supply: Air::default(),
            gains: Gains {
                cables: if self.is_warmed { heat } else { 0.0 },
                ..Gains::default()
            },
        });
    }
}

impl Balanced for HeatedByCable {
    fn heat_reports(&self) -> Vec<HeatReport> {
        let used = flow(&self.network, &part_id("motor", "load")).power;
        // The motor drives something outside the building.
        let motor = HeatReport::new("motor", 0.0)
            .heat_in(Side::Part, used)
            .heat_out(Side::Outside, used);
        vec![
            self.network.heat_report("electricity"),
            self.room.heat_report(),
            motor,
        ]
    }
}

fn heated_by_cable(is_warmed: bool) -> Clock<HeatedByCable> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    let building = load(&folder, &library()).expect("one-room should be valid");
    let simulated = HeatedByCable {
        network: behind(
            cable(80.0, 1.5, "room-1"),
            vec![load_at("motor", Wiring::Three, motor(1.0))],
        ),
        room: Room::new(&building, &building.rooms()[0], 20.0),
        is_warmed,
    };
    let day = NaiveDate::from_ymd_opt(2026, 1, 12).expect("a date");
    Clock::new(simulated, day.and_hms_opt(0, 0, 0).expect("a time"), 1)
}

#[test]
fn the_losses_of_a_cable_warm_its_room() {
    let hours = Duration::from_secs(6 * 3600);
    let mut clock = heated_by_cable(true);
    assert_balance_within(&mut clock, hours, POWER_TOLERANCE);
    let warm = clock.simulated().room.air_temperature();
    assert!(warm > 20.2, "{warm}");
}

#[test]
#[should_panic(expected = "the heat does not add up")]
fn losses_that_do_not_reach_the_room_are_noticed() {
    let hour = Duration::from_secs(3600);
    assert_balance(&mut heated_by_cable(false), hour);
}

#[test]
fn a_cable_outside_the_rooms_warms_none() {
    let load = load_at("motor", Wiring::Three, motor(1.0));
    let mut network = behind(Part::Cable(Cable::new(80.0, 1.5)), vec![load]);
    solve(&mut network);
    let losses = network.losses(&cable_id(WAY)).expect("the cable");
    assert!(losses > 100.0, "{losses}");
    assert_near(network.heat_to(&id("room-1")), 0.0, 0.0);
    let report = network.heat_report("electricity");
    let used = flow(&network, &part_id("motor", "load")).power;
    assert_near(report.from_outside(), used, 1e-3);
}

// Voltage and current.

#[test]
fn it_agrees_with_the_hand_calculations() {
    let results = hand_calculations::results();
    assert!(results.len() > 10);
    for it in results {
        let (case, value, unit) = (it.case, it.value, it.unit);
        let (engine, by_hand) = (it.engine, it.by_hand);
        assert!(
            it.passes(),
            "{case}, {value}: {engine} {unit}, by hand {by_hand} {unit}"
        );
    }
}

#[test]
fn an_uneven_load_gives_each_phase_its_own_current() {
    // Without a cable: 2300 W at 230 V is 10 A.
    let powers = [2300.0, 1150.0, 460.0];
    let loads = |powers: [f64; 3]| -> Vec<_> {
        let phases = [Phase::L1, Phase::L2, Phase::L3].into_iter().zip(powers);
        let loads = phases.map(|(phase, power)| {
            load_at(
                &format!("load-{}", phase as u8),
                Wiring::Single(phase),
                sockets(power, 1.0),
            )
        });
        loads.collect()
    };
    let mut network = behind(Part::Meter(Meter::new()), loads(powers));
    solve(&mut network);
    let without = flow(&network, &cable_id(WAY));
    for (current, expected) in without.currents.into_iter().zip([10.0, 5.0, 2.0]) {
        assert_near(current, expected, 1e-6);
    }
    // √(a² + b² + c² − ab − bc − ca) = √(100 + 25 + 4 − 50 − 10 − 20) = 7 A.
    assert_near(without.neutral_current, 7.0, 1e-6);
    assert_near(without.power, 3910.0, 1e-3);
    assert_near(without.power_factor(), 1.0, 1e-9);

    // With 50 m of 1.5 mm²: 0.75 Ω and 4 mΩ in each conductor.
    let mut network = behind(cable(50.0, 1.5, "room-1"), loads(powers));
    solve(&mut network);
    let with = flow(&network, &cable_id(WAY));
    let (currents, voltages) = hand_calculations::uneven_by_hand(
        powers.map(|it| Complex64::new(it, 0.0)),
        Complex64::new(0.75, 0.004),
    );
    for phase in 0..3 {
        assert_near(with.currents[phase], currents[phase], 1e-4);
    }
    assert_near(with.neutral_current, currents[3], 1e-4);
    let drops = network.voltage_drop(&cable_id(WAY)).expect("the cable");
    for phase in 0..3 {
        assert_near(drops[phase], 230.0 - voltages[phase], 1e-4);
    }
    // The current in the neutral lifts the phase with the smallest load.
    assert!(drops[0] > 10.0 && drops[2] < 0.0, "{drops:?}");
}

#[test]
fn a_motor_is_even_and_has_no_current_in_the_neutral() {
    // Sockets on L1 make the voltages uneven.
    let sockets = load_at("sockets", Wiring::Single(Phase::L1), sockets(3000.0, 1.0));
    let motor = load_at("motor", Wiring::Three, motor(1.0));
    let mut network = behind(cable(50.0, 4.0, "room-1"), vec![sockets, motor]);
    solve(&mut network);
    let motor = flow(&network, &part_id("motor", "load"));
    assert_near(motor.neutral_current, 0.0, 1e-9);
    assert_near(motor.power, 4000.0 / 0.88, 0.01);
    assert_near(motor.power_factor(), 0.85, 1e-6);
}

#[test]
fn a_motor_has_a_lower_power_factor_at_a_small_load() {
    let at = |load: f64| {
        let load = load_at("motor", Wiring::Three, motor(load));
        let mut network = behind(Part::Meter(Meter::new()), vec![load]);
        solve(&mut network);
        flow(&network, &part_id("motor", "load"))
    };
    let half = at(0.5);
    // 2000 W at the shaft, and 545 W · (0.5 + 0.5 / 4) lost.
    assert_near(half.power, 2340.9, 0.1);
    assert!((0.70..0.80).contains(&half.power_factor()), "{half:?}");
    let idle = at(0.0);
    assert_near(idle.power, 272.7, 0.1);
    assert!(idle.power_factor() < 0.2, "{idle:?}");
}

#[test]
fn what_is_off_takes_nothing() {
    let mut off = motor(1.0);
    if let Load::Motor(it) = &mut off {
        it.set_running(false);
    }
    let lighting = Load::Lighting(Lighting::new(500.0, 0.95));
    let loads = vec![
        load_at("motor", Wiring::Three, off),
        load_at("lighting", Wiring::Three, lighting),
    ];
    let mut network = behind(Part::Meter(Meter::new()), loads);
    solve(&mut network);
    assert_eq!(network.supplied().power, 0.0);
    if let Some(Load::Lighting(it)) = network.load_mut(&part_id("lighting", "load")) {
        it.set_level(0.6);
    }
    solve(&mut network);
    assert_near(network.supplied().power, 300.0, 1e-3);
}

#[test]
fn a_load_gives_up_its_power_when_the_voltage_is_too_low() {
    let load = || {
        vec![load_at(
            "sockets",
            Wiring::Single(Phase::L1),
            sockets(1000.0, 1.0),
        )]
    };
    let mut network = behind(Part::Meter(Meter::new()), load());
    let mut power_at = |voltage: f64| {
        network.set_supply_voltage(voltage);
        solve(&mut network);
        network.supplied().power
    };
    assert_near(power_at(200.0), 1000.0, 1e-3);
    assert_near(power_at(LOWEST_VOLTAGE), 1000.0, 1e-3);
    assert_near(power_at(LOWEST_VOLTAGE / 2.0), 250.0, 1e-3);
    assert_eq!(power_at(0.0), 0.0);
}

#[test]
fn there_is_a_solution_for_any_load() {
    // From a normal load to a cable that can never carry it.
    for power in [1e2, 1e3, 3e3, 1e4, 3e4, 1e5, 1e6] {
        for factor in [1.0, 0.5] {
            let all = [Phase::L1, Phase::L2, Phase::L3].map(|phase| {
                let share = [1.0, 0.7, 0.0][phase as usize];
                load_at(
                    &format!("load-{}", phase as u8),
                    Wiring::Single(phase),
                    sockets(share * power, factor),
                )
            });
            let mut loads = all.to_vec();
            loads.push(load_at("motor", Wiring::Three, motor(1.0)));
            let mut network = behind(cable(100.0, 1.5, "room-1"), loads);
            solve(&mut network);
            let supplied = network.supplied().power;
            let report = network.heat_report("electricity");
            assert_near(report.from_outside(), supplied, 1e-9 * supplied);
        }
    }
}

// Breakers.

#[test]
fn a_breaker_at_twice_its_rated_current_trips_within_the_time_of_its_curve() {
    for rating in [10.0, 16.0, 63.0] {
        for curve in [Curve::B, Curve::C, Curve::D] {
            let time = Breaker::new(rating, curve).trip_time(2.0 * rating);
            let time = time.expect("it trips");
            // Within the band of a real one: seconds to a few minutes.
            assert!((10.0..120.0).contains(&time), "{time}");
            let mut network = overloaded(rating, curve, 2.0);
            let tripped = time_to_trip(&mut network, 600.0).expect("it trips");
            assert_near(tripped, time, STEP.as_secs_f64());
            // The current is gone in the next step.
            assert!(flow(&network, &cable_id(WAY)).currents[0] > 1.0);
            solve(&mut network);
            let after = flow(&network, &cable_id(WAY));
            assert_eq!(after.currents, [0.0; 3]);
            assert_eq!(after.power, 0.0);
        }
    }
}

#[test]
fn a_breaker_at_its_rated_current_does_not_trip() {
    for times in [1.0, 1.13] {
        assert_eq!(Breaker::new(16.0, Curve::B).trip_time(16.0 * times), None);
        let mut network = overloaded(16.0, Curve::B, times);
        assert_eq!(time_to_trip(&mut network, 2.0 * 3600.0), None, "{times}");
    }
}

/// The limits for a breaker in IEC 60898-1.
#[test]
fn a_breaker_trips_within_the_band_of_the_standard() {
    let time = |curve, times| time_to_trip(&mut overloaded(16.0, curve, times), 3600.0);
    for curve in [Curve::B, Curve::C, Curve::D] {
        assert!(time(curve, 1.45).is_some_and(|it| it < 3600.0));
        let time = time(curve, 2.55).expect("it trips");
        assert!((1.0..60.0).contains(&time), "{time}");
    }
    let step = STEP.as_secs_f64();
    for (curve, not_yet, at_once) in [
        (Curve::B, 3.0, 5.0),
        (Curve::C, 5.0, 10.0),
        (Curve::D, 10.0, 20.0),
    ] {
        assert!(
            time(curve, not_yet).is_some_and(|it| it > step),
            "{curve:?}"
        );
        assert_eq!(time(curve, at_once), Some(step), "{curve:?}");
    }
}

#[test]
fn a_breaker_that_is_off_cuts_everything_behind_it() {
    let mut network = switchboards();
    solve(&mut network);
    let all = network.supplied().power;
    let of_board = flow(&network, &cable_id("cable-3")).power;

    breaker_in(&mut network, &part_id("main-board", "breaker-3")).switch_off();
    solve(&mut network);
    let load = flow(&network, &load_id(3, 0));
    assert_eq!(load, Flow::default());
    assert_eq!(network.voltages(&end("board-3", "bar")), Some([0.0; 3]));
    assert_eq!(network.losses(&cable_id("cable-3")), Some(0.0));
    assert!(flow(&network, &load_id(4, 0)).power > 0.0);
    assert_near(network.supplied().power, all - of_board, 1e-3);

    breaker_in(&mut network, &part_id("main-board", "breaker-3")).switch_on();
    solve(&mut network);
    assert_near(network.supplied().power, all, 1e-3);
}

#[test]
fn a_tripped_breaker_stays_off_until_a_hand_switches_it_on() {
    let mut network = overloaded(16.0, Curve::B, 2.0);
    let cold = time_to_trip(&mut network, 600.0).expect("it trips");
    let way = cable_id(WAY);
    for _ in 0..240 {
        solve(&mut network);
        assert_eq!(
            breaker_in(&mut network, &way).state(),
            BreakerState::Tripped
        );
    }
    // It is still warm after two minutes, so it trips sooner.
    breaker_in(&mut network, &way).switch_on();
    let warm = time_to_trip(&mut network, 600.0).expect("it trips again");
    assert!(warm < cold - 5.0, "{warm} s, and {cold} s from cold");

    // Switched off by hand, it is off and not tripped.
    breaker_in(&mut network, &way).switch_off();
    solve(&mut network);
    assert_eq!(breaker_in(&mut network, &way).state(), BreakerState::Off);
}

#[test]
fn one_phase_with_too_much_trips_all_three() {
    let loads = vec![
        load_at("one", Wiring::Single(Phase::L3), sockets(20_000.0, 1.0)),
        load_at("two", Wiring::Single(Phase::L1), sockets(100.0, 1.0)),
    ];
    let mut network = behind(breaker(16.0, Curve::B), loads);
    solve(&mut network);
    solve(&mut network);
    assert_eq!(flow(&network, &part_id("two", "load")).power, 0.0);
}

// The shape of the network.

#[test]
fn a_loop_is_refused() {
    let part = || cable(10.0, 2.5, "room-1");
    let branches = vec![
        branch(
            cable_id("a"),
            end("supply", "out"),
            end("one", "in"),
            part(),
        ),
        branch(cable_id("b"), end("one", "in"), end("two", "in"), part()),
        branch(
            cable_id("c"),
            end("two", "in"),
            end("supply", "out"),
            part(),
        ),
    ];
    let error = ElectricNetwork::new(supply(), branches, vec![]).expect_err("a loop");
    let text = error.to_string();
    assert!(text.contains("closes a loop"), "{text}");
}

#[test]
fn it_does_not_matter_which_end_of_a_cable_comes_first() {
    let network = |from, to| -> ElectricNetwork {
        let way = branch(cable_id(WAY), from, to, cable(30.0, 2.5, "room-1"));
        let load = load_at("motor", Wiring::Three, motor(1.0));
        let mut network = ElectricNetwork::new(supply(), vec![way], vec![load]).expect("a tree");
        solve(&mut network);
        network
    };
    let one = network(end("supply", "out"), end("loads", "in"));
    let other = network(end("loads", "in"), end("supply", "out"));
    let way = cable_id(WAY);
    assert_eq!(one.flow(&way), other.flow(&way));
    assert_eq!(one.voltage_drop(&way), other.voltage_drop(&way));
}

#[test]
fn what_is_not_connected_has_no_power() {
    let way = branch(
        cable_id(WAY),
        end("elsewhere", "out"),
        end("loads", "in"),
        cable(30.0, 2.5, "room-1"),
    );
    let load = load_at("motor", Wiring::Three, motor(1.0));
    let mut network = ElectricNetwork::new(supply(), vec![way], vec![load]).expect("a tree");
    solve(&mut network);
    assert_eq!(flow(&network, &part_id("motor", "load")), Flow::default());
    assert_eq!(network.voltages(&end("loads", "in")), None);
    assert_eq!(network.supplied().power, 0.0);
}

#[test]
fn a_changed_building_keeps_the_state_of_breakers_and_meters() {
    let parts = |meter: Meter, breaker: Breaker| -> Vec<Branch> {
        let bar = end("board", "bar");
        vec![
            branch(
                cable_id("meter"),
                end("supply", "out"),
                bar.clone(),
                Part::Meter(meter),
            ),
            branch(
                cable_id(WAY),
                bar,
                end("loads", "in"),
                Part::Breaker(breaker),
            ),
        ]
    };
    let load = || load_at("sockets", Wiring::Single(Phase::L1), sockets(7360.0, 1.0));
    let network = |rating| {
        let breaker = Breaker::new(rating, Curve::B);
        let parts = parts(Meter::new(), breaker);
        ElectricNetwork::new(supply(), parts, vec![load()]).expect("a tree")
    };
    let energy = |network: &ElectricNetwork| match network.part(&cable_id("meter")) {
        Some(Part::Meter(it)) => it.energy(),
        other => panic!("the meter is {other:?}"),
    };
    let mut old = network(16.0);
    let time = time_to_trip(&mut old, 600.0).expect("it trips");
    assert_near(energy(&old), 7.36 * time / 3600.0, 1e-6);

    let mut new = network(20.0);
    new.continue_from(&old);
    solve(&mut new);
    assert_eq!(energy(&new), energy(&old));
    let breaker = breaker_in(&mut new, &cable_id(WAY));
    assert_eq!(breaker.state(), BreakerState::Tripped);
    // Still as hot as when it tripped.
    breaker.switch_on();
    assert!(time_to_trip(&mut new, 600.0).is_some_and(|it| it < time));
}

#[test]
fn the_same_steps_give_the_same_numbers() {
    let run = || {
        let mut network = switchboards();
        for step in 0..200 {
            network.set_supply_voltage(220.0 + f64::from(step % 20));
            solve(&mut network);
        }
        network.supplied()
    };
    assert_eq!(run(), run());
}
