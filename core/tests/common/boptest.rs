//! A whole building with district heating, radiators and an air handling unit, compared
//! with a building of BOPTEST. `validation/boptest/README.md` says what it is, where the
//! limits come from and how the two buildings differ.
//!
//! The building runs as in the program. The test only stands in for what the case gives:
//! the weather and the people, and what a building management system writes. That is the
//! setpoint of the room, the temperature of the heating water and the speed of the fans.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{self, library};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::physics::media::WATER_HEAT_CAPACITY;
use bsim_core::physics::network::BranchId;
use bsim_core::physics::weather::{WeatherYear, add_year};
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use serde_json::{Value as Json, json};

const HOUR: f64 = 3600.0;
const DAY: f64 = 24.0 * HOUR;
/// Between the rows of a curve.
const ROW: f64 = 900.0;
/// How often the building is looked at, and how often the BMS decides.
const LOOK: Duration = Duration::from_secs(10);
const LOOKS_IN_ROW: usize = 90;
const LOOKS_IN_DECISION: usize = 6;
/// The building runs this long before it is compared, as in the case.
const WARM_UP_DAYS: f64 = 7.0;

/// The case counts its days from a Monday.
const YEAR: i32 = 2018;

/// For each person of the case. It lets one give off 64.6 l of CO₂ an hour, and the engine
/// 20 l. With 3.23 there would be more people than the building can have, so the setpoint
/// makes up for the rest.
const PEOPLE: f64 = 2.8;
/// ppm. Of the case: 970, and 421 outdoors. That is 549 ppm more than outdoors with 3.23
/// for each person, and as much air gives 476 ppm more with 2.8.
const CO2_SETPOINT: f64 = 420.0 + 549.0 * PEOPLE / 3.23;
/// % for each ppm. Of the case: 0.5.
const CO2_GAIN: f64 = 0.5 * 3.23 / PEOPLE;
/// s.
const CO2_INTEGRAL_TIME: f64 = 600.0;
/// %.
const LOWEST_SPEED: f64 = 30.0;

/// Two weeks of the case, after one week of warm-up.
#[derive(Clone, Copy, Debug)]
pub struct Period {
    pub name: &'static str,
    curve: &'static str,
}

pub const PERIODS: [Period; 2] = [
    Period {
        name: "Typical heating days",
        curve: "typical-heat-days.csv",
    },
    Period {
        name: "Peak heating days",
        curve: "peak-heat-days.csv",
    },
];

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../validation/boptest")
}

/// What BOPTEST wrote.
struct Curve {
    columns: Vec<String>,
    rows: Vec<Vec<f64>>,
}

impl Curve {
    fn read(name: &str) -> Self {
        let text = fs::read_to_string(folder().join("reference").join(name)).expect("a curve");
        let mut lines = text.lines().filter(|it| !it.starts_with('#'));
        let columns = lines.next().expect("the names of the columns").split(',');
        let numbers = |line: &str| {
            let fields = line.split(',');
            fields.map(|it| it.parse().expect("a number")).collect()
        };
        Self {
            columns: columns.map(str::to_owned).collect(),
            rows: lines.map(numbers).collect(),
        }
    }

    /// Every row of the column with this name, without its unit.
    fn column(&self, name: &str) -> Vec<f64> {
        let has_name = |it: &String| it.split(" [").next() == Some(name);
        let index = self.columns.iter().position(has_name);
        let index = index.unwrap_or_else(|| panic!("there is no column {name}"));
        self.rows.iter().map(|it| it[index]).collect()
    }
}

