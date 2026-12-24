//! The room model in four cases of ASHRAE 140, with the inputs and the published
//! ranges in `validation/ashrae140/`.
//!
//! The cases ask for heating and cooling that hold the air exactly within its limits.
//! Real equipment cannot do that, so it is here and not in the program.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};

use bsim_core::equipment::library;
use bsim_core::model::{Building, file};
use bsim_core::physics::media::{AIR_DENSITY, Air};
use bsim_core::physics::radiator::HeatToRoom;
use bsim_core::physics::room::{Gains, Inputs, Outdoor, Room};
use bsim_core::physics::sun::Sunshine;
use bsim_core::physics::weather::WeatherYear;
use chrono::{NaiveDateTime, TimeDelta};
use serde::Deserialize;

/// The step of the yearly runs. A test shows that it gives the same answer as the
/// step of the program.
pub const LONG_STEP: Duration = Duration::from_secs(60);

/// Equipment in the room, in W. It never stops.
const FROM_EQUIPMENT: HeatToRoom = HeatToRoom {
    convective: 80.0,
    radiant: 120.0,
};
/// The outdoor air that leaks in, as room volumes in an hour. The cases ask for half
/// the volume of the thin air in Denver. This is the same mass of air at sea level,
/// which has the density that the engine uses.
const AIR_CHANGES: f64 = 0.414;
/// Heating begins below the first and cooling above the second, in °C.
const HELD_WITHIN: (f64, f64) = (20.0, 27.0);
/// How long a case runs before its year begins, so that the walls have settled.
const SETTLING_DAYS: i64 = 60;
const HOURS_IN_YEAR: usize = 8760;

/// The mean of one hour.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hour {
    /// In °C.
    pub air: f64,
    /// In W.
    pub heating: f64,
    /// In W.
    pub cooling: f64,
    /// All heat that comes in less all that goes out, in W.
    pub left: f64,
}

/// A case as it runs.
pub struct Case {
    building: Building,
    weather: WeatherYear,
    room: Room,
    time: NaiveDateTime,
    has_heating_and_cooling: bool,
}

impl Case {
    /// `building` is a folder in `validation/ashrae140/`.
    pub fn start(building: &str, has_heating_and_cooling: bool) -> Self {
        let building = file::load(&folder().join(building), &library());
        let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let weather = fs::read_to_string(folder().join("denver.csv")).expect("the weather");
        Self {
            weather: WeatherYear::read(&weather).expect("a year of weather"),
            room: Room::new(&building, &building.rooms()[0], HELD_WITHIN.0),
            time: building.start(),
            building,
            has_heating_and_cooling,
        }
    }

    pub fn hour(&mut self, step: Duration) -> Hour {
        let steps = Duration::from_secs(3600).div_duration_f64(step).round() as u32;
        let mut hour = Hour::default();
        for _ in 0..steps {
            let now = self.step(step);
            hour.air += now.air / f64::from(steps);
            hour.heating += now.heating / f64::from(steps);
            hour.cooling += now.cooling / f64::from(steps);
            hour.left += now.left / f64::from(steps);
        }
        hour
    }

    fn step(&mut self, length: Duration) -> Hour {
        let step = TimeDelta::from_std(length).expect("a short step");
        let weather = self.weather.at(self.time + step / 2);
        self.time += step;
        let location = self.building.location().expect("the place of the case");
        let sun = self.room.heat_from_sun(&Sunshine::of(location, &weather));
        let size = self.building.rooms()[0].size;
        let volume = size.width_m * size.depth_m * size.height_m;
        let leak = Air {
            flow: volume * AIR_CHANGES / 3600.0 * AIR_DENSITY,
            temperature: weather.temperature,
        };
        // Heating and cooling warm only the air, so they come in as a radiator that
        // does not radiate.
        let after = |power: f64| {
            let mut room = self.room.clone();
            let inputs = Inputs {
                outdoor: Outdoor {
                    temperature: weather.temperature,
                },
                supply: leak,
                gains: Gains {
                    radiators: HeatToRoom {
                        convective: FROM_EQUIPMENT.convective + power,
                        ..FROM_EQUIPMENT
                    },
                    sun,
                    ..Gains::default()
                },
            };
            room.step_of(length, &inputs);
            room
        };

        let mut power = 0.0;
        let mut next = after(power);
        let free = next.air_temperature();
        let wanted = free.clamp(HELD_WITHIN.0, HELD_WITHIN.1);
        if self.has_heating_and_cooling && wanted != free {
            // In one step, the air warms in proportion to the power. One try is
            // therefore enough to know how much it takes.
            const TRY: f64 = 1000.0;
            power = TRY * (wanted - free) / (after(TRY).air_temperature() - free);
            next = after(power);
        }
        self.room = next;

        let air = self.room.air_temperature();
        let extract = Air {
            temperature: air,
            ..leak
        };
        // From outside: the sun, and what comes through the walls and the glass.
        let left =
            self.room.heat_report().from_outside() + FROM_EQUIPMENT.total() + power + leak.heat()
                - extract.heat();
        Hour {
            air,
            heating: power.max(0.0),
            cooling: (-power).max(0.0),
            left,
        }
    }

