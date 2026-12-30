//! How far the engine is from the reference curves in `validation/reference/`.
//!
//! Each case gives the engine the inputs of its curve: the temperature outdoors,
//! the air flow, and where the wheel and the valves really are. The result is
//! `validation/deviations.md`, which `core/examples/deviations.rs` writes and
//! `core/tests/validation.rs` checks.

#[path = "cooling_deviations.rs"]
mod cooling;
#[path = "cooling_coverage.rs"]
pub mod coverage;
#[path = "hand_calculations.rs"]
mod hand_calculations;
#[path = "heating_deviations.rs"]
mod heating;
#[path = "refrigeration_deviations.rs"]
pub mod refrigeration;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{self, Library, library};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, file};
use bsim_core::physics::coil::{Coil, CoilSize};
use bsim_core::physics::heat_source::HeatSource;
use bsim_core::physics::media::{AIR_DENSITY, Air, WATER_DENSITY, WATER_HEAT_CAPACITY, Water};
use bsim_core::physics::room::{Gains, Inputs, Outdoor, Room};
use bsim_core::physics::valve::{ControlValve, FlowCoefficient};
use bsim_core::physics::wheel::{Wheel, WheelSize};
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use hand_calculations::HandCalculation;
use refrigeration::Refrigeration;
use serde_json::{Value as Json, json};

const HOUR: Duration = Duration::from_secs(3600);

/// The limit for every temperature, in °C. Spec, section 12: with the heating off,
/// the room follows the reference within 0.5 °C over 48 hours.
pub const LIMIT: f64 = 0.5;

/// How long the unit and the room heat before a case begins, so that the walls
/// have settled as in the reference.
const SETTLING: Duration = Duration::from_secs(5 * 24 * 3600);

/// One value of one case, compared with its curve.
#[derive(Clone, Debug)]
pub struct Deviation {
    pub part: &'static str,
    /// What happens in the case.
    pub case: &'static str,
    /// The file with the curve.
    pub curve: &'static str,
    pub value: &'static str,
    /// The largest difference in either direction, in °C.
    pub largest: f64,
    /// When that was, in s from the start of the curve.
    pub at: f64,
    /// The mean size of the difference over the time of the curve, in °C.
    pub average: f64,
    /// For the largest difference, in °C.
    pub limit: f64,
    /// Why the limit is not [`LIMIT`].
    pub reason: Option<&'static str>,
}

/// The reasons for wider limits. The first minutes after a stop differ by design.
const STORED_IN_WHEEL: &str = "In the engine the matrix of the wheel holds heat, as a real one does, and gives it away for some seconds after the wheel has slowed down. The wheel of the library holds none. Tried without that heat, the engine stays within 0.15 °C, as in the rows for each settled speed.";
const STORED_IN_UNIT: &str = "In the engine the matrix of the wheel and the metal of the supply fan hold heat, as real ones do. Those of the reference hold none. Tried without that heat, the air after the wheel stays within 0.2 °C and the supply air within 0.8 °C. The rest is because the curve has the position of the valve only once a minute: tried with a curve that has it every 10 s, both stay within 0.3 °C.";
const STORED_BEFORE_COIL: &str = "The coil gets the warmer air of the rows above. The curve also has the position of the valve only once a minute, although it moves all the time.";

impl Deviation {
    pub fn passes(&self) -> bool {
        self.largest < self.limit
    }
}

/// A row in the table of spec section 12: what the building does when something is
/// switched off.
#[derive(Clone, Debug)]
pub struct SwitchedOff {
    pub what: &'static str,
    /// The room after 6 h and 24 h, in °C.
    pub engine: [f64; 2],
    pub reference: Option<[f64; 2]>,
    /// The rough hand calculation of the spec.
    pub by_hand: &'static str,
    pub frost_protection_stopped_it: bool,
}

pub struct Results {
    pub deviations: Vec<Deviation>,
    pub switched_off: Vec<SwitchedOff>,
    pub by_hand: Vec<HandCalculation>,
    pub refrigeration: Refrigeration,
}

/// Runs every case. Each has a thread of its own.
pub fn results() -> Results {
    thread::scope(|scope| {
        let parts = [room_alone, wheel, coil].map(|case| scope.spawn(case));
        let units = UNIT_CASES.map(|case| scope.spawn(move || unit(&case)));
        let heating = [
            heating::radiator,
            heating::substation_load_step,
            heating::substation_pump_stop,
        ];
        let heating = heating.map(|case| scope.spawn(case));
        let floors = heating::FLOOR_CASES.map(|case| scope.spawn(move || heating::floor(&case)));
        let cooling = [
            cooling::chilled_beam,
            cooling::cooling_coil_dry,
            cooling::cooling_coil_humid,
            cooling::dry_cooler,
            cooling::tank_with_loads,
            cooling::tank_standing,
        ];
        let cooling = cooling.map(|case| scope.spawn(case));
        let rows = SWITCHES.map(|row| scope.spawn(move || switched_off(&row)));
        let by_hand = scope.spawn(hand_calculations::results);
        let refrigeration = scope.spawn(refrigeration::results);
        let deviations = parts.into_iter().chain(units).chain(heating).chain(floors);
        let deviations = deviations.chain(cooling);
        Results {
            deviations: deviations
                .flat_map(|it| it.join().expect("the case runs"))
                .collect(),
            switched_off: rows
                .into_iter()
                .map(|it| it.join().expect("the building runs"))
                .collect(),
            by_hand: by_hand.join().expect("the network runs"),
            refrigeration: refrigeration.join().expect("the machines run"),
        }
    })
}

