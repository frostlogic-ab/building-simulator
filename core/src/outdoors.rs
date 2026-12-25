//! The weather outdoors now: real, or with a temperature that a person has set.
//!
//! A temperature that is set by hand wins over the real weather until it is let go. The
//! rest of the weather stays real. Without real weather, the sky is clear over a building
//! with a location, and there is no sun on any other.

use chrono::NaiveDateTime;

use crate::clock::Moment;
use crate::model::moment::{Owner, Restoring, SavedMoment, stored};
use crate::model::values::Value;
use crate::model::weather::RealWeather;
use crate::model::{Building, Id, OUTDOOR};
use crate::physics::sun::Sunshine;
use crate::physics::weather::Weather;

/// The setting that the outdoor temperature starts from when it is set by hand.
pub const OUTDOOR_TEMPERATURE: &str = "outdoor-temperature";

/// The simulated seconds that the weather takes from one to the other, when a person
/// changes between by hand and real. It is slow enough for the equipment to follow.
pub const SWITCH_TIME: f64 = 600.0;

/// What decides over the weather, and the weather now.
#[derive(Clone, Debug)]
pub struct Outdoors {
    /// The temperature that is set by hand, in °C. Without real weather there always is
    /// one.
    by_hand: Option<f64>,
    now: Weather,
    on_the_way: Option<OnTheWay>,
}

stored!(Outdoors: by_hand, now, on_the_way);

/// From the weather before a switch to the weather after it.
#[derive(Clone, Debug)]
struct OnTheWay {
    from: Weather,
    since: Moment,
}

stored!(OnTheWay: from, since);

/// The names of what a saved moment has of the weather.
const STATE: &str = "weather";
const REAL: &str = "real weather";

impl Outdoors {
    /// The weather when `building` starts.
    pub fn new(building: &Building) -> Self {
        let time = building.start();
        let by_hand = match (
            building.weather(),
            building.settings()[OUTDOOR_TEMPERATURE].value,
        ) {
            (Some(_), _) => None,
            (None, Value::Number(temperature)) => Some(temperature),
            (None, Value::Switch(_)) => unreachable!("the building is checked"),
        };
        let mut outdoors = Self {
            by_hand,
            now: Weather::by_hand(time, 0.0),
            on_the_way: None,
        };
        outdoors.now = outdoors.goal(building, time);
        outdoors
    }

    pub(crate) fn save_in(&self, building: &Building, moment: &mut SavedMoment) {
        let outdoors = outdoors();
        let owner = Owner::Place(&outdoors);
        moment.put_value(owner, STATE.to_owned(), self);
        // So that it is known when the building has other weather.
        moment.put_value(owner, REAL.to_owned(), &real_weather(building));
    }

    /// The weather of a saved moment, which `at` is the time of. If the building has other
    /// real weather by now, it moves there from that of the moment, as when a person
    /// changes it in a run.
    pub(crate) fn restored(building: &Building, saved: &mut Restoring, at: Moment) -> Self {
        let id = outdoors();
        let owner = Owner::Place(&id);
        let normal = Self::new(building);
        let state = saved.read::<Self>(owner, STATE);
        let real = saved.read::<Option<RealWeather>>(owner, REAL);
        let (Some(mut outdoors), Some(before)) = (state, real) else {
            saved.has_other_weather();
            return normal;
        };
        if !outdoors.is_possible(before.is_some()) {
            saved.has_other_weather();
            return normal;
        }
        if before != real_weather(building) {
            saved.has_other_weather();
            let by_hand = match building.weather() {
                // What was set in the place of other real weather stays.
                Some(_) => outdoors.by_hand.filter(|_| before.is_some()),
                None => normal.by_hand,
            };
            outdoors.switch(at, by_hand);
        }
        outdoors
    }