    /// Every hour of the year, after the walls have settled in the days before it.
    pub fn year(mut self, step: Duration) -> Vec<Hour> {
        self.time -= TimeDelta::days(SETTLING_DAYS);
        for _ in 0..SETTLING_DAYS * 24 {
            self.hour(step);
        }
        (0..HOURS_IN_YEAR).map(|_| self.hour(step)).collect()
    }
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../validation/ashrae140")
}

/// A case, and the folder of its building. Those with FF heat and cool nothing, so
/// their temperature floats freely.
pub struct CaseName {
    pub name: &'static str,
    pub building: &'static str,
    pub has_heating_and_cooling: bool,
}

pub const CASES: [CaseName; 4] = [
    CaseName {
        name: "600",
        building: "case-600",
        has_heating_and_cooling: true,
    },
    CaseName {
        name: "900",
        building: "case-900",
        has_heating_and_cooling: true,
    },
    CaseName {
        name: "600FF",
        building: "case-600",
        has_heating_and_cooling: false,
    },
    CaseName {
        name: "900FF",
        building: "case-900",
        has_heating_and_cooling: false,
    },
];

/// The least and the most.
type Range = [f64; 2];

/// What `validation/ashrae140/ranges.json` says of one value.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Published {
    /// Of the six programs that the standard compares with.
    programs: Range,
    /// Within which the standard accepts a program. It has these only for the energy
    /// of the year.
    accepted: Option<Range>,
}

#[derive(Deserialize)]
struct RangesFile {
    cases: BTreeMap<String, BTreeMap<String, Published>>,
}

/// One value of one case.
#[derive(Debug)]
pub struct Compared {
    pub case: &'static str,
    /// Its name in `ranges.json`.
    value: &'static str,
    unit: &'static str,
    decimals: usize,
    pub engine: f64,
    published: Published,
    /// How far outside the published range it may be.
    allowed: f64,
}

/// What is outside the published range, and how far it may be. The causes are in
/// [`CAUSES`]. The margins are small, so that a change for the worse is noticed.
const OUTSIDE: [(&str, &str, f64); 9] = [
    ("600", "cooling", 0.80),
    ("900", "heating", 0.42),
    ("900", "cooling", 0.34),
    ("900", "peak-heating", 0.05),
    ("600FF", "highest", 3.5),
    ("600FF", "mean", 1.0),
    ("900FF", "highest", 0.3),
    ("900FF", "lowest", 1.0),
    ("900FF", "mean", 1.1),
];

impl Compared {
    /// How far it is outside the range of the programs.
    pub fn outside(&self) -> f64 {
        let [least, most] = self.published.programs;
        (least - self.engine).max(self.engine - most).max(0.0)
    }

    pub fn passes(&self) -> bool {
        self.outside() <= self.allowed
    }

    /// Whether it needs no explanation any more.
    pub fn is_explained_in_vain(&self) -> bool {
        self.allowed > 0.0 && self.outside() == 0.0
    }

