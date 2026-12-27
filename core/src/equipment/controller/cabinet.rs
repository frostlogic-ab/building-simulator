use super::superheat::{Opening, State};
use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::{keep, stored};

/// Runs one refrigerated cabinet, or the cooler of one cold room, all by itself: its expansion
/// valve, its fans, its lights and its defrosts, with an alarm for warm air and one for
/// broken sensors.
pub struct Cabinet {
    // What it reads.
    air: Id,
    setpoint: Id,
    coil: Id,
    gas: Id,
    evaporating: Id,
    interval: Id,
    by_need: Id,
    on: Id,
    lights_on: Option<Id>,
    compressor_speed: Option<Id>,

    // What it moves and reports.
    valve: Id,
    fan: Id,
    lights: Option<Id>,
    blind: Option<Id>,
    heater: Option<Id>,
    compressor: Option<Id>,
    cooling: Id,
    defrost: Id,
    start: Id,
    high_alarm: Id,
    sensor_alarm: Id,

    // How it is tuned. Temperatures in °C and K, times in s.
    opening: Opening,
    band: f64,
    end_above: f64,
    longest: f64,
    drip_time: f64,
    /// In h.
    full_cooling: f64,
    colder_by: f64,
    longest_wait: f64,
    alarm_above: f64,
    alarm_delay: f64,
    recovery: f64,
    /// In %.
    stopped_below: f64,

    // What it remembers.
    is_cooling: bool,
    /// The share of the time in which it cooled lately, from 0 to 1.
    usual: f64,
    /// The seconds since it began to cool or to rest by the clock, without an air sensor.
    by_clock: f64,
    /// `None` while the valve is shut.
    state: Option<State>,
    /// The seconds since the last defrost began.
    since: f64,
    /// How long the valve has been open since then, in s. Half open counts half.
    cooled: f64,
    /// `None` while there is no defrost.
    phase: Option<Phase>,
    /// The seconds since the last defrost was over.
    recovers: f64,
    /// The seconds that the air has been too warm.
    too_warm: f64,
    is_too_warm: bool,
}

/// A part of a defrost.
struct Phase {
    /// `MELTING`, `DRIPPING` or `CHILLING`.
    number: f64,
    /// The seconds that it has taken.
    lasted: f64,
}

/// What the status of the defrost says, by the place in the list of its states.
const NONE: f64 = 1.0;
/// The refrigerant rests, and the heater is on if there is one.
const MELTING: f64 = 2.0;
/// The heater is off again, and the water runs off.
const DRIPPING: f64 = 3.0;
/// The coil gets cold again before the fans start.
const CHILLING: f64 = 4.0;
/// How many states there are.
pub const DEFROST_STATES: f64 = CHILLING;

/// The seconds in an hour and in a day.
const HOUR: f64 = 3600.0;
const DAY: f64 = 24.0 * HOUR;

/// Without an air sensor it cools once in this time, in s. Assumption: short enough for the air
/// to stay about the same.
const CYCLE: f64 = 1200.0;

/// A sensor whose wire is broken shows an end of its range. So near to that, as a share of the
/// range, it counts as broken.
const AT_THE_END: f64 = 0.01;

impl Phase {
    fn new(number: f64) -> Self {
        Self {
            number,
            lasted: 0.0,
        }
    }

    fn is(&self, number: f64) -> bool {
        self.number == number
    }
}

