//! The weather outdoors: temperature, humidity, wind and sun.
//!
//! A [`WeatherYear`] is real weather for each hour of a year, from a file in
//! `assets/weather/`. The program contains a copy of each file, so it never
//! downloads anything. `scripts/fetch-weather.mjs` makes the files.
//!
//! Between the hours, a smooth curve goes through the values (a monotone cubic, by
//! Fritsch and Carlson). It never goes above the higher or below the lower of the two
//! hours it is between, so there is no sun at night and no humidity above 100%.
//! After the last hour, the year begins again.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};

use crate::model::Id;
use crate::model::moment::stored;

/// The id and the file of each year that comes with the program.
const YEARS: [(&str, &str); 1] = [(
    "stockholm-2019",
    include_str!("../../../assets/weather/stockholm-2019.csv"),
)];

/// The columns of a file, after the time.
const COLUMNS: [Column; 6] = [
    Column::new("temperature_c", -50.0, 50.0),
    Column::new("humidity_percent", 0.0, 100.0),
    Column::new("wind_speed_m_s", 0.0, 100.0),
    Column::new("global_sun_w_m2", 0.0, 1500.0),
    Column::new("direct_sun_w_m2", 0.0, 1500.0),
    Column::new("diffuse_sun_w_m2", 0.0, 1500.0),
];

struct Column {
    name: &'static str,
    min: f64,
    max: f64,
}

impl Column {
    const fn new(name: &'static str, min: f64, max: f64) -> Self {
        Self { name, min, max }
    }
}

/// The weather at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// The date and time that it belongs to, in local standard time. The sun stands
    /// where it does then. For real weather, the date can differ from the simulated one.
    pub time: NaiveDateTime,
    /// In °C.
    pub temperature: f64,
    /// The relative humidity, in %.
    pub humidity: f64,
    /// In m/s, 10 m above open ground.
    pub wind_speed: f64,
    /// All sun on level ground, in W/m².
    pub global_sun: f64,
    /// Straight from the sun on a surface that faces it, in W/m².
    pub direct_sun: f64,
    /// From the rest of the sky on level ground, in W/m².
    pub diffuse_sun: f64,
}

stored!(Weather: time, temperature, humidity, wind_speed, global_sun, direct_sun, diffuse_sun);

impl Weather {
    /// The weather when a person sets only the temperature, in °C. There is no wind
    /// and no sun. The humidity is an assumption: about the mean of January in Stockholm.
    pub fn by_hand(time: NaiveDateTime, temperature: f64) -> Self {
        Self::new(time, [temperature, 85.0, 0.0, 0.0, 0.0, 0.0])
    }

    fn new(time: NaiveDateTime, values: [f64; COLUMNS.len()]) -> Self {
        let [
            temperature,
            humidity,
            wind_speed,
            global_sun,
            direct_sun,
            diffuse_sun,
        ] = values;
        Self {
            time,
            temperature,
            humidity,
            wind_speed,
            global_sun,
            direct_sun,
            diffuse_sun,
        }
    }

    fn values(&self) -> [f64; COLUMNS.len()] {
        [
            self.temperature,
            self.humidity,
            self.wind_speed,
            self.global_sun,
            self.direct_sun,
            self.diffuse_sun,
        ]
    }

    /// The weather on the way from this one to `other`, of which it has this `share`.
    /// The time is that of `other`.
    #[must_use]
    pub fn towards(&self, other: &Self, share: f64) -> Self {
        let (from, to) = (self.values(), other.values());
        let values = std::array::from_fn(|i| from[i] + share * (to[i] - from[i]));
        Self::new(other.time, values)
    }
}

/// Real weather for every hour of a year, in one place.
#[derive(Clone, Debug)]
pub struct WeatherYear {
    place: String,
    credit: String,
    latitude: f64,
    longitude: f64,
    first_day: NaiveDate,
    /// From the first hour of the first day.
    hours: Vec<[f64; COLUMNS.len()]>,
}

impl WeatherYear {
    /// Reads a file: lines such as `# place: Stockholm`, the names of the columns, and
    /// then one line for each hour of a year.
    ///
    /// # Errors
    /// What is wrong, with the number of the line. An hour that is missing is an error.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut header = BTreeMap::new();
        let mut lines = (1..).zip(text.lines()).peekable();
        while let Some((_, line)) = lines.next_if(|(_, line)| line.starts_with('#')) {
            if let Some((key, value)) = line.trim_start_matches('#').split_once(':') {
                header.insert(key.trim(), value.trim());
            }
        }
        let said = |key: &str| match header.get(key) {
            Some(value) if !value.is_empty() => Ok((*value).to_owned()),
            _ => Err(format!("there is no line \"# {key}: …\"")),
        };
        let degrees = |key: &str| {
            let value = said(key)?;
            let number = value.parse::<f64>().ok().filter(|it| it.is_finite());
            number.ok_or_else(|| format!("the {key} is not a number: {value}"))
        };
        // Everyone who uses the data must be able to see these.
        said("source")?;
        said("licence")?;

        let names = COLUMNS.iter().map(|it| it.name);
        let names: Vec<_> = ["time"].into_iter().chain(names).collect();
        let names = names.join(",");
        if lines.next().map(|(_, line)| line) != Some(&names) {
            return Err(format!("the columns must be {names}"));
        }

