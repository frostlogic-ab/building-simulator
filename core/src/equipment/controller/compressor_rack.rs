use super::steering::{Steering, Tuned};
use super::{COMPRESSORS, Logic, MOST_COMPRESSORS, OTHERS, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Holds the pressure before several compressors that work side by side.
///
/// The first one has a variable speed, and a PI controller moves it. The others are on or off.
/// When the first one gives all that it can and the pressure is still too high, another one
/// starts, and the first one slows down by as much as that gives. The other way round, one
/// stops, and the first one speeds up. So the sum hardly jumps. Only one starts or stops at a
/// time, and the next one waits. It also waits after one of another rack, so that their
/// starting currents do not add up. When the pressure falls far too low, they stop at once.
///
/// One that a protection or a person has taken over does not count. The next one takes its
/// place.
pub struct CompressorRack {
    measured: Id,
    setpoint: Id,
    only_when: Option<Id>,
    /// The first one has the variable speed.
    compressors: Vec<Id>,
    /// Those that another function moves.
    others: Vec<Id>,
    running: Id,
    ready: Option<Id>,
    /// In bar.
    start_above: f64,
    stop_below: f64,
    /// Times in s.
    first_wait: f64,
    wait: f64,
    /// In %.
    lowest_speed: f64,
    step: f64,
    tuned: Tuned,

    /// The seconds since it may work.
    allowed_for: f64,
    /// The seconds since a compressor started or stopped, also one of the others.
    since_change: f64,
    /// Which of the others are asked to turn.
    others_on: [bool; MOST_COMPRESSORS],
    /// Which compressors it asks for.
    is_on: [bool; MOST_COMPRESSORS],
    /// `None` while the first one is off.
    steering: Option<Steering>,
}

impl CompressorRack {
    pub fn new(function: &Function) -> Self {
        let compressors = COMPRESSORS
            .iter()
            .filter_map(|it| function.write_if_any(it));
        let compressors: Vec<_> = compressors.collect();
        let others = OTHERS.iter().filter_map(|it| function.read_if_any(it));
        let others: Vec<_> = others.collect();
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            only_when: function.read_if_any("only-when"),
            running: function.write("running"),
            ready: function.write_if_any("ready"),
            start_above: function.value("start-above"),
            stop_below: function.value("stop-below"),
            first_wait: function.value("first-wait"),
            wait: function.value("wait"),
            lowest_speed: function.value("lowest-speed"),
            step: function.value("step"),
            tuned: Tuned {
                gain: function.value("gain"),
                integral_time: function.value("integral-time"),
            },
            allowed_for: 0.0,
            since_change: 0.0,
            others_on: [false; MOST_COMPRESSORS],
            others,
            is_on: [false; MOST_COMPRESSORS],
            compressors,
            steering: None,
        }
    }

    fn stop_all(&mut self) {
        self.allowed_for = 0.0;
        self.is_on.fill(false);
        self.steering = None;
    }

    /// `error` is how much too high the pressure is, in bar.
    fn follow(&mut self, unit: &Unit, error: f64) {
        for (is_on, compressor) in self.is_on.iter_mut().zip(&self.compressors) {
            *is_on &= unit.is_free(compressor);
        }
        let ends = (self.lowest_speed, 100.0);
        let steering = self.steering.filter(|_| self.is_on[0]);
        self.steering = steering.map(|it| it.next(error, unit.interval, self.tuned, ends));

        // The compressors are about to empty what they draw from. The next pressure tells whether
        // it was enough.
        if error < -self.stop_below
            && let Some(last) = self.is_on.iter().rposition(|it| *it)
        {
            self.is_on[last] = false;
            self.since_change = 0.0;
            return;
        }
        if self.allowed_for < self.first_wait || self.since_change < self.wait {
            return;
        }
        let speed = self.steering.map(|it| it.output);
        let gives_all = speed.is_none_or(|it| it >= 100.0);
        let gives_least = speed.is_none_or(|it| it <= self.lowest_speed);
        let others = self.is_on.iter().skip(1).filter(|it| **it).count();
        let shift = if error > self.start_above && gives_all {
            let mut all = self.compressors.iter().zip(&self.is_on);
            let next = all.position(|(it, is_on)| !is_on && unit.is_free(it));
            let Some(next) = next else {
                return;
            };
            self.is_on[next] = true;
            if next == 0 {
                self.steering = Some(Steering::from(self.lowest_speed, error));
                0.0
            } else {
                -self.step
            }
        } else if error < -self.start_above && gives_least && others > 0 {
            let last = self.is_on.iter().rposition(|it| *it);
            self.is_on[last.expect("one is on")] = false;
            self.step
        } else {
            return;
        };
        self.since_change = 0.0;
        if let Some(it) = &mut self.steering {
            it.output = (it.output + shift).clamp(ends.0, ends.1);
        }
    }
}

keep!(CompressorRack: allowed_for, since_change, others_on, is_on, steering);

impl Logic for CompressorRack {
    fn restart(&mut self) {
        self.stop_all();
        self.since_change = 0.0;
    }

    fn run(&mut self, unit: &mut Unit) {
        self.since_change += unit.interval;
        let mut others_on = [false; MOST_COMPRESSORS];
        for (is_on, other) in others_on.iter_mut().zip(&self.others) {
            *is_on = unit.is_asked(other);
        }
        if others_on != self.others_on {
            self.others_on = others_on;
            self.since_change = 0.0;
        }
        let may_work = self.only_when.as_ref().is_none_or(|it| unit.is_on(it));
        if may_work {
            self.allowed_for += unit.interval;
            let error = unit.number(&self.measured) - unit.number(&self.setpoint);
            self.follow(unit, error);
        } else {
            self.stop_all();
        }
        for (index, (compressor, is_on)) in self.compressors.iter().zip(&self.is_on).enumerate() {
            let speed = match self.steering {
                _ if !is_on => 0.0,
                Some(steering) if index == 0 => steering.output,
                _ => 100.0,
            };
            unit.command(compressor, speed);
        }
        let turns = self.compressors.iter().any(|it| unit.number(it) > 0.0);
        unit.report(&self.running, turns);
        if let Some(ready) = &self.ready {
            let has_one = self.compressors.iter().any(|it| unit.is_free(it));
            unit.report(ready, may_work && has_one);
        }
    }
}
