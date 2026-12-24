//! What a program prints.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::thread;

use super::last::Last;

/// How many of the last lines are kept.
const KEPT: usize = 200;

/// The longest line, in bytes. The rest of it becomes a line of its own.
const LONGEST: u64 = 2000;

/// The last lines that a program has printed. Its clones share them.
#[derive(Clone, Debug)]
pub struct Output(Last<String>);

impl Default for Output {
    fn default() -> Self {
        Self(Last::new(KEPT))
    }
}

impl Output {
    /// The lines that are kept of those after the first `count`, and how many there
    /// have ever been.
    pub fn since(&self, count: u64) -> (Vec<String>, u64) {
        self.0.since(count)
    }

    /// Keeps all that comes from `source` until it ends, on a thread of its own. It
    /// is also passed on to the standard error of the simulator. The standard output
    /// belongs to the app.
    pub(super) fn follow(&self, source: impl Read + Send + 'static) -> io::Result<()> {
        let output = self.clone();
        let thread = thread::Builder::new().name("program-output".to_owned());
        thread.spawn(move || {
            let mut source = BufReader::new(source);
            let mut line = Vec::new();
            while let Ok(1..) = source.by_ref().take(LONGEST).read_until(b'\n', &mut line) {
                let text = String::from_utf8_lossy(&line);
                let text = text.trim_end_matches(['\r', '\n']);
                // Nobody may be left to read it.
                let _ = writeln!(io::stderr(), "{text}");
                output.0.add(text.to_owned());
                line.clear();
            }
        })?;
        Ok(())
    }
}
