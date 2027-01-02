//! The temperature of a room.

mod common;

use std::path::Path;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, Moment, Simulated, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::Building;
use bsim_core::model::file::load;
use bsim_core::physics::balance::{Balanced, HeatReport, Side};
use bsim_core::physics::media::Air;
use bsim_core::physics::radiator::HeatToRoom;
use bsim_core::physics::room::{Gains, Inputs, Material, Outdoor, Room};
use bsim_core::random::Random;
use common::{assert_balance, assert_balance_within};

const ONE_ROOM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room");
const NO_AIR_REFERENCE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../validation/reference/room-no-air.csv"
);
const HOUR: Duration = Duration::from_secs(3600);

const NO_RADIATORS: HeatToRoom = HeatToRoom {
    convective: 0.0,
    radiant: 0.0,
};

/// −10 °C outside, and nothing that heats or blows.
const COLD_AND_STILL: Inputs = Inputs {
    outdoor: Outdoor { temperature: -10.0 },
    supply: Air {
        flow: 0.0,
        temperature: 0.0,
    },
    gains: Gains {
        people: 0.0,
        lighting: 0.0,
        equipment: 0.0,
        heaters: 0.0,
        radiators: NO_RADIATORS,
        cables: 0.0,
        from_network: 0.0,
        sun: 0.0,
        goods: 0.0,
        doors: 0.0,
        entrances: 0.0,
    },
};

/// An office day: 150 l/s at 18 °C, 5 people, lights, computers and a heater.
const IN_USE: Inputs = Inputs {
    supply: Air {
        flow: 0.18,
        temperature: 18.0,
    },
    gains: Gains {
        people: 540.0,
        lighting: 600.0,
        equipment: 650.0,
        heaters: 500.0,
        radiators: NO_RADIATORS,
        cables: 0.0,
        from_network: 0.0,
        sun: 0.0,
        goods: 0.0,
        doors: 0.0,
        entrances: 0.0,
    },
    ..COLD_AND_STILL
};

/// The room of `buildings/one-room` with inputs set by the test.
struct Rig {
    room: Room,
    inputs: Inputs,
}

impl Rig {
    fn start(inputs: Inputs, temperature: f64) -> Clock<Self> {
        let building = building();
        let room = Room::new(&building, &building.rooms()[0], temperature);
        let clock = Clock::new(Self { room, inputs }, building.start(), 1);
        clock.control().set_mode(Mode::Batch);
        clock
    }
}

fn building() -> Building {
    load(Path::new(ONE_ROOM), &library()).expect("a valid building")
}

impl Simulated for Rig {
    type Command = Inputs;

    fn apply(&mut self, _: Moment, _: u64, inputs: Inputs) {
        self.inputs = inputs;
    }

    fn step(&mut self, _: Moment, _: &mut Random) {
        self.room.step(&self.inputs);
    }
}

impl Balanced for Rig {
    fn heat_reports(&self) -> Vec<HeatReport> {
        // Stands in for the air handling unit and the heater. It stores nothing.
        let supply = self.inputs.supply.heat();
        let extract = Air {
            temperature: self.room.air_temperature(),
            ..self.inputs.supply
        };
        let extract = extract.heat();
        let heaters = self.inputs.gains.heaters;
        let equipment = HeatReport::new("equipment", 0.0)
            .heat_in(Side::Outside, supply - extract + heaters)
            .heat_out(Side::Part, supply)
            .heat_in(Side::Part, extract)
            .heat_out(Side::Part, heaters);
        vec![self.room.heat_report(), equipment]
    }
}

fn run(clock: &mut Clock<Rig>, time: Duration) {
    clock.run_until(clock.control().status().now.step() + steps_in(time));
}

fn air(clock: &Clock<Rig>) -> f64 {
    clock.simulated().room.air_temperature()
}