/// What is wrong with the results, or with `published`, the text of
/// `validation/deviations.md`. Empty when all is well.
pub fn problems(results: &Results, published: &str) -> Vec<String> {
    let broken = results.deviations.iter().filter(|it| !it.passes());
    let mut problems: Vec<_> = broken
        .map(|it| {
            format!(
                "{}, {}, {}: {:.2} °C from the reference, and the limit is {} °C",
                it.part, it.case, it.value, it.largest, it.limit
            )
        })
        .collect();
    let broken = results.by_hand.iter().filter(|it| !it.passes());
    problems.extend(broken.map(|it| {
        format!(
            "{}, {}: {:.2} % from the hand calculation, and the limit is {} %",
            it.case,
            it.value,
            it.difference(),
            it.limit
        )
    }));
    problems.extend(results.refrigeration.problems());
    let expected = text(results);
    let published = published
        .split_once(ASHRAE_140)
        .map_or(published, |(before, _)| before);
    if published != expected {
        let mut lines = expected.lines().zip(published.lines());
        let line = lines.position(|(ours, theirs)| ours != theirs);
        let line = line.unwrap_or(expected.lines().count().min(published.lines().count()));
        let of = |text: &str| text.lines().nth(line).unwrap_or("nothing").to_owned();
        problems.push(format!(
            "validation/deviations.md is out of date from line {}. Run: cargo run --release -p bsim-core \
             --example deviations\n  it has:         {}\n  it should have: {}",
            line + 1,
            of(published),
            of(&expected)
        ));
    }
    problems
}

/// Where the next part of `validation/deviations.md` begins. It takes simulated years, so
/// `ashrae140.rs` writes and checks it apart from the rest, and so do those after it.
const ASHRAE_140: &str = "\n## Rooms with sun: ASHRAE 140\n";

/// The content of `validation/deviations.md`, without the part on ASHRAE 140.
pub fn text(results: &Results) -> String {
    let mut text = INTRODUCTION.to_owned();
    let mut reasons: Vec<&str> = Vec::new();
    let mut part = "";
    for it in &results.deviations {
        if it.part != part {
            part = it.part;
            write!(
                text,
                "\n### {part}\n\n\
                 | Case | Value | Largest | When | Average | Limit | Result |\n\
                 |---|---|---|---|---|---|---|\n"
            )
            .expect("a text takes everything");
        }
        let note = it.reason.map(|reason| {
            let known = reasons.iter().position(|it| *it == reason);
            let index = known.unwrap_or_else(|| {
                reasons.push(reason);
                reasons.len() - 1
            });
            format!(" ({})", index + 1)
        });
        writeln!(
            text,
            "| [{}](reference/{}) | {} | {:.2} °C | {} | {:.2} °C | {:.1} °C{} | {} |",
            it.case,
            it.curve,
            it.value,
            it.largest,
            duration(it.at),
            it.average,
            it.limit,
            note.unwrap_or_default(),
            if it.passes() { "Pass" } else { "**Fail**" }
        )
        .expect("a text takes everything");
    }
    text.push_str("\n### Why some limits are wider\n\n");
    for (index, reason) in reasons.iter().enumerate() {
        writeln!(text, "{}. {reason}", index + 1).expect("a text takes everything");
    }
    text.push_str(&results.refrigeration.text());
    text.push_str(&coverage::text(results));
    text.push_str(BY_HAND);
    for it in &results.by_hand {
        writeln!(
            text,
            "| {} | {} | {:.2} {unit} | {:.2} {unit} | {:.2} % | {:.1} % | {} |",
            it.case,
            it.value,
            it.engine,
            it.by_hand,
            it.difference(),
            it.limit,
            if it.passes() { "Pass" } else { "**Fail**" },
            unit = it.unit,
        )
        .expect("a text takes everything");
    }
    text.push_str(SWITCHED_OFF);
    for it in &results.switched_off {
        let both = |[first, second]: [f64; 2]| format!("{first:.1} °C | {second:.1} °C");
        writeln!(
            text,
            "| {} | {} | {} | {} | {} |",
            it.what,
            both(it.engine),
            it.reference.map_or_else(|| "– | –".to_owned(), both),
            it.by_hand,
            if it.frost_protection_stopped_it {
                "Yes"
            } else {
                "No"
            }
        )
        .expect("a text takes everything");
    }
    text
}

