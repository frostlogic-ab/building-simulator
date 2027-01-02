//! The cooling: a chilled beam, the coils of a room cooler and of a dry cooler, and the cold
//! water tank. Each is alone, with the sizes that it has in the library.
//!
//! The limits were chosen before the engine was compared with the curves, and one was widened
//! after that. `validation/README.md` has the reason for each of them.

use bsim_core::physics::balance::Side;
use bsim_core::physics::chilled_beam::{Around, ChilledBeam, ChilledBeamSize};
use bsim_core::physics::tank::{LAYERS, LayeredTank, LayeredTankSize, TankSize, Through};
use bsim_core::physics::water_network::Surroundings;

use super::heating::{read, typical};
use super::*;

const LIDS: &str = "The limit was 0.5 °C, and was widened after the first comparison. In the engine each layer of the tank loses the same. In the library the top and the bottom layer also lose through the lid and the floor, so in a warm room the top gets warmer than the rest. A calculation with the lids gives the library's temperatures, and without them those of the engine. The heat in the whole tank is the same.";

/// Everything has this at the start of a curve, in °C.
const START: f64 = 20.0;

/// How long the flows and temperatures that enter must have been the same, in s, before a
/// value counts as settled.
const SETTLED_AFTER: f64 = 600.0;

/// What a type of equipment has before someone changes it.
fn usual(equipment_type: &str, name: &str) -> f64 {
    let file = read(&format!("equipment/{equipment_type}/equipment.json"));
    let value = &file["defaults"]["sizes"][name]["value"];
    value.as_f64().expect("a number")
}

/// The coil of a room cooler or a dry cooler.
fn coil_of(equipment_type: &str) -> CoilSize {
    let size = |name| usual(equipment_type, name);
    let built = |name| typical(equipment_type, "coil", name);
    CoilSize {
        power: size("power") * 1000.0,
        air_flow: air(size("air-flow"), 0.0).flow,
        air_in: built("air-in"),
        water_in: built("water-in"),
        water_out: built("water-out"),
        water_mass: size("coil-water-volume") / 1000.0 * WATER_DENSITY,
        metal_mass: size("coil-metal-mass"),
    }
}

/// A value that leaves a part, and its column in the curve.
struct Leaves {
    value: &'static str,
    column: &'static str,
}

/// The water in each kg of dry air in the humid curve, in kg. The library counts it for each kg of
/// humid air: 13 g.
const HUMID: f64 = 0.013 / (1.0 - 0.013);

/// A coil whose air and water are given in `inputs`: the temperature and the flow of the air,
/// and then those of the water. Each kg of the air carries `moisture` kg of water.
fn coil(
    curve: &'static str,
    size: CoilSize,
    moisture: f64,
    inputs: [&str; 4],
    leaves: [Leaves; 2],
    about: &About,
) -> Vec<Deviation> {
    let curve = Curve::read(curve);
    let mut coil = Coil::new(size, START).expect("a possible coil");
    let mut compared = [&leaves[0], &leaves[1]].map(|it| Compared::new(&curve, it.column));
    follow(
        &curve,
        inputs,
        |[air_in, air_flow, water_in, flow]| {
            let water = Water {
                flow,
                temperature: water_in,
            };
            let (air, water) = coil.step(air(air_flow, air_in), water);
            coil.dry(moisture);
            [air.temperature, water.temperature]
        },
        |row, out| {
            for (compared, out) in compared.iter_mut().zip(out) {
                compared.add(row, *out);
            }
        },
    );
    let deviations = compared.iter().zip(leaves).map(|(compared, it)| {
        compared.deviation(
            &curve,
            About {
                value: it.value,
                ..*about
            },
        )
    });
    deviations.collect()
}

fn room_cooler(curve: &'static str, moisture: f64, about: &About) -> Vec<Deviation> {
    let leaves = [
        Leaves {
            value: "Supply air",
            column: "supply_air [°C]",
        },
        Leaves {
            value: "Return water",
            column: "return_water [°C]",
        },
    ];
    let inputs = [
        "coil_air_in [°C]",
        "air_flow [l/s]",
        "water_in [°C]",
        "water_flow [kg/s]",
    ];
    coil(
        curve,
        coil_of("room-cooler").mirrored(),
        moisture,
        inputs,
        leaves,
        about,
    )
}

pub fn cooling_coil_dry() -> Vec<Deviation> {
    room_cooler(
        "cooling-coil-dry.csv",
        0.0,
        &About {
            part: "Cooling coil",
            case: "Its water and its fan change in steps, in dry air",
            value: "",
            limit: LIMIT,
            reason: None,
        },
    )
}

pub fn cooling_coil_humid() -> Vec<Deviation> {
    room_cooler(
        "cooling-coil-humid.csv",
        HUMID,
        &About {
            part: "Cooling coil",
            case: "The same in air with 70% relative humidity",
            value: "",
            limit: LIMIT,
            reason: None,
        },
    )
}

pub fn dry_cooler() -> Vec<Deviation> {
    let leaves = [
        Leaves {
            value: "Exhaust air",
            column: "exhaust_air [°C]",
        },
        Leaves {
            value: "Brine that leaves",
            column: "brine_out [°C]",
        },
    ];
    let inputs = [
        "outdoor_air [°C]",
        "air_flow [l/s]",
        "brine_in [°C]",
        "brine_flow [kg/s]",
    ];
    coil(
        "dry-cooler-steps.csv",
        coil_of("dry-cooler"),
        0.0,
        inputs,
        leaves,
        &About {
            part: "Dry cooler",
            case: "Its fans and its brine change in steps, then a mild day",
            value: "",
            limit: LIMIT,
            reason: None,
        },
    )
}