    /// Whether a building can have it. Anything can be in a file.
    fn is_possible(&self, is_real: bool) -> bool {
        let spec = Building::setting_specs()
            .into_iter()
            .find(|it| it.id.as_str() == OUTDOOR_TEMPERATURE)
            .expect("every building has an outdoor temperature");
        let from = self.on_the_way.as_ref().map(|it| it.from.temperature);
        let mut temperatures = [self.by_hand, Some(self.now.temperature), from]
            .into_iter()
            .flatten();
        (is_real || self.by_hand.is_some())
            && temperatures.all(|it| spec.kind.problem_with(Value::Number(it)).is_none())
    }

    pub fn now(&self) -> &Weather {
        &self.now
    }

    /// The temperature that is set by hand, in °C. `None` when it follows the real
    /// weather.
    pub fn by_hand(&self) -> Option<f64> {
        self.by_hand
    }

    /// The temperature that is asked for, or that it is, in °C.
    pub fn temperature(&self) -> f64 {
        self.by_hand.unwrap_or(self.now.temperature)
    }

    /// Sets the temperature by hand. It moves there during [`SWITCH_TIME`], but is there at
    /// once when there is no real weather, and none on its way out.
    pub fn set_by_hand(&mut self, at: Moment, building: &Building, temperature: f64) {
        if building.weather().is_none() && self.on_the_way.is_none() {
            self.by_hand = Some(temperature);
            self.now = self.goal(building, at.date_time());
        } else {
            self.switch(at, Some(temperature));
        }
    }

    /// Begins to move from the weather now to that of the building, with the temperature
    /// that is set `by_hand` if there is one. Call it after every change of the building's
    /// weather, or that jumps.
    pub fn switch(&mut self, at: Moment, by_hand: Option<f64>) {
        self.by_hand = by_hand;
        self.on_the_way = Some(OnTheWay {
            from: self.now,
            since: at,
        });
    }

    /// Moves on to `at`.
    pub fn step(&mut self, at: Moment, building: &Building) {
        self.now = self.goal(building, at.date_time());
        if let Some(OnTheWay { from, since }) = &self.on_the_way {
            let share = (at.seconds() - since.seconds()) / SWITCH_TIME;
            if share < 1.0 {
                // It starts and ends slowly.
                let share = share * share * (3.0 - 2.0 * share);
                self.now = from.towards(&self.now, share);
            } else {
                self.on_the_way = None;
            }
        }
    }

    /// The weather when nothing is on the way.
    fn goal(&self, building: &Building, time: NaiveDateTime) -> Weather {
        let real = building.weather();
        let real = real.map(|it| it.at(time, building.start().date()));
        match (real, self.by_hand) {
            (Some(real), None) => real,
            // The snow that lies there fell in other weather.
            (Some(real), Some(temperature)) => Weather {
                temperature,
                snow_depth: Weather::usual_snow_depth(temperature),
                ..real
            },
            (None, Some(temperature)) => by_hand(building, time, temperature),
            (None, None) => unreachable!("without real weather, it is set by hand"),
        }
    }
}

/// The real weather of the building, with the day that it begins on.
fn real_weather(building: &Building) -> Option<RealWeather> {
    let start = building.start().date();
    building.weather().map(|it| RealWeather {
        since: Some(it.since.unwrap_or(start)),
        ..it.clone()
    })
}

fn outdoors() -> Id {
    Id::try_from(OUTDOOR.to_owned()).expect("a valid id")
}

/// The weather when there is no real weather.
fn by_hand(building: &Building, time: NaiveDateTime, temperature: f64) -> Weather {
    let weather = Weather::by_hand(time, temperature);
    let Some(location) = building.location() else {
        return weather;
    };
    let sky = Sunshine::clear(location, time);
    Weather {
        global_sun: sky.on_the_ground(),
        direct_sun: sky.direct,
        diffuse_sun: sky.diffuse,
        // Nothing falls from a clear sky.
        clouds: 0.0,
        precipitation: 0.0,
        ..weather
    }
}