    fn words(&self) -> &'static str {
        match self.value {
            "heating" => "Heating in the year",
            "cooling" => "Cooling in the year",
            "peak-heating" => "Most heating in an hour",
            "peak-cooling" => "Most cooling in an hour",
            "highest" => "Warmest hour",
            "lowest" => "Coldest hour",
            "mean" => "Mean of the year",
            other => panic!("there is no value {other}"),
        }
    }

    fn row(&self) -> String {
        let decimals = self.decimals;
        let range = |[least, most]: Range| format!("{least:.decimals$} to {most:.decimals$}");
        let result = if !self.passes() {
            "**Fail**".to_owned()
        } else if self.outside() > 0.0 {
            format!("Outside by {:.decimals$}, explained below", self.outside())
        } else {
            "Inside".to_owned()
        };
        format!(
            "| {} | {} | {:.decimals$} {} | {} | {} | {result} |",
            self.case,
            self.words(),
            self.engine,
            self.unit,
            range(self.published.programs),
            self.published.accepted.map_or("–".to_owned(), range),
        )
    }
}

/// Runs the year of every case. Each has a thread of its own.
pub fn results() -> Vec<Compared> {
    let ranges = fs::read_to_string(folder().join("ranges.json")).expect("the ranges");
    let ranges: RangesFile = serde_json::from_str(&ranges).expect("valid ranges");
    let years = thread::scope(|scope| {
        let years = CASES.each_ref().map(|it| {
            scope.spawn(|| Case::start(it.building, it.has_heating_and_cooling).year(LONG_STEP))
        });
        years.map(|it| it.join().expect("the case runs"))
    });
    let mut compared = Vec::new();
    for (case, hours) in CASES.iter().zip(&years) {
        assert_heat_adds_up(case.name, hours);
        let values = if case.has_heating_and_cooling {
            loads(hours)
        } else {
            temperatures(hours)
        };
        for (value, unit, decimals, engine) in values {
            let mut outside = OUTSIDE.iter();
            let outside = outside.find(|it| (it.0, it.1) == (case.name, value));
            compared.push(Compared {
                case: case.name,
                value,
                unit,
                decimals,
                engine,
                published: ranges.cases[case.name][value],
                allowed: outside.map_or(0.0, |it| it.2),
            });
        }
    }
    compared
}

type Values = Vec<(&'static str, &'static str, usize, f64)>;

fn loads(hours: &[Hour]) -> Values {
    let sum = |of: fn(&Hour) -> f64| hours.iter().map(of).sum::<f64>() / 1e6;
    let most = |of: fn(&Hour) -> f64| hours.iter().map(of).fold(0.0, f64::max) / 1e3;
    vec![
        ("heating", "MWh", 2, sum(|it| it.heating)),
        ("cooling", "MWh", 2, sum(|it| it.cooling)),
        ("peak-heating", "kW", 2, most(|it| it.heating)),
        ("peak-cooling", "kW", 2, most(|it| it.cooling)),
    ]
}

fn temperatures(hours: &[Hour]) -> Values {
    let air = || hours.iter().map(|it| it.air);
    vec![
        ("highest", "°C", 1, air().fold(f64::MIN, f64::max)),
        ("lowest", "°C", 1, air().fold(f64::MAX, f64::min)),
        ("mean", "°C", 1, air().sum::<f64>() / hours.len() as f64),
    ]
}

/// The year ends about as warm as it began, so what came in must have gone out. The
/// walls and the floor of the heavy case hold 4.4 kWh for each degree.
fn assert_heat_adds_up(case: &str, hours: &[Hour]) {
    let left = hours.iter().map(|it| it.left).sum::<f64>() / 1e6;
    assert!(left.abs() < 0.04, "{left:.3} MWh is left in case {case}");
}

/// The first line of the part of `validation/deviations.md` that is about these cases.
/// Only the speed comes after it. `deviations.rs` has the same line.
const HEADING: &str = "\n## Rooms with sun: ASHRAE 140\n";
/// Where the next part begins, which `speed.rs` writes.
const NEXT: &str = "\n## Speed\n";

/// The part of `validation/deviations.md` that is about these cases.
pub fn text(results: &[Compared]) -> String {
    let mut text = format!("{HEADING}{INTRODUCTION}");
    for it in results {
        writeln!(text, "{}", it.row()).expect("a text takes everything");
    }
    text.push_str(CAUSES);
    text
}

