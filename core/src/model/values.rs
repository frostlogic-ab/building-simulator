//! Sizes and settings: named values with a unit and a source.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Id;

/// Sizes or settings by id.
pub type Values = BTreeMap<Id, Quantity>;

/// One size or setting.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Quantity {
    pub value: Value,
    /// The unit of a number, for example `l/s`. A switch has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Where the value comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(untagged, expecting = "expected a number, true or false")]
pub enum Value {
    Switch(bool),
    Number(f64),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Switch(on) => on.fmt(f),
            Self::Number(number) => number.fmt(f),
        }
    }
}

/// What a size or setting may be.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ValueSpec {
    pub id: Id,
    pub kind: ValueKind,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum ValueKind {
    Number {
        unit: String,
        min: f64,
        max: f64,
        /// What 1, 2 and so on mean, for a choice such as Off, Auto and Boost. `min` is
        /// then 1, `max` is how many there are, and there is nothing between them.
        #[serde(default)]
        states: Vec<String>,
    },
    Switch,
}

impl ValueKind {
    /// Any number in this range.
    pub fn number(unit: &str, min: f64, max: f64) -> Self {
        Self::Number {
            unit: unit.to_owned(),
            min,
            max,
            states: Vec::new(),
        }
    }

    /// What 1, 2 and so on mean. Empty when it is not a choice between states.
    pub fn states(&self) -> &[String] {
        match self {
            Self::Number { states, .. } => states,
            Self::Switch => &[],
        }
    }

    /// What a status of this kind shows until it is reported: a switch is off, and a number is
    /// at its smallest.
    pub fn before_any_report(&self) -> Value {
        match self {
            Self::Switch => Value::Switch(false),
            Self::Number { min, .. } => Value::Number(*min),
        }
    }

    /// Why this cannot be `value`. `None` when it can.
    pub fn problem_with(&self, value: Value) -> Option<String> {
        match (self, value) {
            (Self::Number { states, .. }, Value::Number(number))
                if !states.is_empty() && number.fract() != 0.0 =>
            {
                let known = states.join(", ");
                Some(format!("must be a whole number, one for each of: {known}"))
            }
            (Self::Number { unit, min, max, .. }, Value::Number(number)) => {
                let fits = (*min..=*max).contains(&number);
                (!fits)
                    .then(|| format!("{number} {unit} is outside the range {min} to {max} {unit}"))
            }
            (Self::Switch, Value::Switch(_)) => None,
            (Self::Number { .. }, Value::Switch(_)) => {
                Some(format!("must be a number, not {value}"))
            }
            (Self::Switch, Value::Number(_)) => Some(format!("must be true or false, not {value}")),
        }
    }
}

impl ValueSpec {
    /// # Panics
    /// If `id` is not a valid id.
    pub fn number(id: &str, unit: &str, min: f64, max: f64) -> Self {
        Self::new(id, ValueKind::number(unit, min, max))
    }

    /// # Panics
    /// If `id` is not a valid id.
    pub fn switch(id: &str) -> Self {
        Self::new(id, ValueKind::Switch)
    }

    fn new(id: &str, kind: ValueKind) -> Self {
        Self {
            id: Id::try_from(id.to_owned()).expect("a valid id"),
            kind,
        }
    }
}
