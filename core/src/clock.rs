//! Steps, speed, and waiting for the BMS and in-step software.
//!
//! Simulated time moves in steps of [`STEP`], and only in whole steps. The
//! computer's own time decides when a step is taken, never what happens in it.
//! If the computer cannot keep up, simulated time slows down.
//!
//! A [`Clock`] runs on one thread. Other threads reach it through a
//! [`Control`], and can make it wait for them with a [`Hold`]. The BMS is a
//! program of its own, and does so over a connection to [`followers`]. So does
//! your own equipment software, over the [equipment link](crate::link).

mod control;
pub mod followers;
mod moment;
mod pace;

use std::sync::Arc;
use std::time::Instant;

use chrono::NaiveDateTime;

pub use control::{Control, Hold, Status, Waited};
pub use moment::{Moment, STEP, steps_in};
pub use pace::{Mode, Speed};

use crate::random::Random;
use control::Shared;

/// What the clock moves.
pub trait Simulated {
    /// A change from outside, for example a new setpoint.
    type Command: Send;

    /// Applies one command between two steps. `number` is what
    /// [`Control::send`] returned to the sender.
    fn apply(&mut self, now: Moment, number: u64, command: Self::Command);

    /// Moves from `now` to one [`STEP`] later.
    fn step(&mut self, now: Moment, random: &mut Random);

    /// Where the clock must go on, when the last command has put everything back to another
    /// moment. It is asked after each command, and says so once.
    fn take_jump(&mut self) -> Option<(Moment, Random)> {
        None
    }
}

/// Takes the steps, and applies the commands between them.
pub struct Clock<S: Simulated> {
    simulated: S,
    random: Random,
    shared: Arc<Shared<S::Command>>,
}

impl<S: Simulated> Clock<S> {
    /// A clock that stands still at `start`, in [`Mode::Paused`].
    pub fn new(simulated: S, start: NaiveDateTime, random_seed: u32) -> Self {
        Self::at(simulated, Moment::at(start, 0), Random::new(random_seed))
    }

    /// A clock that goes on from `now`, for example from a saved moment. `random` is where
    /// the random numbers had come to.
    pub(crate) fn at(simulated: S, now: Moment, random: Random) -> Self {
        Self {
            simulated,
            random,
            shared: Arc::new(Shared::new(now)),
        }
    }

    pub fn simulated(&self) -> &S {
        &self.simulated
    }

    /// Steers this clock from any thread.
    pub fn control(&self) -> Control<S::Command> {
        Control::new(Arc::clone(&self.shared))
    }

    /// Runs until [`Control::stop`].
    pub fn run(&mut self) {
        self.run_until(u64::MAX);
    }

    /// Runs until `step` steps have been taken since the start, or until
    /// [`Control::stop`]. It waits as long as the clock is paused or held.
    pub fn run_until(&mut self, step: u64) {
        while let Some(turn) = self.shared.next_turn(step) {
            // Commands that arrive from here on wait for the next turn. The turn
            // has already decided whether to step, so a command that was sent
            // before a hold let go can never miss the step it was meant for.
            let mut now = turn.now;
            let mut has_jumped = false;
            for (number, command) in turn.commands {
                self.simulated.apply(now, number, command);
                if let Some((to, random)) = self.simulated.take_jump() {
                    now = to;
                    self.random = random;
                    // The step is put off, because whoever holds the clock must first hear
                    // what time it is.
                    self.shared.jump(to);
                    has_jumped = true;
                }
            }
            if turn.takes_step && !has_jumped {
                self.simulated.step(now, &mut self.random);
                self.shared.step_taken();
            }
        }
    }
}

/// Nobody has to wait for a clock that is gone, not even after a panic in a step.
impl<S: Simulated> Drop for Clock<S> {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

/// The time of the computer. It decides when a step is taken and is never given
/// to what is simulated.
#[expect(clippy::disallowed_methods, reason = "it only sets the pace")]
pub(crate) fn wall_time() -> Instant {
    Instant::now()
}
