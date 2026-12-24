//! When the next step is due, and how fast the clock really goes.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::STEP;

/// How the clock moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// Time stands still.
    Paused,
    /// Takes one step, then pauses.
    Step,
    /// Real time.
    Live,
    /// Faster than real time.
    Fast(Speed),
    /// As fast as the computer can.
    Batch,
}

/// Simulated seconds for each real second, from 1 to 600.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Speed(f64);

impl Speed {
    pub const MAX: Self = Self(600.0);

    /// `None` when `speed` is not from 1 to 600.
    pub fn new(speed: f64) -> Option<Self> {
        (1.0..=Self::MAX.0).contains(&speed).then_some(Self(speed))
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

impl Mode {
    /// The real time from one step to the next. `None` when time stands still.
    fn interval(self) -> Option<Duration> {
        match self {
            Self::Paused => None,
            Self::Step | Self::Batch => Some(Duration::ZERO),
            Self::Live => Some(STEP),
            Self::Fast(Speed(speed)) => Some(STEP.div_f64(speed)),
        }
    }
}

/// How far the clock may fall behind and still catch up with quick steps. It
/// evens out short waits, for example for the BMS. Any longer delay is lost:
/// time has then gone slower, and the reported speed says so.
const MAX_LAG: Duration = Duration::from_millis(100);

/// The true speed is the average over this time.
const WINDOW: Duration = Duration::from_secs(2);

/// How often the speed is sampled within the window.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub struct Pace {
    mode: Mode,
    /// When the next step should be taken.
    due: Instant,
    /// Steps taken since the mode was set.
    steps: u64,
    /// When the latest step was finished.
    latest: Instant,
    /// Earlier values of `latest` and `steps`, from the start of the window on.
    samples: VecDeque<(Instant, u64)>,
}

impl Pace {
    pub fn new(mode: Mode, now: Instant) -> Self {
        Self {
            mode,
            due: now + mode.interval().unwrap_or_default(),
            steps: 0,
            latest: now,
            samples: VecDeque::from([(now, 0)]),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Asking for the mode it already has changes nothing.
    pub fn set_mode(&mut self, mode: Mode, now: Instant) {
        if mode != self.mode {
            *self = Self::new(mode, now);
        }
    }

    /// When the next step should be taken. `None` when time stands still.
    pub fn due(&self) -> Option<Instant> {
        self.mode.interval().map(|_| self.due)
    }

    pub fn step_taken(&mut self, now: Instant) {
        if self.mode == Mode::Step {
            self.mode = Mode::Paused;
        }
        self.due += self.mode.interval().unwrap_or_default();
        if let Some(earliest) = now.checked_sub(MAX_LAG) {
            self.due = self.due.max(earliest);
        }

        self.steps += 1;
        self.latest = now;
        let newest = self.samples.back().map(|&(time, _)| time);
        if newest.is_none_or(|time| now >= time + SAMPLE_INTERVAL) {
            self.samples.push_back((now, self.steps));
        }
        // The first sample is the last one from before the window.
        while self.samples.get(1).is_some_and(|it| it.0 + WINDOW <= now) {
            self.samples.pop_front();
        }
    }

    /// Simulated seconds for each real second, over the last two seconds.
    /// `None` right after a change of mode, when there is nothing to measure yet.
    pub fn true_speed(&self, now: Instant) -> Option<f64> {
        let interval = match self.mode {
            Mode::Paused | Mode::Step => return Some(0.0),
            mode => mode.interval()?,
        };
        let &(from, steps) = self.samples.front()?;
        // The time since the latest step counts only when the next one is late.
        // Otherwise the speed would swing with every step in live mode.
        let to = now
            .checked_sub(interval)
            .map_or(self.latest, |it| it.max(self.latest));
        let real = to.saturating_duration_since(from).as_secs_f64();
        let simulated = (self.steps - steps) as f64 * STEP.as_secs_f64();
        (real > 0.0).then(|| simulated / real)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    /// Any point in time will do. The tests never wait.
    #[expect(clippy::disallowed_methods)]
    fn any_time() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    /// Takes steps that each last `work` until `time` has passed, and returns
    /// when each one began.
    fn run(pace: &mut Pace, now: &mut Instant, time: Duration, work: Duration) -> Vec<Instant> {
        let end = *now + time;
        let mut begun = Vec::new();
        loop {
            *now = pace.due().expect("time does not stand still").max(*now);
            if *now >= end {
                return begun;
            }
            begun.push(*now);
            *now += work;
            pace.step_taken(*now);
        }
    }

    #[track_caller]
    fn assert_speed(pace: &Pace, now: Instant, expected: f64) {
        let speed = pace.true_speed(now).expect("a measured speed");
        assert!((speed / expected - 1.0).abs() < 0.02, "{speed}");
    }

    #[test]
    fn live_takes_two_steps_a_second_and_reports_1x_at_any_time() {
        let start = any_time();
        let mut now = start;
        let mut pace = Pace::new(Mode::Live, now);
        let begun = run(&mut pace, &mut now, ms(5_250), ms(1));
        assert_eq!(begun.len(), 10);
        assert_eq!(begun[0], start + ms(500));
        for time in (5_010..5_500).step_by(10) {
            assert_speed(&pace, start + ms(time), 1.0);
        }
    }

    #[test]
    fn fast_reaches_600x_when_the_steps_are_short_enough() {
        let mut now = any_time();
        let mut pace = Pace::new(Mode::Fast(Speed::MAX), now);
        let begun = run(&mut pace, &mut now, ms(3_000), Duration::from_micros(100));
        assert!((3_598..=3_600).contains(&begun.len()), "{}", begun.len());
        assert_speed(&pace, now, 600.0);
    }

    #[test]
    fn steps_that_take_too_long_lower_the_speed() {
        let mut now = any_time();
        let mut pace = Pace::new(Mode::Fast(Speed::MAX), now);
        // 0.5 simulated seconds in 5 ms is 100x.
        run(&mut pace, &mut now, ms(3_000), ms(5));
        assert_speed(&pace, now, 100.0);
    }

    #[test]
    fn a_short_delay_is_caught_up() {
        let start = any_time();
        let mut now = start;
        let mut pace = Pace::new(Mode::Fast(Speed(50.0)), now);
        run(&mut pace, &mut now, ms(1_000), ms(1));
        now += ms(80);
        let begun = run(&mut pace, &mut now, ms(920), ms(1));
        // 100 steps a second for 2 seconds, of which 99 before the delay.
        assert_eq!(begun.len(), 100);
    }

    #[test]
    fn a_long_delay_is_lost_and_lowers_the_speed() {
        let mut now = any_time();
        let mut pace = Pace::new(Mode::Fast(Speed(50.0)), now);
        run(&mut pace, &mut now, ms(1_000), ms(1));
        now += Duration::from_secs(10);
        assert!(pace.true_speed(now).expect("a measured speed") < 5.0);

        // Only the last 100 ms of the delay are caught up, which is 10 steps.
        let begun = run(&mut pace, &mut now, ms(1_000), ms(1));
        assert!((109..=112).contains(&begun.len()), "{}", begun.len());
        run(&mut pace, &mut now, ms(3_000), ms(1));
        assert_speed(&pace, now, 50.0);
    }

    #[test]
    fn a_new_mode_starts_a_new_measurement() {
        let mut now = any_time();
        let mut pace = Pace::new(Mode::Live, now);
        run(&mut pace, &mut now, ms(3_000), ms(1));
        pace.set_mode(Mode::Live, now);
        assert_speed(&pace, now, 1.0);
        pace.set_mode(Mode::Fast(Speed(60.0)), now);
        assert_eq!(pace.true_speed(now), None);
        run(&mut pace, &mut now, ms(500), ms(1));
        assert_speed(&pace, now, 60.0);
        pace.set_mode(Mode::Paused, now);
        assert_eq!((pace.due(), pace.true_speed(now)), (None, Some(0.0)));
    }
}