/// What is wrong with the results, or with `published`, the whole text of
/// `validation/deviations.md`. Empty when all is well.
pub fn problems(results: &[Compared], published: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for it in results {
        if !it.passes() {
            problems.push(format!("ASHRAE 140 is broken: {}", it.row()));
        }
        if it.is_explained_in_vain() {
            problems.push(format!(
                "ASHRAE 140, take this out of OUTSIDE and CAUSES, for it is inside now: {}",
                it.row()
            ));
        }
    }
    let part = published.find(HEADING).map_or("", |it| &published[it..]);
    let part = part.split_once(NEXT).map_or(part, |(before, _)| before);
    if part != text(results) {
        problems.push(
            "The part on ASHRAE 140 in validation/deviations.md is out of date. Run: cargo run \
             -p bsim-core --example deviations"
                .to_owned(),
        );
    }
    problems
}

const INTRODUCTION: &str = "
One room with two large windows to the south, through a year in Denver. Case 600 has light walls and case 900 heavy ones. Heating holds the room at 20 °C or more, and cooling at 27 °C or less. With FF, there is neither. [ashrae140/README.md](ashrae140/README.md) says where the inputs and the ranges come from.

- **Range of the programs** is from the lowest to the highest of the six programs that the standard compares with. A value outside it needs an explanation, and may then not get further away than `core/tests/common/ashrae140.rs` allows.
- **Accepted by the standard** is the range in which the standard accepts a program. It has one only for the energy of the year.
- **The engine takes steps of a minute here,** not of 0.5 s. `core/tests/ashrae140.rs` shows that both give the same answer over a week.

| Case | Value | Engine | Range of the programs | Accepted by the standard | Result |
|---|---|---|---|---|---|
";

const CAUSES: &str = "
### Why some values are outside

The room gets too little heat from outside, so it needs too much heating and too little cooling, and it is too cold without them. The engine leaves out three things and simplifies a fourth:

- **Sun on the outside of walls and roof.** The cases let them take up 60% of it. In the engine, the sun only comes in through the glass. This is the largest cause.
- **Heat that walls, roof and glass radiate to a cold sky.** The engine lets them radiate to surroundings as warm as the outdoor air. This works the other way: leaving it out makes the room warmer.
- **A brighter sky around the sun.** In the engine, the light from the sky is the same from all directions, so a window to the south gets too little.
- **The wind.** The engine always has 0.04 m²·K/W outside a wall, which is for about 4 m/s. With less wind, more of the sun's heat goes into the room.

This was tried on 2026-12-24 with temporary changes in the engine, which are not in the repository. Each column also has the changes of those before it:

| Case | Value | Sun on walls and roof | Heat to the sky | Brighter sky around the sun | 0.07 m²·K/W outside | Range of the programs |
|---|---|---|---|---|---|---|
| 600 | Cooling in the year, MWh | 5.61 | 5.32 | 5.52 | 6.11 | 5.43 to 6.16 |
| 900 | Heating in the year, MWh | 1.96 | 2.17 | 2.01 | 1.81 | 1.38 to 1.81 |
| 900 | Cooling in the year, MWh | 2.60 | 2.29 | 2.29 | 2.66 | 2.27 to 2.71 |
| 900 | Most heating in an hour, kW | 2.78 | 2.86 | 2.85 | 2.78 | 2.44 to 2.78 |
| 600FF | Warmest hour, °C | 62.0 | 60.8 | 63.3 | 65.5 | 62.4 to 68.4 |
| 600FF | Mean of the year, °C | 24.7 | 23.9 | 24.2 | 25.1 | 24.3 to 26.1 |
| 900FF | Warmest hour, °C | 45.1 | 44.1 | 44.4 | 45.6 | 43.3 to 46.0 |
| 900FF | Coldest hour, °C | 0.3 | -0.4 | 0.1 | 0.6 | 0.6 to 2.2 |
| 900FF | Mean of the year, °C | 24.9 | 24.1 | 24.3 | 25.2 | 24.5 to 25.7 |

With all four, every value in this table is in the range or at its edge. The 0.07 m²·K/W was chosen to see how much the wind matters, and is not worked out from the wind in the weather file. It takes the most cooling in an hour of case 600 to 6.54 kW, just above the range.
";
