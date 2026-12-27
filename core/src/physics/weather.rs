//! The weather outdoors: temperature, humidity, wind, sun, rain and snow.
//!
//! A [`WeatherYear`] is real weather for each hour of a year, from a file in
//! `assets/weather/`. The program contains a copy of each file, so it never
//! downloads anything. `scripts/fetch-weather.mjs` makes the files.
//!
//! Between the hours, a smooth curve goes through the values (a monotone cubic, by
//! Fritsch and Carlson). It never goes above the higher or below the lower of the two
//! hours it is between, so there is no sun at night and no humidity above 100%.
//! After the last hour, the year begins again.
//!
//! Clouds and lying snow are not in the files. They are calculated for each hour from
//! what is: see [`clouds`] and [`lying_snow`].

use std::collections::BTreeMap;
use std::sync::{LazyLock, PoisonError, RwLock};

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};

use crate::model::moment::stored;
use crate::model::{Id, Location};
use crate::physics::sun::Sunshine;

/// The id and the file of each year that comes with the program.
const YEARS: [(&str, &str); 1] = [(
    "stockholm-2019",
    include_str!("../../../assets/weather/stockholm-2019.csv"),
)];

/// The columns of a file, after the time. The last one may be left out, and is then 0.
const COLUMNS: [Column; 7] = [
    Column::new("temperature_c", -50.0, 50.0),
    Column::new("humidity_percent", 0.0, 100.0),
    Column::new("wind_speed_m_s", 0.0, 100.0),
    Column::new("global_sun_w_m2", 0.0, 1500.0),
    Column::new("direct_sun_w_m2", 0.0, 1500.0),
    Column::new("diffuse_sun_w_m2", 0.0, 1500.0),
    Column::new(PRECIPITATION, 0.0, 500.0),
];
/// Rain, and snow as water, in the hour before.
const PRECIPITATION: &str = "precipitation_mm";

/// What a [`Weather`] has: the columns, and then what is calculated from them.
const VALUES: usize = COLUMNS.len() + 2;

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
    /// Rain, and snow as water, in mm in an hour.
    pub precipitation: f64,
    /// How much of the sky they cover, in %.
    pub clouds: f64,
    /// How deep the snow lies on open ground, in cm. See [`lying_snow`].
    pub snow_depth: f64,
}

stored!(Weather: time, temperature, humidity, wind_speed, global_sun, direct_sun, diffuse_sun, precipitation, clouds, snow_depth);

impl Weather {
    /// The weather when a person sets only the temperature, in °C. There is no wind
    /// and no sun. The humidity is an assumption: about the mean of January in Stockholm.
    ///
    /// Nobody has said what fell before, so the temperature decides whether snow lies. As in
    /// the 3D design, it snows a little when it is colder than 1 °C.
    pub fn by_hand(time: NaiveDateTime, temperature: f64) -> Self {
        const SOME_CLOUDS: f64 = 40.0;
        /// In mm in an hour, when it is −3 °C or colder.
        const LIGHT_SNOW: f64 = 0.5;

        let snowfall = LIGHT_SNOW * ((1.0 - temperature) / 4.0).clamp(0.0, 1.0);
        let snow = Self::usual_snow_depth(temperature);
        let values = [
            temperature,
            85.0,
            0.0,
            0.0,
            0.0,
            0.0,
            snowfall,
            SOME_CLOUDS,
            snow,
        ];
        Self::new(time, values)
    }

    /// How deep the snow lies when only the temperature is known, in cm. It is all gone at
    /// 3.5 °C, as in the 3D design. 10 cm is an assumption: enough to cover everything.
    pub fn usual_snow_depth(temperature: f64) -> f64 {
        10.0 * ((3.5 - temperature) / 5.0).clamp(0.0, 1.0)
    }

    /// What falls as rain, in mm in an hour.
    pub fn rain(&self) -> f64 {
        self.precipitation - self.snowfall()
    }

    /// What falls as snow, as water in mm in an hour.
    pub fn snowfall(&self) -> f64 {
        self.precipitation * snow_share(self.temperature)
    }

    fn new(time: NaiveDateTime, values: [f64; VALUES]) -> Self {
        let [
            temperature,
            humidity,
            wind_speed,
            global_sun,
            direct_sun,
            diffuse_sun,
            precipitation,
            clouds,
            snow_depth,
        ] = values;
        Self {
            time,
            temperature,
            humidity,
            wind_speed,
            global_sun,
            direct_sun,
            diffuse_sun,
            precipitation,
            clouds,
            snow_depth,
        }
    }

