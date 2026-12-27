//! Which real weather a building has.

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;
use crate::physics::weather::{Weather, WeatherYear, find, years};

/// Real weather from a year that comes with the program. The time of day is always that
/// of the building.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RealWeather {
    /// The place and the year, for example `stockholm-2019`.
    pub year: Id,
    /// The day of that year that the weather begins with, for example `2019-01-14`.
    /// After the last day of the year comes the first.
    pub from: NaiveDate,
    /// The simulated day that gets the weather of `from`. Without it, the day that the
    /// run starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<NaiveDate>,
}

impl RealWeather {
    /// Why there is no such weather. `None` when there is.
    pub(super) fn problem(&self) -> Option<(&'static str, String)> {
        let Some(year) = find(&self.year) else {
            let known: Vec<_> = years().keys().map(Id::as_str).collect();
            let known = known.join(", ");
            let message = format!("there is no weather \"{}\". Known: {known}", self.year);
            return Some(("year", message));
        };
        // The same as for the start of a run.
        if let Some(since) = self.since
            && !(1900..=2200).contains(&since.year())
        {
            return Some(("since", "the year must be from 1900 to 2200".to_owned()));
        }
        let (first, last) = (year.first_day(), year.last_day());
        (!(first..=last).contains(&self.from)).then(|| {
            let message = format!("must be from {first} to {last}, not {}", self.from);
            ("from", message)
        })
    }

    fn year(&self) -> &'static WeatherYear {
        find(&self.year).expect("the building is checked")
    }

    /// The weather at the simulated `time`, in a run that starts on the day `start`.
    pub(crate) fn at(&self, time: NaiveDateTime, start: NaiveDate) -> Weather {
        self.year()
            .at(time + (self.from - self.since.unwrap_or(start)))
    }
}
