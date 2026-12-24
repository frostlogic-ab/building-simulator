//! What the simulator and a program say to each other. `docs/equipment-link.md`
//! describes it for those who write a program. Change both together.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::model::Id;
use crate::model::values::{Value, ValueKind};

/// The version of the equipment link that this program speaks.
pub const VERSION: u32 = 1;

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToProgram<'a> {
    Hello {
        version: u32,
        equipment: &'a Id,
        /// The simulated seconds from one step message to the next.
        step_s: f64,
        sensors: &'a [Described],
        actuators: &'a [Described],
    },
    Step {
        time_ms: i64,
        /// What each sensor measures.
        sensors: &'a BTreeMap<Id, Value>,
        /// Where each actuator that can tell reports that it is.
        positions: &'a BTreeMap<Id, Value>,
    },
    Reset,
    Stop,
    /// About the last answer, which was not used.
    Error {
        #[serde(flatten)]
        wrong: &'a Wrong,
    },
}

/// A sensor or an actuator, as a program is told of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Described {
    pub id: Id,
    pub unit: String,
    pub min: f64,
    pub max: f64,
}

impl Described {
    fn kind(&self) -> ValueKind {
        ValueKind::Number {
            unit: self.unit.clone(),
            min: self.min,
            max: self.max,
        }
    }
}

/// What is wrong with something that a program said.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Wrong {
    /// The field, for example `actuators.heater`. It is left out when the whole
    /// message is wrong.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub message: String,
}

impl Wrong {
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            field: None,
            message: message.into(),
        }
    }

    fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: Some(field.into()),
            message: message.into(),
        }
    }
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(field) = &self.field {
            write!(f, "{field}: ")?;
        }
        f.write_str(&self.message)
    }
}

/// Reads the answer to a hello.
pub fn ready(line: &[u8]) -> Result<(), Wrong> {
    let mut answer = Answer::read(line, "ready")?;
    let version = answer.take("version")?;
    if version.as_u64() != Some(VERSION.into()) {
        let message = format!("must be {VERSION}, the version that this simulator speaks");
        return Err(Wrong::field("version", message));
    }
    answer.end()
}

/// Reads the answer to a reset or a stop.
pub fn done(line: &[u8]) -> Result<(), Wrong> {
    Answer::read(line, "done")?.end()
}

/// Reads the answer to a step: what it asks of each of `actuators`. Those that it
/// leaves out keep what they were asked for before.
pub fn commands(line: &[u8], actuators: &[Described]) -> Result<Vec<(Id, Value)>, Wrong> {
    const FIELD: &str = "actuators";

    let mut answer = Answer::read(line, "commands")?;
    let Json::Object(asked) = answer.take(FIELD)? else {
        let message = "must be an object with a number for each actuator";
        return Err(Wrong::field(FIELD, message));
    };
    answer.end()?;
    let commands = asked.into_iter().map(|(id, value)| {
        let field = format!("{FIELD}.{id}");
        let Some(actuator) = actuators.iter().find(|it| it.id.as_str() == id) else {
            let known: Vec<_> = actuators.iter().map(|it| it.id.as_str()).collect();
            let message = format!("there is no such actuator. Known: {}", known.join(", "));
            return Err(Wrong::field(field, message));
        };
        let value = Value::deserialize(value)
            .map_err(|_| Wrong::field(&field, format!("must be a number in {}", actuator.unit)))?;
        match actuator.kind().problem_with(value) {
            Some(message) => Err(Wrong::field(field, message)),
            None => Ok((actuator.id.clone(), value)),
        }
    });
    commands.collect()
}

/// The fields of an answer that nobody has looked at yet.
struct Answer(Map<String, Json>);

impl Answer {
    /// Reads one line, which must be an answer of the type `expected`.
    fn read(line: &[u8], expected: &str) -> Result<Self, Wrong> {
        let json = serde_json::from_slice(line)
            .map_err(|error| Wrong::message(format!("this is not a line of JSON: {error}")))?;
        let Json::Object(fields) = json else {
            return Err(Wrong::message("must be a JSON object"));
        };
        let mut answer = Self(fields);
        if answer.take("type")? != expected {
            return Err(Wrong::field("type", format!("must be \"{expected}\" here")));
        }
        Ok(answer)
    }

    fn take(&mut self, field: &str) -> Result<Json, Wrong> {
        let value = self.0.remove(field);
        value.ok_or_else(|| Wrong::field(field, "is missing"))
    }

    /// There may be nothing left. A field with a spelling mistake would otherwise
    /// go unnoticed.
    fn end(self) -> Result<(), Wrong> {
        match self.0.into_iter().next() {
            Some((field, _)) => Err(Wrong::field(field, "is not known here")),
            None => Ok(()),
        }
    }
}