/// The weather of both curves in one year. Every other hour is the same, and never used.
fn weather() -> WeatherYear {
    const UNUSED: [f64; 4] = [0.0, 50.0, 0.0, 0.0];
    let mut hours = vec![UNUSED; 365 * 24];
    for period in PERIODS {
        let curve = Curve::read(period.curve);
        let columns = ["outdoor_air", "humidity", "direct_sun", "diffuse_sun"];
        let columns = columns.map(|it| curve.column(it));
        for (row, time) in curve.column("time").iter().enumerate() {
            if time % HOUR == 0.0 {
                hours[(time / HOUR) as usize] = columns.each_ref().map(|it| it[row]);
            }
        }
    }
    let mut text = "# place: Copenhagen\n# latitude: 55.4\n# longitude: 12.67\n# source: BOPTEST\n\
        # licence: see validation/boptest/README.md\n# credit: BOPTEST\n\
        time,temperature_c,humidity_percent,wind_speed_m_s,global_sun_w_m2,direct_sun_w_m2,diffuse_sun_w_m2\n"
        .to_owned();
    for (hour, [temperature, humidity, direct, diffuse]) in hours.iter().enumerate() {
        let time = (start_of_year() + TimeDelta::hours(hour as i64)).format("%Y-%m-%dT%H:%M");
        // Nothing here uses the wind or the sum of the sun.
        writeln!(
            text,
            "{time},{temperature},{humidity},0,0,{direct},{diffuse}"
        )
        .expect("a text takes everything");
    }
    WeatherYear::read(&text).expect("a year of weather")
}

fn start_of_year() -> NaiveDateTime {
    let day = NaiveDate::from_ymd_opt(YEAR, 1, 1).expect("a day");
    day.and_hms_opt(0, 0, 0).expect("midnight")
}

/// The building of the case at the start of `curve`. Its unit and its radiator are those of
/// the program, for a building of this size.
fn building(curve: &Curve) -> Building {
    let read = |path: PathBuf| -> Json {
        let text = fs::read_to_string(path).expect("a file");
        serde_json::from_str(&text).expect("JSON")
    };
    let temporary = tempfile::TempDir::new().expect("a temporary folder");
    let write = |folder: &Path, name: &str, json: &Json| {
        fs::create_dir_all(folder).expect("a folder");
        fs::write(folder.join(name), json.to_string()).expect("a file");
    };
    let mut types = library();
    let mut add = |folder: &Path| {
        let (id, own) = equipment::load(folder).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        types.insert(id, own);
    };
    add(&folder().join("equipment/leaks"));
    let changes = read(folder().join("equipment/changes.json"));
    for (name, changes) in changes["types"].as_object().expect("types") {
        let path = format!("../equipment/{name}/equipment.json");
        let mut own = read(Path::new(env!("CARGO_MANIFEST_DIR")).join(path));
        for (place, value) in changes.as_object().expect("changes") {
            let old = find(&mut own, place);
            *old = value.clone();
        }
        let folder = temporary.path().join(name);
        write(&folder, "equipment.json", &own);
        add(&folder);
    }

    let from = folder().join("building");
    let mut main = read(from.join("building.json"));
    let start = start_of_year() + TimeDelta::seconds(curve.rows[0][0] as i64);
    main["start"] = json!(start);
    main["weather"]["from"] = json!(start.date());
    let folder = temporary.path().join("building");
    write(&folder, "building.json", &main);
    for name in [
        "rooms.json",
        "constructions.json",
        "equipment.json",
        "connections.json",
    ] {
        write(&folder, name, &read(from.join(name)));
    }
    file::load(&folder, &types).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

/// The value at a place such as `body/coil/sizes/power`. In a list, the name is an id.
fn find<'a>(json: &'a mut Json, place: &str) -> &'a mut Json {
    place.split('/').fold(json, |json, name| {
        let found = match json {
            Json::Array(list) => list.iter_mut().find(|it| it["id"] == name),
            other => other.get_mut(name),
        };
        found.unwrap_or_else(|| panic!("there is no {name} in {place}"))
    })
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