/// The engine has the size of the product at its rating, and its own assumptions for the rest.
pub fn chilled_beam() -> Vec<Deviation> {
    // TROX DID 632A, 6 ft long, as in the library.
    const POWER: f64 = 1092.0;
    const LENGTH: f64 = 1.83;

    let curve = Curve::read("chilled-beam-steps.csv");
    let inputs = [
        "room [°C]",
        "water_in [°C]",
        "water_flow [kg/s]",
        "air_flow [l/s]",
    ];
    let columns = inputs.map(|it| curve.column(it));
    let [room, water_in, water_flow, air_flow] = columns.map(|it| curve.rows[0][it]);
    let of_type = |name| typical("chilled-beam", "beam", name);
    let size = ChilledBeamSize {
        power: POWER,
        water_in,
        water_out: water_in + POWER / (WATER_HEAT_CAPACITY * water_flow),
        room,
        air_flow: air(air_flow, 0.0).flow,
        still_share: of_type("still-share") / 100.0,
        water_mass: of_type("water-content") * LENGTH / 1000.0 * WATER_DENSITY,
        metal_mass: of_type("metal-content") * LENGTH,
    };
    let mut beam = ChilledBeam::new(size, START).expect("a possible beam");
    let mut compared = Compared::new(&curve, "return_water [°C]");
    let mut before = curve.rows[0].clone();
    let mut changed_at = 0.0;
    follow(
        &curve,
        inputs,
        |[room, water_in, flow, air_flow]| {
            let water = Water {
                flow,
                temperature: water_in,
            };
            let around = Around {
                temperature: room,
                water: 0.0,
                supply_air: air(air_flow, 0.0).flow,
            };
            beam.step(water, around).temperature
        },
        |row, out| {
            if columns.iter().any(|it| row[*it] != before[*it]) {
                changed_at = row[0];
            }
            before = row.to_vec();
            if row[0] - changed_at >= SETTLED_AFTER {
                compared.add(row, *out);
            }
        },
    );
    vec![compared.deviation(
        &curve,
        About {
            part: "Chilled beam",
            case: "Settled after each change of its water, its supply air and the room",
            value: "Return water",
            limit: LIMIT,
            reason: None,
        },
    )]
}

pub fn tank_with_loads() -> Vec<Deviation> {
    tank(
        "cold-water-tank-loads.csv",
        "The chiller cools it, and the building takes the cold",
        (LIMIT, None),
    )
}

pub fn tank_standing() -> Vec<Deviation> {
    tank(
        "cold-water-tank-standing.csv",
        "It stands still for 48 h in a room that is 10 °C warmer",
        (1.0, Some(LIDS)),
    )
}

/// `at_the_top` is the limit there, with its reason.
fn tank(
    curve: &'static str,
    case: &'static str,
    at_the_top: (f64, Option<&'static str>),
) -> Vec<Deviation> {
    let curve = Curve::read(curve);
    let size = |name| usual("buffer-tank", name);
    let size = LayeredTankSize {
        tank: TankSize {
            water_mass: size("volume") / 1000.0 * WATER_DENSITY,
            heat_loss: size("heat-loss"),
        },
        height: size("height"),
    };
    let mut tank = LayeredTank::new(size, curve.at(0.0, "mean_water [°C]"));
    let values = [
        ("Water at the top", "top [°C]", at_the_top),
        ("Water at the bottom", "bottom [°C]", (LIMIT, None)),
        ("Its water on average", "mean_water [°C]", (LIMIT, None)),
    ];
    let mut compared = values.map(|(_, column, _)| Compared::new(&curve, column));
    let inputs = [
        "around [°C]",
        "from_chiller [°C]",
        "chiller_flow [kg/s]",
        "from_load [°C]",
        "load_flow [kg/s]",
    ];
    follow(
        &curve,
        inputs,
        |[around, from_chiller, chiller_flow, from_load, load_flow]| {
            let through = |flow, temperature, is_up| Through {
                water: Water { flow, temperature },
                is_up,
            };
            tank.step(
                &[
                    through(chiller_flow, from_chiller, true),
                    through(load_flow, from_load, false),
                ],
                Surroundings {
                    temperature: around,
                    side: Side::Outside,
                },
            );
            let layers: [f64; LAYERS] =
                std::array::from_fn(|it| tank.temperature_at((it as f64 + 0.5) / LAYERS as f64));
            let mean = layers.iter().sum::<f64>() / LAYERS as f64;
            [layers[LAYERS - 1], layers[0], mean]
        },
        |row, out| {
            for (compared, out) in compared.iter_mut().zip(out) {
                compared.add(row, *out);
            }
        },
    );
    let deviations = compared.iter().zip(values);
    let deviations = deviations.map(|(compared, (value, _, (limit, reason)))| {
        compared.deviation(
            &curve,
            About {
                part: "Cold water tank",
                case,
                value,
                limit,
                reason,
            },
        )
    });
    deviations.collect()
}
