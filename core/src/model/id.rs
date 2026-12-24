use std::borrow::{Borrow, Cow};
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// A stable name for one thing in the building, for example `room-1`.
///
/// An id never changes once it is given. Connections, saved moments and run data
/// refer to it. The name shown to people is a separate field.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String")]
pub struct Id(String);

impl Id {
    /// An id that is like a name for people: `One room` gives `one-room`.
    pub(crate) fn from_name(name: &str) -> Self {
        // The letters that are common in names here.
        let plain = |letter: char| match letter {
            'å' | 'ä' | 'á' | 'à' | 'æ' => 'a',
            'ö' | 'ø' | 'ó' => 'o',
            'é' | 'è' => 'e',
            'ü' => 'u',
            other => other,
        };
        let name: String = name.to_lowercase().chars().map(plain).collect();
        let words = name.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit());
        let words: Vec<_> = words.filter(|it| !it.is_empty()).collect();
        if words.is_empty() {
            // Nothing in it can be in an id.
            return Self("building".to_owned());
        }
        Self(words.join("-"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Id {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let is_word = |word: &str| {
            !word.is_empty()
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        };
        if text.split('-').all(is_word) {
            Ok(Self(text))
        } else {
            Err(format!(
                "\"{text}\" is not an id: use lowercase letters a to z and digits, \
                 in words joined by single hyphens"
            ))
        }
    }
}

impl JsonSchema for Id {
    fn schema_name() -> Cow<'static, str> {
        "Id".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A stable name in lowercase words joined by hyphens, for example \"room-1\". It never changes once it is given.",
            "type": "string",
            "pattern": "^[a-z0-9]+(-[a-z0-9]+)*$"
        })
    }
}

/// Lets a map with ids as keys be read with plain text.
impl Borrow<str> for Id {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
