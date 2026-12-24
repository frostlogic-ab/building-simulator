use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;

use super::commands::Commands;
use super::sensor::Sensor;
use super::spec::Access;
use crate::clock::STEP;
use crate::model::values::{Value, ValueKind};

/// How an actuator moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actuator {
    /// The time from one end of the range to the other. A switch has no way to
    /// travel, and changes in the next step.
    pub travel_time: Duration,
    pub safe_position: SafePosition,
    /// Measures where it really is, if it can tell.
    pub position_sensor: Option<Sensor>,
    /// Whether the network may command it directly.
    pub access: Access,
}

/// Where an actuator goes without power or with a dead controller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SafePosition {
    /// It stays where it is.
    Stay,
    /// A spring takes it there, in its normal travel time.
    At(Value),
}

/// Who decides what an actuator is commanded to do.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decider {
    /// The strongest command from the network, or else the controller.
    Auto,
    /// A person who has set it in the app.
    Hand,
    /// The equipment's own protection.
    Protection,
}

/// Everything that is asked of a point. The strongest is in force.
#[derive(Clone, Debug)]
pub struct Orders {
    pub auto: Commands,
    pub hand: Option<Value>,
    pub protection: Option<Value>,
}

impl Orders {
    pub fn new(first: Value) -> Self {
        Self {
            auto: Commands::new(first),
            hand: None,
            protection: None,
        }
    }

    pub fn in_force(&self) -> Value {
        self.protection.unwrap_or(self.without_protection())
    }

    pub fn without_protection(&self) -> Value {
        self.hand.unwrap_or_else(|| self.auto.in_force())
    }

    pub fn decider(&self) -> Decider {
        if self.protection.is_some() {
            Decider::Protection
        } else if self.hand.is_some() {
            Decider::Hand
        } else {
            Decider::Auto
        }
    }
}

impl Actuator {
    /// Where it is one step later, on its way from `position` to `target`.
    pub fn moved(&self, position: Value, target: Value, kind: &ValueKind) -> Value {
        let (Value::Number(from), Value::Number(to), ValueKind::Number { min, max, .. }) =
            (position, target, kind)
        else {
            return target;
        };
        if self.travel_time.is_zero() {
            return target;
        }
        let reach = (max - min) * STEP.as_secs_f64() / self.travel_time.as_secs_f64();
        let way = to - from;
        // A little more than the reach, or rounding could cost it a whole step.
        if way.abs() <= reach * (1.0 + 1e-6) {
            target
        } else {
            Value::Number(from + reach.copysign(way))
        }
    }
}