/// Where the air of `buildings/one-room` settles, by hand from its measures.
///
/// In the end the floor, the ceiling and the inner walls take no more heat, and
/// what comes in goes out through the south side or with the air.
fn settled_by_hand(inputs: &Inputs) -> f64 {
    let radiant_gains = 0.5 * (inputs.gains.people + inputs.gains.lighting)
        + 0.3 * (inputs.gains.equipment + inputs.gains.heaters);
    let air_gains = 0.5 * (inputs.gains.people + inputs.gains.lighting)
        + 0.7 * (inputs.gains.equipment + inputs.gains.heaters);
    let airflow = inputs.supply.flow * 1006.0;
    let outdoor = inputs.outdoor.temperature;

    // Five windows of 2.2 m x 1.6 m, of which a quarter is frame.
    let windows = 5.0 * 2.2 * 1.6;
    // Each surface: area, emissivity, convection factor when it is warmer and
    // when it is colder than the air, and W/(m²·K) from it to the outdoor air.
    let surfaces = [
        // South wall: gypsum, insulation, concrete, and 0.04 m²·K/W outside.
        (
            12.5 * 3.0 - windows,
            0.9,
            [1.3, 1.3],
            1.0 / (0.013 / 0.16 + 0.15 / 0.03 + 0.12 / 1.4 + 0.04),
        ),
        // Glass: 0.56 W/(m²·K) from air to air (see its source in the building
        // file), without the 0.13 m²·K/W inside.
        (0.75 * windows, 0.84, [1.3, 1.3], 1.0 / (1.0 / 0.56 - 0.13)),
        // Frame: 1.4 W/(m²·K) from air to air.
        (0.25 * windows, 0.9, [1.3, 1.3], 1.0 / (1.0 / 1.4 - 0.13)),
        // Inner walls, floor and ceiling.
        ((12.5 + 2.0 * 8.0) * 3.0, 0.9, [1.3, 1.3], 0.0),
        (12.5 * 8.0, 0.9, [1.51, 0.76], 0.0),
        (12.5 * 8.0, 0.9, [0.76, 1.51], 0.0),
    ];

    // Begin with a guess. Work out each surface from the air and the radiation
    // around it, then the air and the radiation from the surfaces, and repeat.
    let (mut air, mut radiant) = (20.0_f64, 20.0_f64);
    let mut temperatures = [19.0_f64; 6];
    for _ in 0..20_000 {
        let mut to_air = (airflow, airflow * inputs.supply.temperature + air_gains);
        let mut to_radiant = (0.0, radiant_gains);
        for (temperature, surface) in temperatures.iter_mut().zip(surfaces) {
            let (area, emissivity, [warmer, colder], outwards) = surface;
            let difference = *temperature - air;
            let factor = if difference > 0.0 { warmer } else { colder };
            let convection = area * factor * difference.abs().max(0.1).powf(1.0 / 3.0);
            let kelvin = (*temperature + radiant) / 2.0 + 273.15;
            let radiation = area * emissivity * 4.0 * 5.67e-8 * kelvin.powi(3);
            *temperature = (convection * air + radiation * radiant + area * outwards * outdoor)
                / (convection + radiation + area * outwards);
            to_air.0 += convection;
            to_air.1 += convection * *temperature;
            to_radiant.0 += radiation;
            to_radiant.1 += radiation * *temperature;
        }
        air = to_air.1 / to_air.0;
        radiant = to_radiant.1 / to_radiant.0;
    }
    air
}

#[track_caller]
fn assert_it_settles_as_by_hand(inputs: Inputs) {
    let expected = settled_by_hand(&inputs);
    let mut clock = Rig::start(inputs, 21.0);
    run(&mut clock, 30 * 24 * HOUR);
    let settled = air(&clock);
    println!("settled at {settled:.3} °C, by hand {expected:.3} °C");
    assert!(
        (settled - expected).abs() < 0.05,
        "{settled} °C, but {expected} °C by hand"
    );
    run(&mut clock, 24 * HOUR);
    assert!((air(&clock) - settled).abs() < 0.005, "it has not settled");
}

#[test]
fn heated_by_air_it_settles_where_the_hand_calculation_says() {
    // 24 °C from the unit, as in the hand calculation of the spec.
    let supply = Air {
        flow: 0.18,
        temperature: 24.0,
    };
    assert_it_settles_as_by_hand(Inputs {
        supply,
        ..COLD_AND_STILL
    });
}

#[test]
fn in_use_it_settles_where_the_hand_calculation_says() {
    assert_it_settles_as_by_hand(IN_USE);
}

