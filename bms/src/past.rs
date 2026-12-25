//! What the BMS had in mind at earlier times.
//!
//! A simulated building can go back to an earlier moment, for example when someone leaves the
//! film view of the app. The BMS then has to go on from what it knew at that moment. With what
//! it has decided since, it would write to the building again, over what people had set there.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

/// How far back a building can go. The longest shot of a film takes ten minutes at 600x, which
/// is a little more than four days.
const KEPT: Duration = Duration::from_secs(5 * 24 * 3600);

/// The states of something, each with the time from which on it was so, the oldest first.
#[derive(Clone, Debug)]
pub struct Past<T> {
    states: VecDeque<(SystemTime, T)>,
}

impl<T> Default for Past<T> {
    fn default() -> Self {
        Self {
            states: VecDeque::new(),
        }
    }
}

impl<T: Clone + PartialEq> Past<T> {
    /// Remembers that it is like this at `now`, which is not before the last time.
    pub fn keep(&mut self, now: SystemTime, state: T) {
        match self.states.back_mut() {
            Some((at, last)) if *at == now => *last = state,
            Some((_, last)) if *last == state => {}
            _ => self.states.push_back((now, state)),
        }
        // The first one is still that of all the time until the second.
        while let Some((next, _)) = self.states.get(1)
            && now.duration_since(*next).is_ok_and(|it| it > KEPT)
        {
            self.states.pop_front();
        }
    }

    /// How it was at `now`, and forgets what came after that. `None` when nobody knows.
    pub fn go_back_to(&mut self, now: SystemTime) -> Option<T> {
        while self.states.back().is_some_and(|(at, _)| *at > now) {
            self.states.pop_back();
        }
        self.states.back().map(|(_, state)| state.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn at(hour: u32) -> SystemTime {
        SystemTime::UNIX_EPOCH + hour * HOUR
    }

    #[test]
    fn it_knows_how_something_was_at_any_time_and_forgets_what_came_later() {
        let mut past = Past::default();
        for (hour, state) in [(1, 'a'), (2, 'a'), (3, 'b'), (4, 'c'), (4, 'd')] {
            past.keep(at(hour), state);
        }
        assert_eq!(past.states.len(), 3);
        assert_eq!(past.go_back_to(at(5)), Some('d'));
        assert_eq!(past.go_back_to(at(3)), Some('b'));
        assert_eq!(past.go_back_to(at(4)), Some('b'));
        assert_eq!(past.go_back_to(at(2)), Some('a'));
        assert_eq!(past.go_back_to(at(0)), None);
        assert_eq!(past.go_back_to(at(9)), None);
    }

    #[test]
    fn it_keeps_five_days_and_what_was_so_before_them() {
        let mut past = Past::default();
        for hour in 0..200 {
            past.keep(at(hour), hour);
        }
        assert_eq!(past.clone().go_back_to(at(199 - 120)), Some(79));
        assert!(past.states.len() <= 122, "{}", past.states.len());
    }
}