impl Cabinet {
    pub fn new(function: &Function) -> Self {
        Self {
            air: function.read("air"),
            setpoint: function.read("setpoint"),
            coil: function.read("coil"),
            gas: function.read("gas"),
            evaporating: function.read("evaporating"),
            interval: function.read("defrost-interval"),
            by_need: function.read("defrost-by-need"),
            on: function.read("on"),
            lights_on: function.read_if_any("lights-on"),
            compressor_speed: function.read_if_any("compressor-speed"),
            valve: function.write("valve"),
            fan: function.write("fan"),
            lights: function.write_if_any("lights"),
            blind: function.write_if_any("blind"),
            heater: function.write_if_any("heater"),
            compressor: function.write_if_any("compressor"),
            cooling: function.write("cooling"),
            defrost: function.write("defrost"),
            start: function.write("start"),
            high_alarm: function.write("high-alarm"),
            sensor_alarm: function.write("sensor-alarm"),
            opening: Opening::new(function),
            band: function.value("band"),
            end_above: function.value("end-above"),
            longest: function.value("longest"),
            drip_time: function.value("drip-time"),
            full_cooling: function.value("full-cooling"),
            colder_by: function.value("colder-by"),
            longest_wait: function.value("longest-wait"),
            alarm_above: function.value("alarm-above"),
            alarm_delay: function.value("alarm-delay"),
            recovery: function.value("recovery-time"),
            stopped_below: function.value_if_any("stopped-below").unwrap_or(0.0),
            is_cooling: false,
            usual: 0.5,
            by_clock: 0.0,
            state: None,
            since: 0.0,
            cooled: 0.0,
            phase: None,
            recovers: f64::INFINITY,
            too_warm: 0.0,
            is_too_warm: false,
        }
    }

    /// Goes on with the defrost, or starts one when it is time, when there is a need or when
    /// someone asks. While there is one, nobody can start another.
    fn follow_defrost(&mut self, unit: &Unit, is_asked: bool) {
        let Some(phase) = &mut self.phase else {
            let interval = unit.number(&self.interval) * HOUR;
            let is_time = if unit.is_on(&self.by_need) {
                self.cooled >= self.full_cooling * HOUR
            } else {
                interval > 0.0 && self.since >= interval
            };
            if is_time || is_asked {
                self.since = 0.0;
                self.cooled = 0.0;
                self.phase = Some(Phase::new(MELTING));
            }
            return;
        };
        phase.lasted += unit.interval;
        // Without a coil sensor, only the time ends a phase.
        let coil = (!is_broken(unit, &self.coil)).then(|| unit.number(&self.coil));
        let air = (!is_broken(unit, &self.air)).then(|| unit.number(&self.air));
        let next = if phase.is(MELTING) {
            let is_warm = coil.is_some_and(|it| it > self.end_above);
            (is_warm || phase.lasted >= self.longest).then(|| Some(Phase::new(DRIPPING)))
        } else if phase.is(DRIPPING) {
            // The fans of a cabinet without a heater never stopped.
            let then = self.heater.is_some().then(|| Phase::new(CHILLING));
            (phase.lasted >= self.drip_time).then_some(then)
        } else {
            let is_cold = coil
                .zip(air)
                .is_some_and(|(it, air)| it < air - self.colder_by);
            (is_cold || phase.lasted >= self.longest_wait).then_some(None)
        };
        if let Some(next) = next {
            self.phase = next;
            if self.phase.is_none() {
                self.recovers = 0.0;
            }
        }
    }

    /// Whether to cool while there is no defrost.
    fn follow_temperature(&mut self, unit: &Unit) {
        if is_broken(unit, &self.air) {
            // As much of the time as before.
            self.by_clock = (self.by_clock + unit.interval) % CYCLE;
            self.is_cooling = self.by_clock < self.usual * CYCLE;
            return;
        }
        self.by_clock = 0.0;
        let too_warm = unit.number(&self.air) - unit.number(&self.setpoint);
        // Between the two limits it goes on with what it does.
        self.is_cooling = too_warm > 0.0 && (self.is_cooling || too_warm > self.band);
        let now = f64::from(u8::from(self.is_cooling));
        self.usual += (now - self.usual) * unit.interval / DAY;
    }