        let mut first = None;
        let mut hours = Vec::new();
        for (number, line) in lines {
            let (time, values) = read_hour(line).map_err(|it| format!("line {number}: {it}"))?;
            let first = *first.get_or_insert(time);
            let expected = first + TimeDelta::hours(hours.len() as i64);
            if time != expected {
                return Err(format!("line {number}: must be for {expected}, not {time}"));
            }
            hours.push(values);
        }
        let first = first.ok_or("there are no hours")?;
        let is_new_year = first.ordinal() == 1 && first.time() == NaiveTime::MIN;
        let days = if first.date().leap_year() { 366 } else { 365 };
        if !is_new_year || hours.len() != days * 24 {
            let count = hours.len();
            return Err(format!(
                "must have every hour of one year, not {count} hours from {first}"
            ));
        }
        Ok(Self {
            place: said("place")?,
            credit: said("credit")?,
            latitude: degrees("latitude")?,
            longitude: degrees("longitude")?,
            first_day: first.date(),
            hours,
        })
    }

    pub fn place(&self) -> &str {
        &self.place
    }

    /// Who the data is from, under which licence, and what was changed. It must be shown
    /// wherever the weather is used.
    pub fn credit(&self) -> &str {
        &self.credit
    }

    /// In degrees north.
    pub fn latitude(&self) -> f64 {
        self.latitude
    }

    /// In degrees east.
    pub fn longitude(&self) -> f64 {
        self.longitude
    }

    pub fn first_day(&self) -> NaiveDate {
        self.first_day
    }

    pub fn last_day(&self) -> NaiveDate {
        self.first_day + TimeDelta::days(self.hours.len() as i64 / 24 - 1)
    }

    /// The day of this year with the same month and day as `date`. For 29 February, it
    /// is the 28th when this year has no such day.
    pub fn same_day(&self, date: NaiveDate) -> NaiveDate {
        let year = self.first_day.year();
        let day = date.with_year(year);
        day.or_else(|| NaiveDate::from_ymd_opt(year, date.month(), 28))
            .expect("every year has it")
    }

    /// The weather at `time`, in local standard time. After the end of the year comes its
    /// beginning, and the other way round.
    pub fn at(&self, time: NaiveDateTime) -> Weather {
        const HOUR: i64 = 3_600_000;

        let count = self.hours.len() as i64;
        let since = time - self.first_day.and_time(NaiveTime::MIN);
        let since = since.num_milliseconds().rem_euclid(count * HOUR);
        let hour = since / HOUR;
        let share = (since % HOUR) as f64 / HOUR as f64;
        let hours = [-1, 0, 1, 2].map(|it| &self.hours[(hour + it).rem_euclid(count) as usize]);
        let values = std::array::from_fn(|column| smooth(hours.map(|it| it[column]), share));
        let in_year = self.first_day.and_time(NaiveTime::MIN) + TimeDelta::milliseconds(since);
        Weather::new(in_year, values)
    }
}

/// The time and the values in one line.
fn read_hour(line: &str) -> Result<(NaiveDateTime, [f64; COLUMNS.len()]), String> {
    let mut fields = line.split(',');
    let time = fields.next().unwrap_or_default();
    let time = NaiveDateTime::parse_from_str(time, "%Y-%m-%dT%H:%M")
        .map_err(|_| format!("\"{time}\" is not a time such as 2019-01-01T00:00"))?;
    let mut values = [0.0; COLUMNS.len()];
    for (value, Column { name, min, max }) in values.iter_mut().zip(&COLUMNS) {
        let field = fields.next().unwrap_or_default();
        let number = field.parse::<f64>();
        let number = number.map_err(|_| format!("{name} is not a number: \"{field}\""))?;
        if !(*min..=*max).contains(&number) {
            return Err(format!("{name} must be from {min} to {max}, not {number}"));
        }
        *value = number;
    }
    match fields.next() {
        Some(_) => Err("there are too many values".to_owned()),
        None => Ok((time, values)),
    }
}

/// Between the second and the third of four values that are equally far apart. `share` is
/// how far, from 0 to 1.
fn smooth([before, from, to, after]: [f64; 4], share: f64) -> f64 {
    let step = to - from;
    let (start, end) = (slope(from - before, step), slope(step, after - to));
    let rest = 1.0 - share;
    let value = from * rest * rest * (1.0 + 2.0 * share)
        + to * share * share * (3.0 - 2.0 * share)
        + start * share * rest * rest
        - end * share * share * rest;
    // Only rounding can take it outside.
    value.clamp(from.min(to), from.max(to))
}

/// The slope at a value, from the steps to it and from it. It is level at a peak and
/// where the values stand still, and never so steep that the curve swings past a value.
fn slope(to: f64, from: f64) -> f64 {
    if to * from <= 0.0 {
        0.0
    } else {
        2.0 * to * from / (to + from)
    }
}

/// The years that come with the program, by id.
///
/// # Panics
/// If one of the files has a mistake, which a test would have found.
pub fn years() -> &'static BTreeMap<Id, WeatherYear> {
    static ALL: LazyLock<BTreeMap<Id, WeatherYear>> = LazyLock::new(|| {
        let years = YEARS.iter().map(|(id, text)| {
            let year = WeatherYear::read(text).unwrap_or_else(|problem| panic!("{id}: {problem}"));
            let id = Id::try_from((*id).to_owned()).expect("a valid id");
            (id, year)
        });
        years.collect()
    });
    &ALL
}