/// The building at work.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    fn send(&self, command: Command) {
        let text = format!("{command:?}");
        let answer = Box::new(move |outcome: Result<(), _>| {
            outcome.unwrap_or_else(|refused| panic!("{text}: {refused}"));
        });
        self.clock.control().send(Request::Change(command, answer));
    }

    fn write(&self, id: &str, value: f64) {
        self.send(Command::Write {
            who: Sender::Bms,
            point: point(id),
            value: Value::Number(value),
        });
    }

    fn measured(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        number(id, values.and_then(|it| it.measured))
    }

    fn true_value(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        number(id, values.and_then(|it| it.true_value))
    }

    /// The heat that the water gave off on its way through a part, in W.
    fn heat_from_water(&self, [equipment, part, path]: [&str; 3]) -> f64 {
        let inside = BranchId::Inside {
            equipment: id(equipment),
            part: id(part),
            path: id(path),
        };
        let mut passing = self.clock.simulated().water_passing();
        let (_, it) = passing.find(|(id, _)| **id == inside).expect("a part");
        it.flow * WATER_HEAT_CAPACITY * (it.start - it.end)
    }

    fn look(&self) -> Row {
        let room = self.clock.simulated().rooms().next().expect("a room");
        [
            room.temperature,
            self.heat_from_water(["substation-1", "heat-exchanger", "primary"]),
            self.heat_from_water(["radiator-1", "radiator", "water"]),
            self.heat_from_water(["ahu-1", "coil", "water"]),
            self.true_value("ahu-1/supply-fan-power") + self.true_value("ahu-1/extract-fan-power"),
        ]
    }
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn number(id: &str, value: Option<Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number,
        other => panic!("{id} is {other:?}"),
    }
}

/// What is compared: the temperature of the room in °C, and then heat and electricity in W.
type Row = [f64; 5];

/// The names in the reference, in the order of a [`Row`].
const COLUMNS: [&str; 5] = [
    "room_air",
    "district_heat",
    "radiator_heat",
    "coil_heat",
    "fan_power",
];
const AIR: usize = 0;
const DISTRICT: usize = 1;
const RADIATORS: usize = 2;
const COIL: usize = 3;
const FANS: usize = 4;

/// The building management system of the case.
struct Bms {
    /// In %.
    integral: f64,
}

impl Bms {
    fn decide(&mut self, run: &Run) {
        let seconds = LOOK.as_secs_f64() * LOOKS_IN_DECISION as f64;
        let part = CO2_GAIN * (run.measured("room-unit-1/co2") - CO2_SETPOINT);
        self.integral += part * seconds / CO2_INTEGRAL_TIME;
        // It must not run away while the speed is at an end.
        self.integral = self.integral.clamp(LOWEST_SPEED - part, 100.0 - part);
        let speed = (part + self.integral).clamp(LOWEST_SPEED, 100.0);
        run.write("ahu-1/fan-speed-setpoint", speed);
        // 55 °C at −20 °C outdoors, and 35 °C at 10 °C.
        let outdoors = run.clock.simulated().outdoors().now().temperature;
        let share = ((10.0 - outdoors) / 30.0).clamp(0.0, 1.0);
        run.write("substation-1/supply-setpoint", 35.0 + 20.0 * share);
    }
}

/// Runs the building along a curve for so many days, with a row for each of its rows after
/// the first. The room is as it is at the time of the row, and the others are the mean since
/// the row before it, as in the curve.
fn run(curve: &Curve, days: f64) -> Vec<Row> {
    static WEATHER: Once = Once::new();
    WEATHER.call_once(|| add_year(id("copenhagen-boptest"), weather()));

    let mut run = Run {
        clock: Simulation::start(building(curve)),
    };
    run.clock.control().set_mode(Mode::Batch);
    let (people, setpoint) = (curve.column("people"), curve.column("room_setpoint"));
    let mut bms = Bms {
        integral: LOWEST_SPEED,
    };
    let mut step = 0;
    let rows = (days * DAY / ROW) as usize;
    let rows = (0..rows).map(|row| {
        run.send(Command::ChangePhysically {
            point: point("building/people"),
            value: Value::Number((people[row] * PEOPLE).round()),
        });
        run.write("room-unit-1/setpoint", setpoint[row]);
        let mut mean = Row::default();
        for look in 0..LOOKS_IN_ROW {
            // There is nothing to decide on before the sensors have measured.
            if look % LOOKS_IN_DECISION == 0 && step > 0 {
                bms.decide(&run);
            }
            step += steps_in(LOOK);
            run.clock.run_until(step);
            let now = run.look();
            for (mean, now) in mean.iter_mut().zip(now) {
                *mean += now / LOOKS_IN_ROW as f64;
            }
            mean[AIR] = now[AIR];
        }
        mean
    });
    rows.collect()
}