const INTRODUCTION: &str = "\
# Deviations from the reference

How far the engine is from the reference curves in [`reference/`](reference/), which are made with the Modelica Buildings Library. [README.md](README.md) describes the curves. The electrical network is compared with hand calculations instead, and the [refrigeration](#refrigeration-against-published-data) with published data of real machines.

Written by `cargo run --release -p bsim-core --example deviations`. Do not edit it by hand: `node scripts/check.mjs rust` fails when a number here is not what the engine gives, or when a limit is broken.

## Each part

- **Largest** is the largest difference in either direction, and **when** is its time in the curve. **Average** is the mean size of the difference over the time of the case.
- **The limit** is for the largest difference. It is 0.5 °C, which the spec asks of the room over 48 h with the heating off. A wider one has a number that leads to its reason.
- **The engine gets the inputs of the curve:** the temperature outdoors, the air flow, and where the wheel and the valves are.
- **It also gets what the reference has instead of the building:** no fan heat, no heat from the electronics of the equipment, no frost protection, pipes of 1 cm that hold next to no water and lose next to no heat, and valves of exactly the assumed pressures instead of the nearest common size.
- **The whole unit** is the complete simulation of `buildings/one-room` with its room, after five days of heating.
- **The whole floor** is the complete simulation of `buildings/two-rooms`, with its substation, radiators and rooms, after five days of heating. Its pipes are of 1 cm here too. The curve also decides where the pump and the valves are, so nothing corrects a room that drifts away.
- **The radiator alone** has 9% more metal, because the library counts 500 J/(kg·K) for it and the engine 460. Without that, its water is up to 1.0 °C ahead of the curve for some minutes while it warms up.
- **The parts of the cooling** are alone, with the sizes that they have in the library. The chilled beam has the size of a product instead, TROX DID 632A, and is compared ten minutes after each change. [What is checked of the cooling](#what-is-checked-of-the-cooling) lists what has no curve.
- **The limits for the heating and the cooling** were chosen before the first comparison: [README.md](README.md#the-limits) has them, and what the comparison changed.
";

const BY_HAND: &str = "
## Electrical network

Compared with hand calculations, which are in `core/tests/common/hand_calculations.rs` and use none of the code of the engine. The supply has 230 V between each phase and neutral. Copper has 0.0225 Ω·mm²/m and 0.08 mΩ/m, as in IEC 60364-5-52, annex G.

- **Sockets and motor:** with P and Q for one phase, and R and X for the way there and back, the voltage V at the load follows from V⁴ − (230² − 2(RP + XQ))·V² + (R² + X²)(P² + Q²) = 0. A motor has no current in the neutral, so there R and X are for one way.
- **Uneven load:** the current of each phase is worked out from its power and voltage, and the voltage from the currents in the phase and the neutral. That is repeated until nothing changes.
- **Breaker:** a strip of metal that warms with the square of the current trips it, after 100 s · ln(I² / (I² − 1.3²)) from cold, with I in times its rating. IEC 60898-1 only gives a band. **The curve itself is an assumption in that band.** The engine trips it at the end of a step, so the limit is one step of 0.5 s.
- **Meter:** the power of the first case, for one hour.

| Case | Value | Engine | By hand | Difference | Limit | Result |
|---|---|---|---|---|---|---|
";

const SWITCHED_OFF: &str = "
## When you switch things off

The room after 6 h and after 24 h, at −10 °C outdoors. This is `buildings/one-room` as it is, with fan heat, its own controller and frost protection, and without the BMS. The reference has no fan heat, about 0.5 °C in the supply air, so with the fans running and the heating closed the engine is warmer.

| You do | Engine, 6 h | Engine, 24 h | Reference, 6 h | Reference, 24 h | Hand calculation in the spec | Frost protection stopped the unit |
|---|---|---|---|---|---|---|
";

/// A time in s, as text.
fn duration(seconds: f64) -> String {
    if seconds < 600.0 {
        format!("{seconds:.0} s")
    } else if seconds < 7200.0 {
        format!("{:.1} min", seconds / 60.0)
    } else {
        format!("{:.1} h", seconds / 3600.0)
    }
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub fn published() -> PathBuf {
    repository().join("validation/deviations.md")
}

/// A curve from `validation/reference/`.
struct Curve {
    name: &'static str,
    columns: Vec<String>,
    rows: Vec<Vec<f64>>,
}

impl Curve {
    fn read(name: &'static str) -> Self {
        let path = repository().join("validation/reference").join(name);
        let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
        let mut lines = text.lines().filter(|it| !it.starts_with('#'));
        let columns = lines.next().expect("a header").split(',');
        let columns = columns.map(str::to_owned).collect();
        let numbers = |line: &str| {
            let numbers = line.split(',').map(|it| it.parse().expect("a number"));
            numbers.collect()
        };
        Self {
            name,
            columns,
            rows: lines.map(numbers).collect(),
        }
    }

    fn column(&self, name: &str) -> usize {
        let index = self.columns.iter().position(|it| it == name);
        index.unwrap_or_else(|| panic!("{} has no column {name}", self.name))
    }

    fn at(&self, time: f64, column: &str) -> f64 {
        let row = self.rows.iter().find(|it| it[0] == time);
        row.expect("the curve has this time")[self.column(column)]
    }
}

/// Collects the difference in one value.
struct Compared {
    column: usize,
    largest: f64,
    at: f64,
    /// °C·s.
    sum: f64,
    /// The first row, in s.
    first: Option<f64>,
    last: Option<(f64, f64)>,
}

impl Compared {
    fn new(curve: &Curve, column: &str) -> Self {
        Self {
            column: curve.column(column),
            largest: 0.0,
            at: 0.0,
            sum: 0.0,
            first: None,
            last: None,
        }
    }

    fn add(&mut self, row: &[f64], engine: f64) {
        let time = row[0];
        if self.first.is_none() {
            (self.first, self.at) = (Some(time), time);
        }
        let difference = (engine - row[self.column]).abs();
        // With a margin, so that rounding cannot choose between equal differences.
        if difference > self.largest + 1e-6 {
            (self.largest, self.at) = (difference, time);
        }
        if let Some((before, earlier)) = self.last {
            self.sum += (time - before) * f64::midpoint(difference, earlier);
        }
        self.last = Some((time, difference));
    }

    fn deviation(&self, curve: &Curve, about: About) -> Deviation {
        let About {
            part,
            case,
            value,
            limit,
            reason,
        } = about;
        let (Some(first), Some((last, _))) = (self.first, self.last) else {
            panic!("{case} has not been run");
        };
        Deviation {
            part,
            case,
            curve: curve.name,
            value,
            largest: self.largest,
            at: self.at,
            average: self.sum / (last - first),
            limit,
            reason,
        }
    }
}

/// What a deviation is about, and its limit.
struct About {
    part: &'static str,
    case: &'static str,
    value: &'static str,
    limit: f64,
    reason: Option<&'static str>,
}

fn steps_until(time: f64) -> u64 {
    (time / STEP.as_secs_f64()).round() as u64
}

fn air(litres_per_second: f64, temperature: f64) -> Air {
    Air {
        flow: litres_per_second / 1000.0 * AIR_DENSITY,
        temperature,
    }
}

/// Calls `step` with the inputs in `columns` for each step of the curve, and then
/// `compare` for each row. Between two rows the inputs follow a straight line.
fn follow<const N: usize, Out>(
    curve: &Curve,
    columns: [&str; N],
    mut step: impl FnMut([f64; N]) -> Out,
    mut compare: impl FnMut(&[f64], &Out),
) {
    let columns = columns.map(|it| curve.column(it));
    for pair in curve.rows.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        let steps = steps_until(to[0]) - steps_until(from[0]);
        let mut out = None;
        for number in 1..=steps {
            let share = number as f64 / steps as f64;
            out = Some(step(
                columns.map(|it| from[it] + (to[it] - from[it]) * share),
            ));
        }
        compare(to, &out.expect("two rows are at least one step apart"));
    }
}

/// What the valves, the coil and the pipes take in the reference at the water flow
/// that the coil is built for, in Pa (`validation/README.md`).
const CONTROL_VALVE_PRESSURE: f64 = 5000.0;
const SHUT_OFF_VALVE_PRESSURE: f64 = 500.0;
const COIL_AND_PIPES_PRESSURE: f64 = 5000.0;

// Single parts.

/// A size of the air handling unit in the building.
fn size(building: &Building, name: &str) -> f64 {
    let mut equipment = building.equipment().iter();
    let unit = equipment.find(|it| it.id.as_str() == "ahu-1");
    match unit.expect("the unit").sizes[name].value {
        Value::Number(number) => number,
        Value::Switch(_) => panic!("{name} is a switch"),
    }
}

/// The built-in types without the heat of their controllers. The reference has none.
fn without_electronics() -> Library {
    let mut types = library();
    for it in types.values_mut() {
        if let Some(power) = &mut Arc::make_mut(it).power {
            power.standby_w = 0.0;
        }
    }
    types
}

fn one_room() -> Building {
    let folder = repository().join("buildings/one-room");
    file::load(&folder, &library()).expect("one-room should be valid")
}

fn room_alone() -> Vec<Deviation> {
    let curve = Curve::read("room-no-air.csv");
    let building = one_room();
    let start = curve.at(0.0, "room_air [°C]");
    let mut room = Room::new(&building, &building.rooms()[0], start);
    let mut compared = Compared::new(&curve, "room_air [°C]");
    compared.add(&curve.rows[0], room.air_temperature());
    follow(
        &curve,
        ["outdoor_air [°C]"],
        |[outdoor]| {
            room.step(&Inputs {
                outdoor: Outdoor {
                    temperature: outdoor,
                },
                supply: Air::default(),
                gains: Gains::default(),
            });
            room.air_temperature()
        },
        |row, air| compared.add(row, *air),
    );
    vec![compared.deviation(
        &curve,
        About {
            part: "Room",
            case: "No air flow for 48 h",
            value: "Room air",
            limit: LIMIT,
            reason: None,
        },
    )]
}

fn wheel() -> Vec<Deviation> {
    let curve = Curve::read("wheel-stop.csv");
    let building = one_room();
    let size = WheelSize {
        efficiency: size(&building, "heat-recovery") / 100.0,
        air_flow: air(size(&building, "air-flow"), 0.0).flow,
    };
    let inputs = [
        "outdoor_air [°C]",
        "extract_air [°C]",
        "air_flow [l/s]",
        "wheel_speed [1]",
    ];
    let new = || Wheel::new(size, 20.0).expect("a possible wheel");
    let step = |wheel: &mut Wheel, [outdoor, extract, flow, speed]: [f64; 4]| {
        let (supply, exhaust) = wheel.step(speed, air(flow, outdoor), air(flow, extract));
        [supply.temperature, exhaust.temperature]
    };
    // The curve starts in steady state, and so does each speed below.
    let settled = |wheel: &mut Wheel, row: &[f64]| {
        let inputs = inputs.map(|it| row[curve.column(it)]);
        for _ in 0..steps_in(HOUR / 6) {
            step(wheel, inputs);
        }
        step(wheel, inputs)
    };
    let columns = ["after_wheel [°C]", "exhaust_air [°C]"];

    let mut at_speeds = columns.map(|it| Compared::new(&curve, it));
    let mut last = None;
    for row in &curve.rows {
        let speed = row[curve.column("wheel_speed [1]")];
        let out = match last {
            Some((same, out)) if same == speed => out,
            _ => settled(&mut new(), row),
        };
        last = Some((speed, out));
        for (compared, out) in at_speeds.iter_mut().zip(out) {
            compared.add(row, out);
        }
    }

    let mut wheel = new();
    let first = settled(&mut wheel, &curve.rows[0]);
    let mut in_time = columns.map(|it| Compared::new(&curve, it));
    for (compared, out) in in_time.iter_mut().zip(first) {
        compared.add(&curve.rows[0], out);
    }
    follow(
        &curve,
        inputs,
        |inputs| step(&mut wheel, inputs),
        |row, out| {
            for (compared, out) in in_time.iter_mut().zip(out) {
                compared.add(row, *out);
            }
        },
    );

    let about = |case, value, limit, reason| About {
        part: "Wheel",
        case,
        value,
        limit,
        reason,
    };
    let mut deviations = Vec::new();
    for (compared, case, limit, reason) in [
        (&at_speeds, "Settled at each speed", LIMIT, None),
        (
            &in_time,
            "Slows down to a stop in 60 s",
            8.0,
            Some(STORED_IN_WHEEL),
        ),
    ] {
        for (compared, value) in compared.iter().zip(["Air after the wheel", "Exhaust air"]) {
            deviations.push(compared.deviation(&curve, about(case, value, limit, reason)));
        }
    }
    deviations
}

/// The coil of the building.
fn coil_size(building: &Building) -> CoilSize {
    let size = |name| size(building, name);
    CoilSize {
        power: size("coil-power") * 1000.0,
        air_flow: air(size("air-flow"), 0.0).flow,
        air_in: size("coil-air-in"),
        water_in: size("coil-water-in"),
        water_out: size("coil-water-out"),
        water_mass: size("coil-water-volume") / 1000.0 * WATER_DENSITY,
        metal_mass: size("coil-metal-mass"),
    }
}

fn coil() -> Vec<Deviation> {
    let curve = Curve::read("valve-step.csv");
    let size = coil_size(&one_room());
    let mut coil = Coil::new(size, 20.0).expect("a possible coil");
    let through = |pressure| FlowCoefficient::at(size.water_flow(), pressure);
    let valve = ControlValve {
        open: through(CONTROL_VALVE_PRESSURE),
    };
    let shut_off = through(SHUT_OFF_VALVE_PRESSURE);
    let coil_and_pipes = through(COIL_AND_PIPES_PRESSURE);
    let pressure = CONTROL_VALVE_PRESSURE + SHUT_OFF_VALVE_PRESSURE + COIL_AND_PIPES_PRESSURE;
    let mut source = HeatSource::new(size.water_in, pressure);
    let mut compared = [
        Compared::new(&curve, "supply_air [°C]"),
        Compared::new(&curve, "return_water [°C]"),
    ];
    follow(
        &curve,
        ["coil_air_in [°C]", "air_flow [l/s]", "valve_position [1]"],
        |[air_in, air_flow, opening]| {
            let water = source.send(shut_off.then(valve.at(opening)).then(coil_and_pipes));
            let (air, water) = coil.step(air(air_flow, air_in), water);
            [air.temperature, water.temperature]
        },
        |row, out| {
            for (compared, out) in compared.iter_mut().zip(out) {
                compared.add(row, *out);
            }
        },
    );
    let about = |value| About {
        part: "Coil",
        case: "The valve opens, goes to half and closes",
        value,
        limit: LIMIT,
        reason: None,
    };
    let [supply, back] = compared;
    vec![
        supply.deviation(&curve, about("Supply air")),
        back.deviation(&curve, about("Return water")),
    ]
}

// The whole unit with the room.

/// The building at work, as `bsim-core` runs it.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn new(building: Building) -> Self {
        let clock = Simulation::start(building);
        clock.control().set_mode(Mode::Batch);
        Self { clock }
    }

    fn step(&self) -> u64 {
        self.clock.control().status().now.step()
    }

    fn run(&mut self, time: Duration) {
        self.clock.run_until(self.step() + steps_in(time));
    }

    fn send(&self, command: Command) {
        let text = format!("{command:?}");
        let answer = Box::new(move |outcome: Result<(), _>| {
            outcome.unwrap_or_else(|refused| panic!("{text}: {refused}"));
        });
        self.clock.control().send(Request::Change(command, answer));
    }

    fn set_hand(&self, motor: &str, share: f64) {
        self.send(Command::SetHand {
            point: point(&format!("ahu-1/{motor}")),
            value: Value::Number((100.0 * share).clamp(0.0, 100.0)),
        });
    }

    fn open_heating(&self, is_open: bool) {
        self.send(Command::ChangePhysically {
            point: point("shut-off-valve-1/open"),
            value: Value::Switch(is_open),
        });
    }

    fn switch_off(&self) {
        self.send(Command::Write {
            who: Sender::Bms,
            point: point("ahu-1/auto"),
            value: Value::Switch(false),
        });
    }

    fn true_value(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.true_value) {
            Some(Value::Number(number)) => number,
            other => panic!("{id} is {other:?}"),
        }
    }

    fn room(&self) -> f64 {
        self.true_value("room-unit-1/room-temperature")
    }

    fn is_frost_protected(&self) -> bool {
        let values = self
            .clock
            .simulated()
            .points()
            .values(&point("ahu-1/frost-alarm"));
        values.and_then(|it| it.measured) == Some(Value::Switch(true))
    }
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

/// In m.
const SHORTEST_PIPE: f64 = 0.01;

/// By how much the pressures are lower in [`without_fan_heat`].
const LESS_PRESSURE: f64 = 100.0;

/// `one-room` as the reference has it: without fan heat and frost protection, and
/// with the valves of its coil.
///
/// Its pipes lose no heat and hold no water, and their pressure is that of the coil
/// already. The shortest pipe that a building can have comes close to that.
///
/// Every pressure in the air, also that of the fans, is a hundredth of the real
/// one. The air then flows as before, and the fans give a hundredth of their heat.
/// Frost protection waits until 0 °C.
fn without_fan_heat() -> Building {
    let read = |path: &str| -> Json {
        let text = fs::read_to_string(repository().join(path)).expect("a file");
        serde_json::from_str(&text).expect("JSON")
    };
    let less = |value: &mut Json, by: f64| {
        *value = json!(value.as_f64().expect("a number") / by);
    };
    let list = |value: &mut Json| value.as_array_mut().expect("a list").clone();
    let temporary = tempfile::TempDir::new().expect("a temporary folder");
    let write = |folder: &Path, name: &str, json: &Json| {
        fs::create_dir_all(folder).expect("a folder");
        fs::write(folder.join(name), json.to_string()).expect("a file");
    };

    let mut unit = read("equipment/ahu/equipment.json");
    for index in 0..list(&mut unit["body"]).len() {
        let sizes = &mut unit["body"][index]["sizes"];
        for name in ["pressure-drop", "air-pressure-drop"] {
            if sizes[name]["value"].is_number() {
                less(&mut sizes[name]["value"], LESS_PRESSURE);
            }
        }
        // The pressure in a damper follows the square of the velocity.
        if sizes["velocity"]["value"].is_number() {
            less(&mut sizes["velocity"]["value"], LESS_PRESSURE.sqrt());
        }
        let sizes = sizes.as_object_mut().expect("sizes");
        sizes.retain(|_, it| !it.is_null());
    }
    for size in unit["sizes"].as_array_mut().expect("a list") {
        if let Some("supply-fan-pressure" | "extract-fan-pressure") = size["id"].as_str() {
            size["kind"]["number"]["min"] = json!(1);
        }
    }
    let functions = unit["controller"]["functions"].as_array_mut();
    for function in functions.expect("a list") {
        if function["type"] == "frost-protection" {
            function["values"]["trip-below"]["value"] = json!(0);
        }
    }
    let folder = temporary.path().join("ahu");
    write(&folder, "equipment.json", &unit);
    let (id, unit) = equipment::load(&folder).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let mut library = without_electronics();
    library.insert(id, unit);

    let folder = temporary.path().join("one-room");
    for name in ["building.json", "constructions.json", "rooms.json"] {
        write(&folder, name, &read(&format!("buildings/one-room/{name}")));
    }
    let coil = coil_size(&one_room());
    // The flow in m³/h at 1 bar.
    let kvs = |pressure: f64| {
        FlowCoefficient::at(coil.water_flow(), pressure).flow(100_000.0) * 3600.0 / WATER_DENSITY
    };
    let mut equipment = read("buildings/one-room/equipment.json");
    for it in equipment["equipment"].as_array_mut().expect("a list") {
        match it["type"].as_str() {
            Some("ahu") => {
                let sizes = &mut it["sizes"];
                for name in ["supply-fan-pressure", "extract-fan-pressure"] {
                    less(&mut sizes[name]["value"], LESS_PRESSURE);
                }
                sizes["heating-valve-kvs"]["value"] = json!(kvs(CONTROL_VALVE_PRESSURE));
            }
            Some("shut-off-valve") => {
                it["sizes"]["kvs"]["value"] = json!(kvs(SHUT_OFF_VALVE_PRESSURE));
            }
            _ => {}
        }
    }
    write(&folder, "equipment.json", &equipment);
    let mut connections = read("buildings/one-room/connections.json");
    for it in connections["connections"].as_array_mut().expect("a list") {
        if it["medium"] == "air" {
            // The velocity follows the square of the diameter.
            let wider = LESS_PRESSURE.powf(-0.25);
            less(&mut it["sizes"]["diameter"]["value"], wider);
        } else if it["medium"] == "water" {
            it["sizes"]["length"]["value"] = json!(SHORTEST_PIPE);
        }
    }
    write(&folder, "connections.json", &connections);
    file::load(&folder, &library).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

struct UnitCase {
    curve: &'static str,
    periods: &'static [Period],
}

/// A part of the time of a curve, with its own limits.
struct Period {
    case: &'static str,
    /// In s from the start of the curve.
    from: f64,
    until: f64,
    values: &'static [UnitValue],
}

struct UnitValue {
    name: &'static str,
    point: &'static str,
    column: &'static str,
    limit: f64,
    reason: Option<&'static str>,
}

const ROOM_AIR: UnitValue = UnitValue {
    name: "Room air",
    point: "room-unit-1/room-temperature",
    column: "room_air [°C]",
    limit: LIMIT,
    reason: None,
};
const AFTER_WHEEL: UnitValue = UnitValue {
    name: "Air after the wheel",
    point: "ahu-1/after-wheel",
    column: "after_wheel [°C]",
    ..ROOM_AIR
};
const SUPPLY_AIR: UnitValue = UnitValue {
    name: "Supply air",
    point: "ahu-1/supply-air",
    column: "supply_air [°C]",
    ..ROOM_AIR
};
const RETURN_WATER: UnitValue = UnitValue {
    name: "Return water",
    point: "ahu-1/coil-return-water",
    column: "return_water [°C]",
    ..ROOM_AIR
};

const ALL_VALUES: &[UnitValue] = &[ROOM_AIR, AFTER_WHEEL, SUPPLY_AIR, RETURN_WATER];

const UNIT_CASES: [UnitCase; 4] = [
    UnitCase {
        curve: "unit-steady-heating.csv",
        periods: &[Period {
            case: "Steady heating for 24 h",
            from: 0.0,
            until: f64::INFINITY,
            values: ALL_VALUES,
        }],
    },
    UnitCase {
        curve: "unit-heating-shut.csv",
        periods: &[Period {
            case: "The heating is shut for 48 h",
            from: 0.0,
            until: f64::INFINITY,
            values: ALL_VALUES,
        }],
    },
    UnitCase {
        curve: "unit-stopped.csv",
        periods: &[Period {
            case: "The unit is stopped for 48 h",
            from: 0.0,
            until: f64::INFINITY,
            values: &[ROOM_AIR],
        }],
    },
    UnitCase {
        curve: "unit-wheel-stop.csv",
        periods: &[
            Period {
                case: "The wheel stops, first 10 minutes",
                from: 0.0,
                until: 600.0,
                values: &[
                    ROOM_AIR,
                    UnitValue {
                        limit: 8.0,
                        reason: Some(STORED_IN_UNIT),
                        ..AFTER_WHEEL
                    },
                    UnitValue {
                        limit: 11.0,
                        reason: Some(STORED_IN_UNIT),
                        ..SUPPLY_AIR
                    },
                    UnitValue {
                        limit: 4.5,
                        reason: Some(STORED_BEFORE_COIL),
                        ..RETURN_WATER
                    },
                ],
            },
            Period {
                case: "The wheel stops, from 10 minutes to 6 h",
                from: 600.0,
                until: f64::INFINITY,
                values: ALL_VALUES,
            },
        ],
    },
];

/// The shut-off valve of the reference closes in this time. It lets nearly all of
/// the small flow of steady heating through until its last second. The one of the
/// engine is shut at once, so it is shut then.
const SHUT_OFF_TIME: Duration = Duration::from_secs(30);

/// The motors of the unit, and where the curve says that they are.
const MOTORS: [(&str, &str, f64); 4] = [
    ("supply-fan", "air_flow [l/s]", 150.0),
    ("extract-fan", "air_flow [l/s]", 150.0),
    ("wheel", "wheel_speed [1]", 1.0),
    ("heating-valve", "valve_position [1]", 1.0),
];

fn unit(case: &UnitCase) -> Vec<Deviation> {
    let curve = Curve::read(case.curve);
    let shut_off = curve.column("shut_off_valve_position [1]");
    let motors = MOTORS.map(|(motor, column, full)| (motor, curve.column(column), full));
    let mut run = Run::new(without_fan_heat());
    let set = |run: &Run, value: &dyn Fn(usize) -> f64| {
        for (motor, column, full) in motors {
            run.set_hand(motor, value(column) / full);
        }
    };
    run.set_hand("dampers", 1.0);
    let first = &curve.rows[0];
    set(&run, &|column| first[column]);
    run.run(SETTLING);
    let start = run.step();

    let mut compared = Vec::new();
    for period in case.periods {
        for value in period.values {
            compared.push((period, value, Compared::new(&curve, value.column)));
        }
    }
    let mut compare = |run: &Run, row: &[f64]| {
        for (period, value, compared) in &mut compared {
            if (period.from..=period.until).contains(&row[0]) {
                compared.add(row, run.true_value(value.point));
            }
        }
    };
    compare(&run, first);
    for pair in curve.rows.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        if from[shut_off] > 0.5 && to[shut_off] < 0.5 {
            run.run(SHUT_OFF_TIME);
            run.open_heating(false);
        }
        let is_close = to[0] - from[0] <= 60.0;
        if is_close && motors.iter().any(|(_, it, _)| from[*it] != to[*it]) {
            // Along a straight line, second by second.
            let seconds = (to[0] - from[0]) as u32;
            for second in 1..=seconds {
                let share = f64::from(second) / f64::from(seconds);
                set(&run, &|it| from[it] + (to[it] - from[it]) * share);
                run.run(Duration::from_secs(1));
            }
        } else {
            // Too far apart to tell the way. The motors travel as fast as in the
            // reference.
            set(&run, &|it| to[it]);
        }
        run.clock.run_until(start + steps_until(to[0]));
        compare(&run, to);
    }
    let deviations = compared.iter().map(|(period, value, compared)| {
        compared.deviation(
            &curve,
            About {
                part: "Whole unit",
                case: period.case,
                value: value.name,
                limit: value.limit,
                reason: value.reason,
            },
        )
    });
    deviations.collect()
}

// Switching things off.

struct Switch {
    what: &'static str,
    do_it: fn(&Run),
    curve: Option<&'static str>,
    by_hand: &'static str,
}

/// As in spec section 12.
const SWITCHES: [Switch; 4] = [
    Switch {
        what: "Nothing",
        do_it: |_| (),
        curve: Some("unit-steady-heating.csv"),
        by_hand: "21 °C, 21 °C",
    },
    Switch {
        what: "Close the heating, unit keeps running",
        do_it: |run| run.open_heating(false),
        curve: Some("unit-heating-shut.csv"),
        by_hand: "17 °C, 12 °C",
    },
    Switch {
        what: "Stop the whole unit",
        do_it: Run::switch_off,
        curve: Some("unit-stopped.csv"),
        by_hand: "19.5 °C, 17.5 °C",
    },
    Switch {
        what: "Close the heating and stop the wheel",
        do_it: |run| {
            run.open_heating(false);
            run.set_hand("wheel", 0.0);
        },
        curve: None,
        by_hand: "Frost protection stops the unit, then as above",
    },
];

/// Runs `buildings/one-room` as it is, with its fans and its own controller.
fn switched_off(switch: &Switch) -> SwitchedOff {
    let mut run = Run::new(one_room());
    run.run(SETTLING);
    (switch.do_it)(&run);
    run.run(6 * HOUR);
    let after_6_hours = run.room();
    run.run(18 * HOUR);
    let reference = switch.curve.map(|curve| {
        let curve = Curve::read(curve);
        [6.0, 24.0].map(|hour| curve.at(hour * 3600.0, "room_air [°C]"))
    });
    SwitchedOff {
        what: switch.what,
        engine: [after_6_hours, run.room()],
        reference,
        by_hand: switch.by_hand,
        frost_protection_stopped_it: run.is_frost_protected(),
    }
}
