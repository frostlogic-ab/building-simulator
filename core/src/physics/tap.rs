//! When people use the taps of a building.

use crate::clock::STEP;
use crate::model::moment::keep;

/// How taps of one kind are used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TapUse {
    /// How many taps there are.
    pub number: usize,
    /// How often one person uses such a tap, for each hour that they are in the building.
    pub uses_per_hour: f64,
    /// How long it runs each time, in s.
    pub time: f64,
}

/// Taps of one kind in one place, for example the two basins of a toilet room.
///
/// The uses are spread out evenly: ten people who each use a tap once an hour open it
/// every six minutes. Real people come by chance, and sometimes several at once. When all
/// taps are taken, people wait.
#[derive(Clone, Debug, PartialEq)]
pub struct Taps {
    how: TapUse,
    /// The uses that nobody has begun yet. A person comes for each whole one.
    waiting: f64,
    /// How long each tap that runs will still do so, in s.
    left: Vec<f64>,
    /// Someone has opened all of them, and they stay so.
    is_held_open: bool,
}

keep!(Taps: waiting, left);

impl Taps {
    /// How many people can wait for one tap before the others give up.
    const MOST_WAITING: f64 = 5.0;

    pub fn new(how: TapUse) -> Self {
        Self {
            how,
            waiting: 0.0,
            left: Vec::new(),
            is_held_open: false,
        }
    }

    /// Takes the place of `old`. Who is at a tap there goes on.
    pub fn replace(&mut self, old: &Self) {
        self.waiting = old.waiting;
        self.left.clone_from(&old.left);
        self.left.truncate(self.how.number);
    }

    /// How many taps there are.
    pub fn number(&self) -> usize {
        self.how.number
    }

    /// Opens all of them, whoever comes, or lets the people decide again.
    pub fn hold_open(&mut self, is_held_open: bool) {
        self.is_held_open = is_held_open;
    }

    /// Goes on for one step, in which `people` use these taps. Returns how many run.
    pub fn step(&mut self, people: f64) -> usize {
        let step = STEP.as_secs_f64();
        for left in &mut self.left {
            *left -= step;
        }
        self.left.retain(|it| *it > 0.0);
        let most = Self::MOST_WAITING * self.how.number as f64;
        self.waiting += people * self.how.uses_per_hour * step / 3600.0;
        self.waiting = self.waiting.min(most);
        while self.waiting >= 1.0 && self.left.len() < self.how.number {
            self.waiting -= 1.0;
            self.left.push(self.how.time);
        }
        if self.is_held_open {
            self.how.number
        } else {
            self.left.len()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASINS: TapUse = TapUse {
        number: 2,
        uses_per_hour: 1.0,
        time: 10.0,
    };

    /// For how many seconds taps run in an hour, all of them together.
    fn seconds_in_an_hour(taps: &mut Taps, people: f64) -> f64 {
        let steps = 7200;
        (0..steps).map(|_| taps.step(people) as f64 * 0.5).sum()
    }

    #[test]
    fn taps_run_as_often_as_people_use_them() {
        let mut taps = Taps::new(BASINS);
        for people in [12.0, 24.0, 0.0] {
            let expected = people * BASINS.time;
            let found = seconds_in_an_hour(&mut taps, people);
            assert!((found - expected).abs() <= BASINS.time, "{found} s");
        }
    }

    #[test]
    fn no_more_taps_run_than_there_are() {
        let mut taps = Taps::new(BASINS);
        let most = (0..7200).map(|_| taps.step(10_000.0)).max();
        assert_eq!(most, Some(2));
        // Who waits is served in a moment, and then nobody is left.
        seconds_in_an_hour(&mut taps, 0.0);
        assert_eq!(taps.step(0.0), 0);
    }

    #[test]
    fn taps_that_are_held_open_all_run() {
        let mut taps = Taps::new(BASINS);
        taps.hold_open(true);
        assert_eq!(taps.step(0.0), 2);
        taps.hold_open(false);
        assert_eq!(taps.step(0.0), 0);
    }
}
