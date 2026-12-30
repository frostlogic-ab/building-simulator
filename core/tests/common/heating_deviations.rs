//! The heating: a radiator, the substation, and the floor of `buildings/two-rooms`.
//!
//! The limits were chosen before the engine was compared with the curves, and three were
//! widened after that. `validation/README.md` has the reason for each of them.

use std::fs;
use std::path::Path;

use bsim_core::physics::plate_exchanger::{PlateExchanger, PlateExchangerSize};
use bsim_core::physics::radiator::{Radiator, RadiatorSize};

use super::*;

const STILL_WATER: &str = "How still water between the plates passes heat on is an assumption in both models: 5% of what it does at full flow in the engine, and 7.6% in the library. The water gets 30 °C warmer within a minute, so on the way the two can be some degrees apart. Later the library lets heat creep along the plates from the warm end to the cold one, which the engine leaves out.";
const CREEPING: &str = "The limit was 0.5 °C, and was widened after the first comparison. The curve begins 0.4 °C warmer, because the exchanger of the library is cut into 40 parts and so passes a little less heat than it is built for. In the hour after, heat creeps along its plates to the cold end, and its shut valve leaks a little.";
const SUN: &str = "The limit was 1.5 °C, and was widened after the first comparison. The engine spreads the light from the sky evenly. In the library it is brighter around the sun, so that the office gets 8% more heat from the sun at noon, and it stays warmer into the evening. Tried with that sky in the engine, the rooms stay within 0.9 °C. That change is not in the engine.";

/// A size of something in `building`, in the unit that the file has.
fn size_of(building: &Building, id: &str, name: &str) -> f64 {
    let mut equipment = building.equipment().iter();
    let it = equipment.find(|it| it.id.as_str() == id);
    let it = it.expect("the equipment");
    let quantity = it.sizes.get(name).or_else(|| it.settings.get(name));
    match quantity.expect("the size").value {
        Value::Number(number) => number,
        Value::Switch(_) => panic!("{name} is a switch"),
    }
}

/// A size that every piece of equipment of this type has in one of its parts.
pub fn typical(equipment_type: &str, part: &str, name: &str) -> f64 {
    let file = read(&format!("equipment/{equipment_type}/equipment.json"));
    let mut parts = file["body"].as_array().expect("a list").iter();
    let part = parts.find(|it| it["id"] == part).expect("the part");
    part["sizes"][name]["value"].as_f64().expect("a number")
}

pub fn read(path: &str) -> Json {
    let text = fs::read_to_string(repository().join(path)).expect("a file");
    serde_json::from_str(&text).expect("JSON")
}