/// The same rows of the reference.
fn reference(curve: &Curve) -> Vec<Row> {
    let columns = COLUMNS.map(|it| curve.column(it));
    let rows = 1..curve.rows.len();
    rows.map(|row| columns.each_ref().map(|it| it[row]))
        .collect()
}

/// How far the room is from the reference in the first hours, at most, in °C.
#[allow(dead_code)] // Only the test uses it, and not the example.
pub fn first_hours(period: Period, hours: f64) -> f64 {
    let curve = Curve::read(period.curve);
    let rows = run(&curve, hours * HOUR / DAY);
    let both = rows.iter().zip(reference(&curve));
    both.map(|(engine, reference)| (engine[AIR] - reference[AIR]).abs())
        .fold(0.0, f64::max)
}

/// What one value is compared by.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Measure {
    AverageDifference,
    LargestDifference,
    Energy,
    HourlyDifference,
    HighestHour,
}
use Measure::{AverageDifference, Energy, HighestHour, HourlyDifference, LargestDifference};

/// The limits of `validation/boptest/README.md`, which were written before the first
/// comparison: in °C for the room, and in % for the rest.
const LIMITS: [(usize, Measure, f64); 8] = [
    (AIR, AverageDifference, 0.5),
    (AIR, LargestDifference, 2.0),
    (DISTRICT, Energy, 10.0),
    (DISTRICT, HourlyDifference, 20.0),
    (DISTRICT, HighestHour, 15.0),
    (FANS, Energy, 15.0),
    (FANS, HourlyDifference, 20.0),
    (FANS, HighestHour, 15.0),
];

/// One value in one period.
#[derive(Clone, Debug)]
pub struct Compared {
    pub period: &'static str,
    column: usize,
    measure: Measure,
    /// `None` for a difference that both have together.
    values: Option<[f64; 2]>,
    /// In the unit of the limit. That of an energy or of the highest hour can be below zero.
    difference: f64,
    limit: f64,
}

impl Compared {
    pub fn passes(&self) -> bool {
        self.difference.abs() <= self.limit
    }

    fn row(&self) -> String {
        let what = match self.column {
            AIR => "Room air",
            DISTRICT => "Heating",
            _ => "Fans",
        };
        let (measure, unit) = match self.measure {
            AverageDifference => ("average difference", "°C"),
            LargestDifference => ("largest difference", "°C"),
            Energy => ("energy", "MWh"),
            HourlyDifference => ("power, average difference of the hours", "kW"),
            HighestHour => ("power, highest hour", "kW"),
        };
        let [engine, reference] = match self.values {
            Some(values) => values.map(|it| format!("{it:.2} {unit}")),
            None => ["–", "–"].map(str::to_owned),
        };
        let (difference, limit) = match self.measure {
            AverageDifference | LargestDifference => (
                format!("{:.2} °C", self.difference),
                format!("{} °C", self.limit),
            ),
            HourlyDifference => (
                format!("{:.1}% of the mean", self.difference),
                format!("{}%", self.limit),
            ),
            Energy | HighestHour => (
                format!("{:+.1}%", self.difference),
                format!("{}%", self.limit),
            ),
        };
        let result = if self.passes() { "Pass" } else { "**Fail**" };
        format!(
            "| {} | {what}, {measure} | {engine} | {reference} | {difference} | {limit} | {result} |",
            self.period
        )
    }
}

/// Where the heat went in one period, in MWh.
#[derive(Clone, Debug)]
struct Part {
    period: &'static str,
    name: &'static str,
    /// Of the engine and of the reference.
    values: [f64; 2],
}

#[derive(Debug)]
pub struct Results {
    pub compared: Vec<Compared>,
    parts: Vec<Part>,
}

/// Runs both periods. Each has a thread of its own.
pub fn results() -> Results {
    let periods = thread::scope(|scope| {
        let periods = PERIODS.map(|it| scope.spawn(move || compare(it)));
        periods.map(|it| it.join().expect("the building runs"))
    });
    let (compared, parts): (Vec<_>, Vec<_>) = periods.into_iter().unzip();
    Results {
        compared: compared.concat(),
        parts: parts.concat(),
    }
}

