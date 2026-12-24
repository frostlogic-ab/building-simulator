//! What keeps the plant where it should be.

/// Follows a setpoint: the output rises while the value is above it.
#[derive(Clone, Copy, Debug)]
pub struct Regulator {
    /// Of the output for each unit that the value is off.
    gain: f64,
    /// In s: in this time the lasting part grows by as much as the direct one.
    time: f64,
    lasting: f64,
    range: (f64, f64),
}

impl Regulator {
    pub fn new(gain: f64, time: f64, range: (f64, f64), start: f64) -> Self {
        Self {
            gain,
            time,
            lasting: start,
            range,
        }
    }

    /// The output after `seconds` more, when the value is `above` its setpoint.
    pub fn follow(&mut self, above: f64, seconds: f64) -> f64 {
        let (least, most) = self.range;
        let direct = self.gain * above;
        // It stores up no more than what it can do.
        self.lasting = (self.lasting + direct * seconds / self.time).clamp(least, most);
        (self.lasting + direct).clamp(least, most)
    }
}
