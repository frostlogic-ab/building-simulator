//! What the simulator and a program have said to each other, for people to look at.

use schemars::JsonSchema;
use serde::Serialize;

use super::last::Last;

/// How many of the last messages are kept, of both together. There can be thousands in a
/// second, and nobody can read more than these.
const KEPT: usize = 20;

/// How much of a message is kept, in bytes.
const LONGEST: usize = 1000;

/// The last messages both ways. Its clones share them.
#[derive(Clone, Debug)]
pub struct Messages(Last<LinkMessage>);

/// One message on the equipment link.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct LinkMessage {
    pub from: Speaker,
    /// The line as it was sent. The end of a long one is left out, and it then ends
    /// with `…`.
    pub text: String,
}

/// Who said it.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speaker {
    Simulator,
    Program,
}

impl Default for Messages {
    fn default() -> Self {
        Self(Last::new(KEPT))
    }
}

impl Messages {
    /// The messages that are kept of those after the first `count`, and how many there
    /// have ever been.
    pub fn since(&self, count: u64) -> (Vec<LinkMessage>, u64) {
        self.0.since(count)
    }

    pub(super) fn add(&self, from: Speaker, line: &[u8]) {
        let line = line.trim_ascii_end();
        let mut text = String::from_utf8_lossy(&line[..line.len().min(LONGEST)]).into_owned();
        if line.len() > LONGEST {
            text.push('…');
        }
        self.0.add(LinkMessage { from, text });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_message_is_cut_and_a_short_one_loses_only_its_line_feed() {
        let messages = Messages::default();
        messages.add(Speaker::Simulator, b"{\"type\":\"stop\"}\n");
        messages.add(Speaker::Program, &[b'a'; 5000]);
        let (messages, count) = messages.since(0);
        assert_eq!(count, 2);
        assert_eq!(messages[0].text, "{\"type\":\"stop\"}");
        assert_eq!(messages[1].text, "a".repeat(LONGEST) + "…");
    }
}