fn compare(period: Period) -> (Vec<Compared>, Vec<Part>) {
    let curve = Curve::read(period.curve);
    let both = [
        run(&curve, (curve.rows.len() - 1) as f64 * ROW / DAY),
        reference(&curve),
    ];
    let warm_up = (WARM_UP_DAYS * DAY / ROW) as usize;
    let column = |column: usize| {
        let of = |rows: &Vec<Row>| rows[warm_up..].iter().map(|it| it[column]).collect();
        both.each_ref().map(of) as [Vec<f64>; 2]
    };
    let compared = LIMITS.map(|(index, measure, limit)| {
        let (values, difference) = measure.of(&column(index));
        Compared {
            period: period.name,
            column: index,
            measure,
            values,
            difference,
            limit,
        }
    });
    let energy = |index| column(index).each_ref().map(|it| energy(it));
    let (district, radiators, coil) = (energy(DISTRICT), energy(RADIATORS), energy(COIL));
    let pipes = [0, 1].map(|it| district[it] - radiators[it] - coil[it]);
    let parts = [
        ("Radiators", radiators),
        ("Heating coil of the unit", coil),
        ("Lost from pipes, and stored in water and metal", pipes),
    ];
    let parts = parts.map(|(name, values)| Part {
        period: period.name,
        name,
        values,
    });
    (compared.into(), parts.into())
}

/// In MWh, from the mean power in each row in W.
fn energy(rows: &[f64]) -> f64 {
    rows.iter().sum::<f64>() * ROW / HOUR / 1e6
}

impl Measure {
    /// The values of the engine and of the reference, if each has one, and the difference in
    /// the unit of the limit.
    fn of(self, both: &[Vec<f64>; 2]) -> (Option<[f64; 2]>, f64) {
        let mean = |it: &[f64]| it.iter().sum::<f64>() / it.len() as f64;
        let hours = both.each_ref().map(|it| {
            let hours = it.chunks((HOUR / ROW) as usize);
            hours.map(|it| mean(it) / 1000.0).collect::<Vec<_>>()
        });
        let apart = |[engine, reference]: &[Vec<f64>; 2]| {
            let both = engine.iter().zip(reference);
            both.map(|(one, other)| (one - other).abs())
                .collect::<Vec<_>>()
        };
        let most = |it: &[f64]| it.iter().copied().fold(0.0, f64::max);
        let percent = |values: [f64; 2]| {
            let [engine, reference] = values;
            (Some(values), 100.0 * (engine / reference - 1.0))
        };
        match self {
            AverageDifference => (None, mean(&apart(both))),
            LargestDifference => (None, most(&apart(both))),
            Energy => percent(both.each_ref().map(|it| energy(it))),
            HourlyDifference => (None, 100.0 * mean(&apart(&hours)) / mean(&hours[1])),
            HighestHour => percent(hours.each_ref().map(|it| most(it))),
        }
    }
}

/// The first line of the part of `validation/deviations.md` that is about this. It comes
/// after ASHRAE 140 and before the speed. `ashrae140.rs` has the same line.
const HEADING: &str = "\n## Whole systems: BOPTEST\n";
/// Where the next part begins, which `speed.rs` writes.
const NEXT: &str = "\n## Speed\n";

/// The part of `validation/deviations.md` that is about this.
pub fn text(results: &Results) -> String {
    let mut text = format!("{HEADING}{INTRODUCTION}");
    let mut line = |line: String| writeln!(text, "{line}").expect("a text takes everything");
    for it in &results.compared {
        line(it.row());
    }
    line(PARTS.to_owned());
    for it in &results.parts {
        let [engine, reference] = it.values;
        line(format!(
            "| {} | {} | {engine:.2} MWh | {reference:.2} MWh |",
            it.period, it.name
        ));
    }
    text.push_str(CAUSES);
    text
}

/// The same part of the file as it is `published`.
pub fn part_of(published: &str) -> &str {
    let part = published.find(HEADING).map_or("", |it| &published[it..]);
    // The blank line before the next heading belongs to that.
    part.find(NEXT).map_or(part, |it| &part[..it])
}

