use crate::model::moment::stored;

/// What a PI controller remembers from round to round.
///
/// It adds up changes and stops at the ends, so nothing is left to unwind when the motor has
/// given all it can.
#[derive(Clone, Copy)]
pub struct Steering {
    /// What it asks of the motor, in %.
    pub output: f64,
    /// How much was missing in the last round.
    error: f64,
}

stored!(Steering: output, error);

/// How a PI controller is tuned.
#[derive(Clone, Copy)]
pub struct Tuned {
    /// In % for each unit that is missing.
    pub gain: f64,
    /// In s.
    pub integral_time: f64,
}

impl Steering {
    /// Begins at `output`, so that the motor does not jump.
    pub fn from(output: f64, error: f64) -> Self {
        Self { output, error }
    }

    /// The next round, `interval` seconds later. `error` is what is missing now, and `ends`
    /// are the least and the most that it may ask for.
    pub fn next(self, error: f64, interval: f64, tuned: Tuned, ends: (f64, f64)) -> Self {
        let change = error - self.error + error * interval / tuned.integral_time;
        let output = (self.output + tuned.gain * change).clamp(ends.0, ends.1);
        Self { output, error }
    }
}
