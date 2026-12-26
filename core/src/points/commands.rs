use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Value as Json, json};

use super::activity::Sender;
use crate::model::moment::{Stored, field, stored};
use crate::model::values::Value;

/// How strong a write is, from 1, the strongest, to 16. These are the priorities of BACnet.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Priority(u8);

impl Priority {
    /// How many there are.
    pub const COUNT: u8 = 16;

    /// Everyone who cannot say how strong a write is has this one: programs that speak
    /// Modbus, the person who uses the app, and the controller of the device. They share
    /// it, so the last one of them wins.
    pub const LOWEST: Self = Self(Self::COUNT);

    /// `None` when it is not from 1 to 16.
    pub fn new(number: u8) -> Option<Self> {
        (1..=Self::COUNT).contains(&number).then_some(Self(number))
    }

    pub fn get(self) -> u8 {
        self.0
    }

    /// From the strongest to the weakest.
    pub fn all() -> impl Iterator<Item = Self> {
        (1..=Self::COUNT).map(Self)
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What someone asks for at one priority.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub value: Value,
    pub who: Sender,
}

/// What is asked of a point in Auto: at most one value for each priority, and a default
/// value for when there is none. The strongest is in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Commands {
    default: Value,
    written: BTreeMap<Priority, Written>,
}

/// What a point has from those who have no priority to choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Weakest {
    default: Value,
    written: Option<Written>,
}

impl Weakest {
    /// Only a default value.
    pub(super) fn only(default: Value) -> Self {
        Self {
            default,
            written: None,
        }
    }

    pub fn value(&self) -> Value {
        self.written.as_ref().map_or(self.default, |it| it.value)
    }
}

impl Commands {
    pub(super) fn new(default: Value) -> Self {
        Self {
            default,
            written: BTreeMap::new(),
        }
    }

    pub fn in_force(&self) -> Value {
        self.asked_from(Priority(1))
    }

    /// What is in force when nobody has written: the value of the building for a setpoint,
    /// and what the controller asks for of an actuator.
    pub fn default(&self) -> Value {
        self.default
    }

    /// What is written at `priority`. `None` when nothing is, or when it was released.
    pub fn at(&self, priority: Priority) -> Option<Written> {
        self.written.get(&priority).cloned()
    }

    /// All that is written, the strongest first. That one is in force.
    pub fn written(&self) -> impl Iterator<Item = (Priority, Written)> {
        self.written
            .iter()
            .map(|(&priority, it)| (priority, it.clone()))
    }

    /// What is asked for by `strongest` and those that are weaker.
    pub(super) fn asked_from(&self, strongest: Priority) -> Value {
        let mut asked = self.written.range(strongest..);
        asked.next().map_or(self.default, |(_, it)| it.value)
    }

    pub(super) fn write(&mut self, priority: Priority, written: Written) {
        self.written.insert(priority, written);
    }

    pub(super) fn release(&mut self, priority: Priority) -> Option<Written> {
        self.written.remove(&priority)
    }

    /// Takes a value from someone who decides what the default is. It is also the last one of
    /// those without a priority, so it wins over what they wrote.
    pub(super) fn set_default(&mut self, value: Value) {
        self.default = value;
        self.release(Priority::LOWEST);
    }

    /// Takes back all that was written, whatever its priority.
    pub(super) fn start_over(&mut self, value: Value) {
        *self = Self::new(value);
    }

    pub(super) fn weakest(&self) -> Weakest {
        Weakest {
            default: self.default,
            written: self.at(Priority::LOWEST),
        }
    }

    pub(super) fn set_weakest(&mut self, Weakest { default, written }: Weakest) {
        self.set_default(default);
        if let Some(written) = written {
            self.write(Priority::LOWEST, written);
        }
    }
}

stored!(Written: value, who);

/// Without anything written it is only the default value, as in the first saved moments.
impl Stored for Commands {
    fn store(&self) -> Json {
        if self.written.is_empty() {
            return self.default.store();
        }
        let written = self.written().map(|(priority, it)| {
            let mut stored = it.store();
            stored["priority"] = priority.get().into();
            stored
        });
        json!({ "default": self.default.store(), "written": written.collect::<Json>() })
    }

    fn read(json: &Json) -> Option<Self> {
        if let Some(default) = Value::read(json) {
            return Some(Self::new(default));
        }
        let mut commands = Self::new(field(json, "default")?);
        for it in json.get("written")?.as_array()? {
            let priority = u8::try_from(it.get("priority")?.as_u64()?).ok()?;
            commands.write(Priority::new(priority)?, Written::read(it)?);
        }
        Some(commands)
    }
}

impl Stored for Sender {
    fn store(&self) -> Json {
        self.to_string().into()
    }

    fn read(json: &Json) -> Option<Self> {
        let text = json.as_str()?;
        let mut known = [Self::You, Self::Bms, Self::Device].into_iter();
        let known = known.find(|it| it.to_string() == text);
        known
            .or_else(|| text.parse().ok().map(Self::Address))
            .or_else(|| {
                let (name, address) = text.strip_suffix(')')?.rsplit_once(" (")?;
                Some(Self::User {
                    name: name.into(),
                    address: address.parse().ok()?,
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_moment_has_what_is_written_and_by_whom() {
        let mut commands = Commands::new(Value::Number(21.0));
        assert_eq!(commands.store(), json!(21.0));
        assert_eq!(Commands::read(&commands.store()), Some(commands.clone()));

        let address = "127.0.0.1:50000".parse().expect("an address");
        let user = Sender::User {
            name: "operator (night)".into(),
            address,
        };
        for (priority, who) in [(8, Sender::Address(address)), (9, user), (16, Sender::You)] {
            let value = Value::Number(f64::from(priority));
            let priority = Priority::new(priority).expect("a priority");
            commands.write(priority, Written { value, who });
        }
        assert_eq!(Commands::read(&commands.store()), Some(commands));
    }
}