    fn valve_opening(&mut self, unit: &Unit) -> f64 {
        let compressor = self.compressor_speed.as_ref();
        let turns = compressor.is_none_or(|it| unit.number(it) >= self.stopped_below);
        if !self.is_cooling || !turns {
            self.state = None;
            return 0.0;
        }
        if is_broken(unit, &self.gas) || is_broken(unit, &self.evaporating) {
            self.state = None;
            return self.opening.at_start();
        }
        let superheat = unit.number(&self.gas) - unit.number(&self.evaporating);
        self.opening.next(&mut self.state, superheat, unit.interval)
    }

    /// Also a cabinet that is switched off has goods in it that get warm.
    fn watch_the_air(&mut self, unit: &Unit) {
        let is_known = !is_broken(unit, &self.air);
        let limit = unit.number(&self.setpoint) + self.alarm_above;
        if is_known && unit.number(&self.air) <= limit {
            self.too_warm = 0.0;
            self.is_too_warm = false;
        } else if is_known && self.phase.is_none() && self.recovers >= self.recovery {
            self.too_warm += unit.interval;
            self.is_too_warm |= self.too_warm >= self.alarm_delay;
        }
    }

    fn is_in(&self, phase: f64) -> bool {
        self.phase.as_ref().is_some_and(|it| it.is(phase))
    }
}

fn is_broken(unit: &Unit, sensor: &Id) -> bool {
    let (min, max) = unit.range(sensor);
    let end = AT_THE_END * (max - min);
    let shows = unit.number(sensor);
    shows <= min + end || shows >= max - end
}

keep!(Cabinet: is_cooling, usual, by_clock, state, since, cooled, phase, recovers, too_warm, is_too_warm);
stored!(Phase: number, lasted);

impl Logic for Cabinet {
    fn restart(&mut self) {
        // The frost is still there, so what tells how much there is, is stored.
        self.is_cooling = false;
        self.state = None;
        self.phase = None;
        self.recovers = f64::INFINITY;
        self.too_warm = 0.0;
        self.is_too_warm = false;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_asked = unit.is_on(&self.start);
        if is_asked {
            unit.take_back(&self.start);
        }
        self.since += unit.interval;
        self.recovers += unit.interval;
        self.cooled += unit.number(&self.valve) / 100.0 * unit.interval;

        let is_on = unit.is_on(&self.on);
        if is_on {
            self.follow_defrost(unit, is_asked);
        } else {
            self.phase = None;
        }
        if !is_on || self.is_in(MELTING) || self.is_in(DRIPPING) {
            self.is_cooling = false;
        } else if self.is_in(CHILLING) {
            // The air does not feel that the coil is warm, so it must be cooled anyway.
            self.is_cooling = true;
        } else {
            self.follow_temperature(unit);
        }
        self.watch_the_air(unit);

        let on = |is_on: bool| if is_on { 100.0 } else { 0.0 };
        let opening = self.valve_opening(unit);
        unit.command(&self.valve, opening);
        if let Some(compressor) = &self.compressor {
            unit.command(compressor, on(self.is_cooling));
        }
        // Fans would blow the heat of the heater, and the water, over the goods.
        let is_still = self.heater.is_some() && self.phase.is_some();
        unit.command(&self.fan, on(is_on && !is_still));
        if let Some(heater) = &self.heater {
            unit.command(heater, on(self.is_in(MELTING)));
        }
        let is_lit = self.lights_on.as_ref().is_some_and(|it| unit.is_on(it));
        if let Some(lights) = &self.lights {
            unit.command(lights, on(is_lit));
        }
        if let Some(blind) = &self.blind {
            unit.command(blind, on(!is_lit));
        }

        unit.report(&self.cooling, self.is_cooling);
        let state = self.phase.as_ref().map_or(NONE, |it| it.number);
        unit.report_number(&self.defrost, state);
        unit.report(&self.high_alarm, self.is_too_warm);
        let sensors = [&self.air, &self.coil, &self.gas, &self.evaporating];
        let has_fault = sensors.into_iter().any(|it| is_broken(unit, it));
        unit.report(&self.sensor_alarm, has_fault);
    }
}
