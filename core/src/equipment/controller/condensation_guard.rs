use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};
use crate::physics::air_content::dew_point;

/// The dew point is reported in so many steps for each °C, like what the sensors measure. Every
/// protocol then tells others the same number.
const STEPS: f64 = 10.0;

/// Works out the dew point of a room, and says when a cold surface in it comes too near to that.
///
/// A surface stays a little warmer than the water that cools it, so with water that is warm enough
/// nothing can happen.
/// Someone else must say how cold that is, because the water behind a shut valve gets as warm as
/// the room. The surface itself is watched too, for the water can be colder than that.
///
/// A surface also gets warm again when the cooling stops, so that alone does not say that it can
/// go on. It must wait until the air is dry enough for the coldest that the surface was, or,
/// because the water can be warmer by then, try again after some time.
pub struct CondensationGuard {
    temperature: Id,
    humidity: Id,
    surface: Id,
    water: Option<Id>,
    dew_point: Id,
    blocked: Id,
    stop_within: f64,
    start_beyond: f64,
    retry_after: f64,
    /// How much warmer than the water a surface always is, in K.
    above_water: f64,
    /// `None` while the surface is warm enough.
    stopped: Option<Stopped>,
}

struct Stopped {
    /// The coldest that the surface has been since then, in °C.
    coldest: f64,
    /// How long ago that was, in s.
    since: f64,
}

impl CondensationGuard {
    pub fn new(function: &Function) -> Self {
        Self {
            temperature: function.read("temperature"),
            humidity: function.read("humidity"),
            surface: function.read("surface"),
            water: function.read_if_any("water"),
            dew_point: function.write("dew-point"),
            blocked: function.write("blocked"),
            stop_within: function.value("stop-within"),
            start_beyond: function.value("start-beyond"),
            retry_after: function.value("retry-after"),
            above_water: function.value_if_any("above-water").unwrap_or(0.0),
            stopped: None,
        }
    }
}

keep!(CondensationGuard: stopped);
stored!(Stopped: coldest, since);

impl Logic for CondensationGuard {
    fn restart(&mut self) {
        self.stopped = None;
    }

    fn run(&mut self, unit: &mut Unit) {
        let humidity = unit.number(&self.humidity) / 100.0;
        let dew_point = dew_point(unit.number(&self.temperature), humidity);
        let dew_point = (dew_point * STEPS).round() / STEPS;
        let surface = unit.number(&self.surface);
        let water = self.water.as_ref();
        let water = water.map_or(f64::INFINITY, |it| unit.number(it) + self.above_water);
        let (stop_at, start_at) = (dew_point + self.stop_within, dew_point + self.start_beyond);
        self.stopped = match self.stopped.take() {
            None => (surface.min(water) < stop_at).then_some(Stopped {
                coldest: surface,
                since: 0.0,
            }),
            Some(it) => {
                let coldest = it.coldest.min(surface);
                let since = it.since + unit.interval;
                let is_dry = coldest >= start_at;
                let tries = since >= self.retry_after && surface >= start_at;
                (water < start_at || (!is_dry && !tries)).then_some(Stopped { coldest, since })
            }
        };
        unit.report_number(&self.dew_point, dew_point);
        unit.report(&self.blocked, self.stopped.is_some());
    }
}