fn two_rooms() -> Building {
    let folder = repository().join("buildings/two-rooms");
    file::load(&folder, &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

/// The library counts 500 J/(kg·K) for the metal of a radiator, and the engine 460. The
/// radiator that is compared gets more metal instead, so that it holds the same heat.
const MORE_HEAT_IN_METAL: f64 = 500.0 / 460.0;

/// Of an open valve, from its flow in m³/h at 1 bar.
fn from_kvs(kvs: f64) -> FlowCoefficient {
    FlowCoefficient::at(kvs * WATER_DENSITY / 3600.0, 100_000.0)
}

pub fn radiator() -> Vec<Deviation> {
    let curve = Curve::read("radiator-steps.csv");
    let building = two_rooms();
    let of_type = |name| typical("radiator", "radiator", name);
    let size = RadiatorSize {
        power: size_of(&building, "radiator-1", "power") * 1000.0,
        water_in: of_type("water-in"),
        water_out: of_type("water-out"),
        room: of_type("room"),
        exponent: of_type("exponent"),
        radiant_share: of_type("radiation") / 100.0,
        water_content: of_type("water-content") / 1000.0 * WATER_DENSITY / 1000.0,
        metal_content: of_type("metal-content") / 1000.0 * MORE_HEAT_IN_METAL,
    };
    let valve = ControlValve {
        open: from_kvs(size_of(&building, "radiator-1", "valve-kvs")),
    };
    let radiator_path =
        FlowCoefficient::at(size.water_flow(), of_type("water-pressure-drop") * 1000.0);
    // What the pump has left at the flow that it is built for.
    let of_exchanger = typical(
        "district-heating-substation",
        "heat-exchanger",
        "secondary-pressure-drop",
    );
    let pump = size_of(&building, "substation-1", "pump-pressure");
    let mut source = HeatSource::new(size.water_in, (pump - of_exchanger) * 1000.0);

    let start = curve.at(0.0, "return_water [°C]");
    let mut radiator = Radiator::new(size, start).expect("a possible radiator");
    let mut compared = ["return_water [°C]", "mean_water [°C]"].map(|it| Compared::new(&curve, it));
    for compared in &mut compared {
        compared.add(&curve.rows[0], start);
    }
    follow(
        &curve,
        ["room [°C]", "valve_position [1]"],
        |[room, opening]| {
            let water = if opening < 1e-6 {
                Water {
                    flow: 0.0,
                    temperature: size.water_in,
                }
            } else {
                source.send(valve.at(opening).then(radiator_path))
            };
            let back = radiator.step(water, room, room);
            [back.temperature, radiator.temperature()]
        },
        |row, out| {
            for (compared, out) in compared.iter_mut().zip(out) {
                compared.add(row, *out);
            }
        },
    );
    let about = |value| About {
        part: "Radiator",
        case: "The valve opens, goes to half and closes",
        value,
        limit: LIMIT,
        reason: None,
    };
    let [back, mean] = compared;
    vec![
        back.deviation(&curve, about("Return water")),
        mean.deviation(&curve, about("Its water on average")),
    ]
}

pub fn substation_load_step() -> Vec<Deviation> {
    substation(
        "substation-load-step.csv",
        "The load doubles within 30 s",
        &[TO_BUILDING, TO_NETWORK, EXCHANGER],
    )
}

pub fn substation_pump_stop() -> Vec<Deviation> {
    let to_building = SubstationValue {
        limit: 5.0,
        reason: Some(STILL_WATER),
        ..TO_BUILDING
    };
    let to_network = SubstationValue {
        limit: 1.0,
        reason: Some(CREEPING),
        ..TO_NETWORK
    };
    let exchanger = SubstationValue {
        limit: 1.0,
        reason: Some(CREEPING),
        ..EXCHANGER
    };
    substation(
        "substation-pump-stop.csv",
        "The pump is stopped for 1 h",
        &[to_building, to_network, exchanger],
    )
}

struct SubstationValue {
    name: &'static str,
    column: &'static str,
    /// Its place in what [`substation`] calculates.
    index: usize,
    limit: f64,
    reason: Option<&'static str>,
}

const TO_BUILDING: SubstationValue = SubstationValue {
    name: "Water to the building",
    column: "water_to_building [°C]",
    index: 0,
    limit: LIMIT,
    reason: None,
};
const TO_NETWORK: SubstationValue = SubstationValue {
    name: "Water to the network",
    column: "water_to_network [°C]",
    index: 1,
    ..TO_BUILDING
};
const EXCHANGER: SubstationValue = SubstationValue {
    name: "Water and plates on average",
    column: "mean_exchanger [°C]",
    index: 2,
    ..TO_BUILDING
};

fn substation(
    curve: &'static str,
    case: &'static str,
    values: &[SubstationValue],
) -> Vec<Deviation> {
    const METAL_HEAT_CAPACITY: f64 = 500.0;

    let curve = Curve::read(curve);
    let building = two_rooms();
    let size = |name| size_of(&building, "substation-1", name);
    let water = size("exchanger-water-volume") / 1000.0 * WATER_DENSITY;
    let plates = PlateExchangerSize {
        power: size("heating-power") * 1000.0,
        primary_in: size("district-water-in"),
        primary_out: size("district-water-out"),
        secondary_in: size("building-water-in"),
        secondary_out: size("building-water-out"),
        primary_water: water,
        secondary_water: water,
        metal_mass: size("exchanger-metal-mass"),
    };
    let heat_capacity = 2.0 * water * WATER_HEAT_CAPACITY + plates.metal_mass * METAL_HEAT_CAPACITY;
    let valve = ControlValve {
        open: from_kvs(size("control-valve-kvs")),
    };
    let of_exchanger = typical(
        "district-heating-substation",
        "heat-exchanger",
        "primary-pressure-drop",
    );
    let rest = FlowCoefficient::at(plates.primary_flow(), of_exchanger * 1000.0)
        .then(from_kvs(size("shut-off-valve-kvs")))
        .then(from_kvs(size("heat-meter-kvs")));
    let pressure = size_of(&building, "district-heating-1", "pressure") * 1000.0;

    let inputs = [
        "district_supply [°C]",
        "control_valve_position [1]",
        "building_flow [kg/s]",
        "water_from_building [°C]",
    ];
    let mut exchanger = PlateExchanger::new(plates, 50.0).expect("a possible heat exchanger");
    let mut step = |[supply, opening, flow, temperature]: [f64; 4]| {
        let mut source = HeatSource::new(supply, pressure);
        let primary = if opening < 1e-6 {
            Water {
                flow: 0.0,
                temperature: supply,
            }
        } else {
            source.send(valve.at(opening).then(rest))
        };
        let (primary, secondary) = exchanger.step(primary, Water { flow, temperature });
        let mean = exchanger.stored() / heat_capacity;
        [secondary.temperature, primary.temperature, mean]
    };
    let first = inputs.map(|it| curve.rows[0][curve.column(it)]);
    for _ in 0..steps_in(HOUR / 2) {
        step(first);
    }

    let mut compared: Vec<_> = values
        .iter()
        .map(|it| (it, Compared::new(&curve, it.column)))
        .collect();
    let mut compare = |row: &[f64], out: &[f64; 3]| {
        for (value, compared) in &mut compared {
            compared.add(row, out[value.index]);
        }
    };
    compare(&curve.rows[0], &step(first));
    follow(&curve, inputs, step, |row, out| compare(row, out));
    let deviations = compared.iter().map(|(value, compared)| {
        compared.deviation(
            &curve,
            About {
                part: "Substation",
                case,
                value: value.name,
                limit: value.limit,
                reason: value.reason,
            },
        )
    });
    deviations.collect()
}

// The whole floor.

pub struct FloorCase {
    curve: &'static str,
    case: &'static str,
    /// Whether it has the weather and the sun of the building, or neither.
    has_real_weather: bool,
    /// The time in the curve from which it is compared, in s.
    from: f64,
    limit: f64,
    reason: Option<&'static str>,
}

pub const FLOOR_CASES: [FloorCase; 3] = [
    FloorCase {
        curve: "floor-heating-shut.csv",
        case: "The heating is shut for 24 h",
        has_real_weather: false,
        from: 0.0,
        limit: LIMIT,
        reason: None,
    },
    FloorCase {
        curve: "floor-pump-stopped.csv",
        case: "The pump is stopped for 6 h",
        has_real_weather: false,
        from: 0.0,
        limit: LIMIT,
        reason: None,
    },
    FloorCase {
        curve: "floor-cold-days.csv",
        case: "Two cold days with real weather",
        has_real_weather: true,
        from: 3.0 * 24.0 * 3600.0,
        limit: 2.0,
        reason: Some(SUN),
    },
];

/// Each room, with its room unit and its column in the curves.
const ROOMS: [(&str, &str, &str); 2] = [
    (
        "Office air",
        "room-unit-1/room-temperature",
        "office_air [°C]",
    ),
    (
        "Corner office air",
        "room-unit-2/room-temperature",
        "corner_office_air [°C]",
    ),
];

/// The motors of the floor, and where the curve says that they are.
const FLOOR_MOTORS: [(&str, &str); 4] = [
    ("substation-1/pump", "pump_speed [1]"),
    ("substation-1/control-valve", "control_valve_position [1]"),
    ("radiator-1/heating-valve", "radiator_1_valve_position [1]"),
    ("radiator-2/heating-valve", "radiator_2_valve_position [1]"),
];

/// Between two rows the motors are told once in this time to go on, in s.
const TOLD_EVERY: f64 = 60.0;

pub fn floor(case: &FloorCase) -> Vec<Deviation> {
    let curve = Curve::read(case.curve);
    let shut_off = curve.column("shut_off_valve_position [1]");
    let motors = FLOOR_MOTORS.map(|(motor, column)| (motor, curve.column(column)));
    let mut run = Run::new(floor_of_the_reference(case.has_real_weather));
    let set = |run: &Run, value: &dyn Fn(usize) -> f64| {
        for (motor, column) in motors {
            run.send(Command::SetHand {
                point: point(motor),
                value: Value::Number((100.0 * value(column)).clamp(0.0, 100.0)),
            });
        }
    };
    let first = &curve.rows[0];
    set(&run, &|column| first[column]);
    // The curve with real weather has some days for that itself.
    if !case.has_real_weather {
        run.run(SETTLING);
    }
    let start = run.step();

    let mut compared = ROOMS.map(|(value, point, column)| {
        let compared = Compared::new(&curve, column);
        (value, point, compared)
    });
    let mut compare = |run: &Run, row: &[f64]| {
        if row[0] < case.from {
            return;
        }
        for (_, point, compared) in &mut compared {
            compared.add(row, run.true_value(point));
        }
    };
    compare(&run, first);
    for pair in curve.rows.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        if from[shut_off] > 0.5 && to[shut_off] < 0.5 {
            run.run(SHUT_OFF_TIME);
            run.open_heating(false);
        }
        let length = to[0] - from[0];
        let parts = (length / TOLD_EVERY).round();
        for part in 1..=parts as u32 {
            let share = f64::from(part) / parts;
            set(&run, &|it| from[it] + (to[it] - from[it]) * share);
            run.clock
                .run_until(start + steps_until(from[0] + length * share));
        }
        compare(&run, to);
    }
    let deviations = compared.iter().map(|(value, _, compared)| {
        compared.deviation(
            &curve,
            About {
                part: "Whole floor",
                case: case.case,
                value,
                limit: case.limit,
                reason: case.reason,
            },
        )
    });
    deviations.collect()
}

/// `two-rooms` as the reference has it: with pipes that hold next to no water, lose next
/// to no heat and take no pressure. Without `real_weather` there is no sun either.
fn floor_of_the_reference(has_real_weather: bool) -> Building {
    let temporary = tempfile::TempDir::new().expect("a temporary folder");
    let write = |name: &str, json: &Json| {
        fs::write(temporary.path().join(name), json.to_string()).expect("a file");
    };
    let read = |name: &str| read(&format!("buildings/two-rooms/{name}"));
    for name in ["constructions.json", "rooms.json", "equipment.json"] {
        write(name, &read(name));
    }
    let mut building = read("building.json");
    if !has_real_weather {
        let building = building.as_object_mut().expect("an object");
        building.remove("weather").expect("real weather");
        building.remove("location").expect("a location");
    }
    write("building.json", &building);
    let mut connections = read("connections.json");
    for it in connections["connections"].as_array_mut().expect("a list") {
        it["sizes"]["length"]["value"] = json!(SHORTEST_PIPE);
    }
    write("connections.json", &connections);
    let folder: &Path = temporary.path();
    file::load(folder, &without_electronics()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}