    fn values(&self) -> [f64; VALUES] {
        [
            self.temperature,
            self.humidity,
            self.wind_speed,
            self.global_sun,
            self.direct_sun,
            self.diffuse_sun,
            self.precipitation,
            self.clouds,
            self.snow_depth,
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
    hours: Vec<[f64; VALUES]>,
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
        let found = lines.next().map(|(_, line)| line);
        let is_dry = found.is_some_and(|it| format!("{it},{PRECIPITATION}") == names);
        if found != Some(&names) && !is_dry {
            return Err(format!("the columns must be {names}"));
        }
        let columns = &COLUMNS[..COLUMNS.len() - usize::from(is_dry)];

        let mut first = None;
        let mut hours = Vec::new();
        for (number, line) in lines {
            let (time, values) =
                read_hour(line, columns).map_err(|it| format!("line {number}: {it}"))?;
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
        let mut year = Self {
            place: said("place")?,
            credit: said("credit")?,
            latitude: degrees("latitude")?,
            longitude: degrees("longitude")?,
            first_day: first.date(),
            hours,
        };
        let calculated: Vec<_> = clouds(&year).into_iter().zip(lying_snow(&year)).collect();
        for (hour, (clouds, snow)) in year.hours.iter_mut().zip(calculated) {
            [hour[COLUMNS.len()], hour[COLUMNS.len() + 1]] = [clouds, snow];
        }
        Ok(year)
    }

    /// The weather at each full hour.
    fn each_hour(&self) -> impl DoubleEndedIterator<Item = Weather> + ExactSizeIterator {
        let start = self.first_day.and_time(NaiveTime::MIN);
        let hours = self.hours.iter().enumerate();
        hours.map(move |(i, values)| Weather::new(start + TimeDelta::hours(i as i64), *values))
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

/// How much of what falls at this temperature is snow, from 0 to 1. It is common to take
/// half of it at 1 °C.
fn snow_share(temperature: f64) -> f64 {
    ((2.0 - temperature) / 2.0).clamp(0.0, 1.0)
}

/// How deep the snow lies at each hour, in cm.
///
/// It is a degree-day model: what falls as snow stays, and melts by [`MELTS`] for each day
/// and each °C above zero. Fresh snow is ten times as deep as its water, so 1 mm is 1 cm.
/// SMHI measured on 142 days of 2019 at Stockholm-Observatoriekullen, and it is right on 134
/// of them whether snow lay there. The depth can be some centimetres off. The year runs
/// twice, because it begins with the snow that was there at its end.
fn lying_snow(year: &WeatherYear) -> Vec<f64> {
    /// In mm of water. From 2 to 5 is common for open ground (Hock, "Temperature index melt
    /// modelling in mountain areas", 2003).
    const MELTS: f64 = 2.0;

    let mut snow = 0.0;
    let mut after = |it: Weather| {
        let melted = MELTS / 24.0 * it.temperature.max(0.0);
        snow = f64::max(snow + it.snowfall() - melted, 0.0);
        snow
    };
    year.each_hour().for_each(|it| {
        after(it);
    });
    year.each_hour().map(after).collect()
}

/// How much of the sky clouds cover at each hour, in %.
///
/// By day it is what is missing of the direct sun of a clear sky. That says nothing while
/// the sun is low or down, so there it changes evenly from the evening to the morning. When
/// it rains or snows, the sky is covered.
fn clouds(year: &WeatherYear) -> Vec<f64> {
    /// Lower than this, in degrees, too little is left of the sun to compare.
    const LOWEST_SUN: f64 = 4.0;
    /// In mm in an hour. Less can come from a sky with gaps.
    const RAINS: f64 = 0.2;

    let location = Location {
        latitude_deg: year.latitude,
        longitude_deg: year.longitude,
        // Time zones follow the sun, near enough for this.
        utc_offset_h: (year.longitude / 15.0).round(),
        source: None,
    };
    let seen: Vec<(usize, f64)> = year
        .each_hour()
        .enumerate()
        .filter_map(|(i, it)| {
            let clear = Sunshine::clear(&location, it.time);
            let is_high = clear.position.height >= LOWEST_SUN;
            is_high.then(|| {
                (
                    i,
                    100.0 * (1.0 - it.direct_sun / clear.direct).clamp(0.0, 1.0),
                )
            })
        })
        .collect();
    let mut next = 0;
    let hours = year.each_hour().enumerate().map(|(i, it)| {
        while seen.get(next).is_some_and(|(at, _)| *at < i) {
            next += 1;
        }
        let before = next.checked_sub(1).and_then(|it| seen.get(it));
        let clouds = match (before, seen.get(next)) {
            (Some((from, a)), Some((to, b))) => {
                a + (b - a) * (i - from) as f64 / (to - from) as f64
            }
            (Some((_, only)), None) | (None, Some((_, only))) => *only,
            // The sun never rises that high.
            (None, None) => 50.0,
        };
        if it.precipitation >= RAINS {
            100.0
        } else {
            clouds
        }
    });
    hours.collect()
}

/// The time and the values in one line. What is calculated is still 0.
fn read_hour(line: &str, columns: &[Column]) -> Result<(NaiveDateTime, [f64; VALUES]), String> {
    let mut fields = line.split(',');
    let time = fields.next().unwrap_or_default();
    let time = NaiveDateTime::parse_from_str(time, "%Y-%m-%dT%H:%M")
        .map_err(|_| format!("\"{time}\" is not a time such as 2019-01-01T00:00"))?;
    let mut values = [0.0; VALUES];
    for (value, Column { name, min, max }) in values.iter_mut().zip(columns) {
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

/// The years that [`add_year`] added.
static ADDED: RwLock<BTreeMap<Id, &'static WeatherYear>> = RwLock::new(BTreeMap::new());

/// Lets buildings have `year` too, until the program ends. It is only for comparing the engine
/// with other programs, which bring their own weather. A year of the program with the same id
/// comes first.
pub fn add_year(id: Id, year: WeatherYear) {
    let mut added = ADDED.write().unwrap_or_else(PoisonError::into_inner);
    // Whoever has found the old one may keep it, so it is never freed.
    added.insert(id, Box::leak(Box::new(year)));
}

/// The year with this id: one that comes with the program, or one that was added.
pub fn find(id: &Id) -> Option<&'static WeatherYear> {
    years().get(id).or_else(|| {
        let added = ADDED.read().unwrap_or_else(PoisonError::into_inner);
        added.get(id).copied()
    })
}
