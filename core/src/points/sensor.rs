use std::time::Duration;

use crate::clock::STEP;
use crate::model::values::{Value, ValueKind};
use crate::random::Random;

/// How a sensor differs from the truth. The default is a perfect sensor.
///
/// This is about numbers. A switch is always measured as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sensor {
    /// The time until it has followed 63% of a sudden change.
    pub delay: Duration,
    /// The standard deviation of what it adds at random in each step.
    pub noise: f64,
    /// What it always adds.
    pub offset: f64,
    /// The smallest difference it can show. 0 for no rounding.
    pub rounding: f64,
}

/// A sensor at work.
#[derive(Clone, Debug)]
pub struct Sensing {
    sensor: Sensor,
    /// The share of a difference that is left after a step.
    left: f64,
    /// The true value after the delay.
    felt: Value,
}

impl Sensing {
    /// A sensor that has felt `first` for a long time.
    pub fn new(sensor: Sensor, first: Value) -> Self {
        let steps = STEP.as_secs_f64() / sensor.delay.as_secs_f64();
        Self {
            sensor,
            left: (-steps).exp(),
            felt: first,
        }
    }

    /// The true value after the delay.
    pub fn felt(&self) -> Value {
        self.felt
    }

    /// Goes on from this true value after the delay.
    pub fn set_felt(&mut self, felt: Value) {
        self.felt = felt;
    }

    /// Follows the true value for one step, and returns what is measured then.
    pub fn measure(&mut self, true_value: Value, kind: &ValueKind, random: &mut Random) -> Value {
        self.felt = match (self.felt, true_value) {
            (Value::Number(felt), Value::Number(now)) => {
                Value::Number(now + (felt - now) * self.left)
            }
            _ => true_value,
        };
        let noise = if self.sensor.noise > 0.0 {
            self.sensor.noise * random.next_normal()
        } else {
            0.0
        };
        self.shown(kind, noise)
    }

    /// What is measured with this much noise.
    pub fn shown(&self, kind: &ValueKind, noise: f64) -> Value {
        let (Value::Number(felt), ValueKind::Number { min, max, .. }) = (self.felt, kind) else {
            return self.felt;
        };
        let number = rounded(felt + self.sensor.offset + noise, self.sensor.rounding);
        Value::Number(number.max(*min).min(*max))
    }
}

/// `number` as the nearest multiple of `step`.
fn rounded(number: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return number;
    }
    let steps = (number / step).round();
    // 213 / 10 is 21.3, but 213 * 0.1 is 21.300000000000004.
    let per_unit = (1.0 / step).round();
    if (per_unit * step - 1.0).abs() < 1e-9 {
        steps / per_unit
    } else {
        steps * step
    }
}
