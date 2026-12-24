//! What a program prints.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

/// How many of the last lines are kept.
const KEPT: usize = 200;

/// The longest line, in bytes. The rest of it becomes a line of its own.
const LONGEST: u64 = 2000;

/// The last lines that a program has printed. Its clones share them.
#[derive(Clone, Debug, Default)]
pub struct Output(Arc<Mutex<Lines>>);

#[derive(Debug, Default)]
struct Lines {
    kept: VecDeque<String>,
    /// How many there have ever been.
    count: u64,
}

impl Output {
    /// The lines that are kept of those after the first `count`, and how many there
    /// have ever been.
    pub fn since(&self, count: u64) -> (Vec<String>, u64) {
        let lines = self.lock();
        let new = usize::try_from(lines.count.saturating_sub(count)).unwrap_or(KEPT);
        let known = lines.kept.len().saturating_sub(new);
        (
            lines.kept.iter().skip(known).cloned().collect(),
            lines.count,
        )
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
                output.add(text.to_owned());
                line.clear();
            }
        })?;
        Ok(())
    }

    fn add(&self, line: String) {
        let mut lines = self.lock();
        if lines.kept.len() == KEPT {
            lines.kept.pop_front();
        }
        lines.kept.push_back(line);
        lines.count += 1;
    }

    fn lock(&self) -> MutexGuard<'_, Lines> {
        self.0.lock().expect("nothing panics with the lock")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_lines_are_kept_and_each_is_told_once() {
        let output = Output::default();
        for number in 0..3 {
            output.add(number.to_string());
        }
        assert_eq!(
            output.since(0),
            (vec!["0".into(), "1".into(), "2".into()], 3)
        );
        assert_eq!(output.since(2), (vec!["2".into()], 3));
        assert_eq!(output.since(3), (vec![], 3));

        for number in 3..1000 {
            output.add(number.to_string());
        }
        let (lines, count) = output.since(3);
        assert_eq!((lines.len(), count), (KEPT, 1000));
        assert_eq!(lines.last().map(String::as_str), Some("999"));
    }
}