/// What is wrong with the results, or with `published`, the whole text of
/// `validation/deviations.md`. Empty when all is well.
pub fn problems(results: &Results, published: &str) -> Vec<String> {
    let broken = results.compared.iter().filter(|it| !it.passes());
    let mut problems: Vec<_> = broken
        .map(|it| format!("BOPTEST is broken: {}", it.row()))
        .collect();
    if part_of(published) != text(results) {
        problems.push(
            "The part on BOPTEST in validation/deviations.md is out of date. Run: cargo run \
             --release -p bsim-core --example deviations"
                .to_owned(),
        );
    }
    problems
}

const INTRODUCTION: &str = "
The whole building of a BOPTEST test case, with district heating, radiators, an air handling unit and its controllers, runs in the engine with the weather and the people of the case. [boptest/README.md](boptest/README.md) says which case it is, how the two buildings differ, and where the limits come from. They were written before the first comparison.

- **Each period is two weeks,** after a week of warm-up that is not compared. The typical days are 28 October to 11 November, with 6.5 °C outdoors on average. The peak days are 4 to 18 February, with −1.8 °C, and −9.6 °C at the coldest.
- **Heating** is what the building takes from the district heating network. **Fans** are the two fans of the unit.
- **Only a release build runs this,** because it is six weeks of a whole building: `node scripts/check.mjs boptest`.

| Period | Value | Engine | BOPTEST | Difference | Limit | Result |
|---|---|---|---|---|---|---|
";

const PARTS: &str = "
### Where the heat goes

| Period | Part | Engine | BOPTEST |
|---|---|---|---|";

const CAUSES: &str = "
### Why they differ

The engine needs less heat, and its fans use more electricity:

- **BOPTEST loses more through walls, roof, floor and glass.** Less what the sun gives, it is 2.4 kW more on the typical days and 1.9 kW on the peak days, or 0.80 and 0.62 MWh. This is the largest cause. Part of it is likely the heat that they radiate to a cold sky, which the engine leaves out, as the trial for ASHRAE 140 above shows.
- **The fans warm the air in the engine,** as real ones do, and not in the case. The heating coil then gives less.
- **The pipes are better insulated in the engine.** It has insulation as thick as the pipe is wide, and the case has 30 mm.
- **The CO₂ sensor of a room unit shows 20 ppm too much,** so the fans bring more air. Most of the difference of the fans is from this.
- **The fans differ at the lowest speed,** where they are four fifths of the time. The engine moves 5.35 m³/s with 856 W, and the case 5.22 m³/s with 785 W. The power of a fan in the engine has a fixed shape, which cannot follow that of the case at every speed.
- **The room cools more slowly in the evening,** which gives the largest differences of the room. The inner walls of the case take heat from the air and from the radiation of sun, people and radiators. In the engine they can only be `goods`, which exchange heat with the air alone and have one temperature.
- **The room unit has its own controller,** with other settings than the case. The heating therefore comes at other times, which decides most over the hours.

This was tried on 2026-12-27 with one temporary change at a time. None of them is in the repository:

| Change | Heating, typical and peak days | Hours of the heating | Fans | Room air, average |
|---|---|---|---|---|
| None | −6.2% and −2.9% | 19.2% and 16.6% | +11.0% and +13.0% | 0.39 and 0.42 °C |
| The sensors of the room unit show the truth | −5.4% and −3.0% | 19.7% and 17.0% | +1.3% and +3.7% | 0.41 and 0.42 °C |
| The fans give 41% less heat | −5.4% and −2.3% | 18.6% and 16.5% | Not comparable | 0.39 and 0.42 °C |
| The room unit is tuned as in the case: 4 %/K and 300 s | −8.4% and −4.4% | 20.4% and 19.7% | +11.0% and +13.0% | 0.34 and 0.39 °C |
| Half as much heat between the inner walls and the air | −7.1% and −3.0% | 20.8% and 16.4% | +11.0% and +13.0% | 0.31 and 0.31 °C |
| No furniture | −6.6% and −3.5% | 18.0% and 16.3% | +11.0% and +13.0% | 0.31 and 0.34 °C |

Some of them bring the engine closer. They are not kept, because the description of the building follows from the case and not from the result.
";
