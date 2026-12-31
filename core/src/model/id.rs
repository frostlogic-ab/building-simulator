use std::borrow::{Borrow, Cow};
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, Serializer};

/// A stable name for one thing in the building, for example `room-1`.
///
/// An id never changes once it is given. Connections, saved moments and run data
/// refer to it. The name shown to people is a separate field.
///
/// Ids are in the order of their text. The physics looks up thousands of them in each step,
/// so the start of the text is kept as numbers too: most ids differ there, and two numbers
/// are compared much faster than two texts.
#[derive(Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct Id {
    start: [u64; 2],
    text: Box<str>,
}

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
            return Self::new("building".to_owned());
        }
        Self::new(words.join("-"))
    }

    fn new(text: String) -> Self {
        // A shorter text ends with zeros here. No letter is zero, so it still comes first.
        let mut start = [0; 16];
        let length = text.len().min(start.len());
        start[..length].copy_from_slice(&text.as_bytes()[..length]);
        let start = u128::from_be_bytes(start);
        Self {
            start: [(start >> 64) as u64, start as u64],
            text: text.into(),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl PartialEq for Id {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start && self.text == other.text
    }
}

impl Eq for Id {}

impl Ord for Id {
    fn cmp(&self, other: &Self) -> Ordering {
        let start = self.start.cmp(&other.start);
        start.then_with(|| self.text.cmp(&other.text))
    }
}

impl PartialOrd for Id {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The same as that of its text, because a map can be read with either.
impl Hash for Id {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.hash(state);
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Id").field(&self.text).finish()
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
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
            Ok(Self::new(text))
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
        &self.text
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_in_the_order_of_their_text() {
        let texts = [
            "a",
            "a-b",
            "a1",
            "ab",
            "exactly-16-chars",
            "exactly-16-chars-and-more",
            "exactly-16-chars-and-most",
            "exactly-16-charz",
            "room-1",
            "room-10",
            "room-2",
        ];
        let id = |text: &str| Id::try_from(text.to_owned()).expect("an id");
        for a in texts {
            for b in texts {
                assert_eq!(id(a).cmp(&id(b)), a.cmp(b), "{a} and {b}");
                assert_eq!(id(a) == id(b), a == b, "{a} and {b}");
            }
        }
    }
}
