//! What other threads may do with a running clock.

use std::collections::BTreeMap;
use std::mem;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use super::pace::{Mode, Pace};
use super::{Moment, wall_time};

/// Steers a clock from any thread.
pub struct Control<C> {
    shared: Arc<Shared<C>>,
}

/// What a clock is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub mode: Mode,
    pub now: Moment,
    /// Simulated seconds for each real second, measured over the last two
    /// seconds. `None` right after a change of mode, when there is nothing to
    /// measure yet.
    pub true_speed: Option<f64>,
    /// Who the next step is waiting for.
    pub held_by: Vec<String>,
}

impl<C> Control<C> {
    pub(super) fn new(shared: Arc<Shared<C>>) -> Self {
        Self { shared }
    }

    /// Sends a command, and returns its arrival number.
    ///
    /// Commands are applied between two steps, in the order of their numbers. A
    /// command sent during a step is applied before the next one. While the clock
    /// is paused or held, commands are applied at once.
    pub fn send(&self, command: C) -> u64 {
        self.shared.change(|state| {
            state.arrivals += 1;
            state.commands.push((state.arrivals, command));
            state.arrivals
        })
    }

    /// Takes effect after the step that is being taken, if any.
    pub fn set_mode(&self, mode: Mode) {
        self.shared
            .change(|state| state.pace.set_mode(mode, wall_time()));
    }

    /// Holds the clock where it is, or after the step that is being taken, until the [`Hold`] is moved or dropped.
    /// `name` says who the clock is waiting for.
    pub fn hold(&self, name: impl Into<String>) -> Hold<C> {
        let name = name.into();
        let id = self.shared.change(|state| {
            state.holds_made += 1;
            let until = state.now.step();
            state.holds.insert(state.holds_made, Held { name, until });
            state.holds_made
        });
        Hold {
            id,
            shared: Arc::clone(&self.shared),
        }
    }

    pub fn status(&self) -> Status {
        let state = self.shared.lock();
        Status {
            mode: state.pace.mode(),
            now: state.now,
            true_speed: state.pace.true_speed(wall_time()),
            held_by: state.holding().map(|it| it.name.clone()).collect(),
        }
    }

    /// Whether the run has ended for good.
    pub fn has_ended(&self) -> bool {
        self.shared.lock().stopped
    }

    /// Ends the run for good, after the step that is being taken, if any.
    pub fn stop(&self) {
        self.shared.stop();
    }
}

impl<C> Clone for Control<C> {
    fn clone(&self) -> Self {
        Self::new(Arc::clone(&self.shared))
    }
}

/// Makes the clock wait for someone, in every mode.
///
/// The holder does its work while the clock stands still, and then says how far
/// the clock may run before it has to wait again. Dropping the hold lets go.
pub struct Hold<C> {
    id: u64,
    shared: Arc<Shared<C>>,
}

impl<C> Hold<C> {
    /// Lets the clock run until `step` steps have been taken since the start,
    /// and holds it there.
    pub fn run_until(&self, step: u64) {
        self.shared.change(|state| {
            if let Some(held) = state.holds.get_mut(&self.id) {
                held.until = step;
            }
        });
    }

    /// Waits until the clock has come to where this hold stops it. `None` when
    /// the clock has ended.
    pub fn wait(&self) -> Option<Moment> {
        let mut state = self.shared.lock();
        loop {
            if state.stopped {
                return None;
            }
            let until = state.holds.get(&self.id)?.until;
            if state.now.step() >= until && !state.stepping {
                return Some(state.now);
            }
            state = self.shared.wait(state);
        }
    }

    /// As [`Self::wait`], for `time` in real time at most.
    pub fn wait_at_most(&self, time: Duration) -> Waited {
        let deadline = wall_time() + time;
        let mut state = self.shared.lock();
        loop {
            let Some(held) = state.holds.get(&self.id).filter(|_| !state.stopped) else {
                return Waited::Ended;
            };
            if state.now.step() >= held.until && !state.stepping {
                return Waited::Here(state.now);
            }
            let left = deadline.saturating_duration_since(wall_time());
            if left.is_zero() {
                return Waited::NotYet;
            }
            let waited = self.shared.changed.wait_timeout(state, left);
            state = waited.expect(NOT_POISONED).0;
        }
    }
}

