//! The newest of many things, for people to look at.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

/// Keeps the last ones that were added. Its clones share them.
#[derive(Debug)]
pub struct Last<T>(Arc<Mutex<Kept<T>>>);

#[derive(Debug)]
struct Kept<T> {
    most: usize,
    kept: VecDeque<T>,
    /// How many there have ever been.
    count: u64,
}

impl<T> Clone for Last<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: Clone> Last<T> {
    /// Keeps `most` of them.
    pub fn new(most: usize) -> Self {
        Self(Arc::new(Mutex::new(Kept {
            most,
            kept: VecDeque::with_capacity(most),
            count: 0,
        })))
    }

    /// Those that are kept of what came after the first `count`, and how many there have
    /// ever been. Whoever knows more than there have been knows those of an earlier program,
    /// and gets them all.
    pub fn since(&self, count: u64) -> (Vec<T>, u64) {
        let last = self.lock();
        let new = last.count.checked_sub(count).unwrap_or(last.count);
        let new = usize::try_from(new).unwrap_or(usize::MAX);
        let known = last.kept.len().saturating_sub(new);
        (last.kept.iter().skip(known).cloned().collect(), last.count)
    }

    pub fn add(&self, it: T) {
        let mut last = self.lock();
        if last.kept.len() == last.most {
            last.kept.pop_front();
        }
        last.kept.push_back(it);
        last.count += 1;
    }

    fn lock(&self) -> MutexGuard<'_, Kept<T>> {
        self.0.lock().expect("nothing panics with the lock")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_ones_are_kept_and_each_is_told_once() {
        let last = Last::new(200);
        for number in 0..3 {
            last.add(number);
        }
        assert_eq!(last.since(0), (vec![0, 1, 2], 3));
        assert_eq!(last.since(2), (vec![2], 3));
        assert_eq!(last.since(3), (vec![], 3));
        assert_eq!(last.since(50), (vec![0, 1, 2], 3), "from another program");

        for number in 3..1000 {
            last.add(number);
        }
        let (numbers, count) = last.since(3);
        assert_eq!((numbers.len(), count), (200, 1000));
        assert_eq!(numbers.last(), Some(&999));
    }
}