#[test]
fn without_air_flow_it_cools_as_in_the_spec_and_the_reference() {
    let mut clock = Rig::start(COLD_AND_STILL, 21.0);
    let reference = std::fs::read_to_string(NO_AIR_REFERENCE).expect("the reference curve");
    let mut rows = reference.lines().filter(|it| !it.starts_with('#'));
    let header = rows.next().expect("a header");
    assert!(header.starts_with("time [s],outdoor_air [°C],room_air [°C],"));

    let mut worst = (0.0, 0.0);
    let mut last = 0.0;
    for row in rows {
        let values = row.split(',').map(|it| it.parse::<f64>());
        let values: Vec<_> = values.collect::<Result<_, _>>().expect("numbers");
        let (time, expected) = (values[0], values[2]);
        clock.run_until((time * 2.0) as u64);
        let temperature = air(&clock);
        let deviation = temperature - expected;
        if deviation.abs() > f64::abs(worst.0) {
            worst = (deviation, time / 3600.0);
        }
        // The rough table in section 12 of the spec.
        for (hour, rough) in [(6.0, 19.5), (24.0, 17.5)] {
            if time == hour * 3600.0 {
                println!("{temperature:.2} °C after {hour} h, reference {expected:.2} °C");
                assert!((temperature - rough).abs() < 1.0, "{temperature} °C");
            }
        }
        last = time;
    }
    assert_eq!(last, 48.0 * 3600.0, "the reference goes on for 48 h");
    println!(
        "furthest from it: {:+.2} °C after {:.1} h",
        worst.0, worst.1
    );
    assert!(worst.0.abs() < 0.5, "{worst:?}");
}

#[test]
fn heat_adds_up_over_two_days() {
    assert_balance_within(&mut Rig::start(IN_USE, 21.0), 48 * HOUR, 0.001);
    assert_balance_within(&mut Rig::start(COLD_AND_STILL, 21.0), 48 * HOUR, 0.001);
}

#[test]
fn heat_adds_up_when_the_inputs_change() {
    let mut clock = Rig::start(IN_USE, 21.0);
    run(&mut clock, HOUR);
    clock.control().send(COLD_AND_STILL);
    assert_balance(&mut clock, HOUR);
}

#[test]
fn at_one_temperature_everywhere_nothing_happens() {
    let inputs = Inputs {
        outdoor: Outdoor { temperature: 21.0 },
        ..COLD_AND_STILL
    };
    let mut clock = Rig::start(inputs, 21.0);
    run(&mut clock, 24 * HOUR);
    let room = &clock.simulated().room;
    assert!((room.air_temperature() - 21.0).abs() < 1e-6);
    assert!((room.radiant_temperature() - 21.0).abs() < 1e-6);
}

#[test]
fn the_air_answers_fast_and_the_walls_slowly() {
    let mut clock = Rig::start(COLD_AND_STILL, 21.0);
    let heater = Inputs {
        gains: Gains {
            heaters: 2000.0,
            ..Gains::default()
        },
        ..COLD_AND_STILL
    };
    clock.control().send(heater);
    run(&mut clock, HOUR / 6);
    let room = &clock.simulated().room;
    let warmer = room.air_temperature() - 21.0;
    assert!((1.0..3.5).contains(&warmer), "{warmer} °C");
    let floor = room.surfaces().find(|it| it.side == "floor");
    let floor = floor.expect("a floor").temperature - 21.0;
    assert!(floor < warmer / 2.0, "{floor} °C");
}

#[test]
fn every_side_has_a_surface_and_the_glass_is_the_coldest_but_the_frame() {
    let mut clock = Rig::start(COLD_AND_STILL, 21.0);
    run(&mut clock, 6 * HOUR);
    let room = &clock.simulated().room;
    let mut surfaces: Vec<_> = room.surfaces().collect();
    let sides: Vec<_> = surfaces.iter().map(|it| (it.side, it.material)).collect();
    let expected = [
        ("floor", Material::Wall),
        ("ceiling", Material::Wall),
        ("north", Material::Wall),
        ("east", Material::Wall),
        ("south", Material::Wall),
        ("south", Material::Glass),
        ("south", Material::Frame),
        ("west", Material::Wall),
    ];
    assert_eq!(sides, expected);

    surfaces.sort_by(|a, b| a.temperature.total_cmp(&b.temperature));
    let coldest: Vec<_> = surfaces.iter().take(3).map(|it| it.material).collect();
    assert_eq!(coldest, [Material::Frame, Material::Glass, Material::Wall]);
    assert_eq!(surfaces[2].side, "south");
    assert!(surfaces[2].temperature < room.air_temperature());
}