impl<C> Drop for Hold<C> {
    fn drop(&mut self) {
        self.shared.change(|state| state.holds.remove(&self.id));
    }
}

/// Where the clock is when someone has waited for it for a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Waited {
    /// It stands still where the hold stops it.
    Here(Moment),
    /// It is still on its way, or paused.
    NotYet,
    /// The run has ended.
    Ended,
}

/// What the clock and its controls share.
pub struct Shared<C> {
    state: Mutex<State<C>>,
    /// Something happened that the clock or a holder may be waiting for.
    changed: Condvar,
}

struct State<C> {
    now: Moment,
    /// A step is being taken.
    stepping: bool,
    stopped: bool,
    pace: Pace,
    /// Commands with their arrival numbers, in that order.
    commands: Vec<(u64, C)>,
    /// The number of commands that ever arrived.
    arrivals: u64,
    holds: BTreeMap<u64, Held>,
    /// The number of holds that were ever made.
    holds_made: u64,
}

struct Held {
    name: String,
    /// The clock may take steps until it has taken this many.
    until: u64,
}

/// What the clock does before it looks at its orders again.
pub struct Turn<C> {
    pub now: Moment,
    pub commands: Vec<(u64, C)>,
    /// Whether to take a step after the commands.
    pub takes_step: bool,
}

impl<C> State<C> {
    /// Everyone who does not allow the next step.
    fn holding(&self) -> impl Iterator<Item = &Held> {
        let step = self.now.step();
        self.holds.values().filter(move |it| it.until <= step)
    }

    /// The real time until the next step. `None` when the clock is paused or held.
    fn time_to_step(&self) -> Option<Duration> {
        let due = self.pace.due()?;
        let held = self.holding().next().is_some();
        (!held).then(|| due.saturating_duration_since(wall_time()))
    }
}

impl<C> Shared<C> {
    pub fn new(now: Moment) -> Self {
        Self {
            state: Mutex::new(State {
                now,
                stepping: false,
                stopped: false,
                pace: Pace::new(Mode::Paused, wall_time()),
                commands: Vec::new(),
                arrivals: 0,
                holds: BTreeMap::new(),
                holds_made: 0,
            }),
            changed: Condvar::new(),
        }
    }

    /// Waits until there are commands to apply or a step to take. `None` when
    /// `last_step` steps have been taken or the clock was stopped.
    pub fn next_turn(&self, last_step: u64) -> Option<Turn<C>> {
        let mut state = self.lock();
        loop {
            if state.stopped || state.now.step() >= last_step {
                return None;
            }
            let time_to_step = state.time_to_step();
            let takes_step = time_to_step == Some(Duration::ZERO);
            if takes_step || !state.commands.is_empty() {
                state.stepping = takes_step;
                return Some(Turn {
                    now: state.now,
                    commands: mem::take(&mut state.commands),
                    takes_step,
                });
            }
            state = match time_to_step {
                Some(time) => {
                    let waited = self.changed.wait_timeout(state, time);
                    waited.expect(NOT_POISONED).0
                }
                None => self.wait(state),
            };
        }
    }

    pub fn step_taken(&self) {
        let mut state = self.lock();
        state.now = state.now.next();
        state.stepping = false;
        state.pace.step_taken(wall_time());
        let someone_waits = state.holding().next().is_some();
        drop(state);
        if someone_waits {
            self.changed.notify_all();
        }
    }

    pub fn stop(&self) {
        self.change(|state| state.stopped = true);
    }

    fn change<T>(&self, change: impl FnOnce(&mut State<C>) -> T) -> T {
        let result = change(&mut self.lock());
        self.changed.notify_all();
        result
    }

    fn lock(&self) -> MutexGuard<'_, State<C>> {
        self.state.lock().expect(NOT_POISONED)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State<C>>) -> MutexGuard<'a, State<C>> {
        self.changed.wait(state).expect(NOT_POISONED)
    }
}

const NOT_POISONED: &str = "nothing panics while it has the lock";
