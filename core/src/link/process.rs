//! A program that the simulator has started.

use std::env::consts::EXE_SUFFIX;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use super::{PORT_VARIABLE, TIME_TO_END};
use crate::clock::wall_time;

/// It does not outlive this.
pub struct Process(Child);

impl Process {
    /// Starts the program that `command` names, with the rest as its arguments. It
    /// is told to connect to `port`.
    pub fn start(command: &[String], folder: Option<&Path>, port: u16) -> io::Result<Self> {
        let Some((name, arguments)) = command.split_first() else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let mut command = Command::new(find(name, folder));
        command.args(arguments);
        command.env(PORT_VARIABLE, port.to_string());
        if let Some(folder) = folder {
            command.current_dir(folder);
        }
        // The app reads the standard output of the simulator, so what the program
        // prints may not end up there.
        command.stdin(Stdio::null()).stdout(io::stderr());
        command.spawn().map(Self)
    }

    pub fn has_ended(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }

    /// Gives it some time to end by itself. Its connection must be closed.
    pub fn end(mut self) {
        let deadline = wall_time() + TIME_TO_END;
        while !self.has_ended() && wall_time() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // It has usually ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A program that lies in the equipment folder comes first. Its ending may be left
/// out, so that the same description works on every system.
fn find(name: &str, folder: Option<&Path>) -> PathBuf {
    let endings = ["", EXE_SUFFIX].into_iter();
    let own = folder.into_iter().flat_map(|folder| {
        let files = endings.clone();
        files.map(move |ending| folder.join(format!("{name}{ending}")))
    });
    let mut own = own.filter(|it| it.is_file());
    own.next().unwrap_or_else(|| name.into())
}
