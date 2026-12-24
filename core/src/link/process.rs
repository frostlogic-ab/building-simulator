//! A program that the simulator has started.

use std::io;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;

use super::PORT_VARIABLE;
use super::found::Found;
use super::output::Output;
use crate::clock::wall_time;

/// It does not outlive this, and neither do the programs that it has started.
pub struct Process(Child);

impl Process {
    /// Starts `program`, which a person must have allowed. It is told to connect to
    /// `port`, and what it prints is added to `output`.
    pub fn start(program: &Found, port: u16, output: &Output) -> io::Result<Self> {
        let mut command = Command::new(&program.path);
        command.args(&program.arguments);
        command.env(PORT_VARIABLE, port.to_string());
        // Python would otherwise show what is printed only when the program ends, and
        // write files of its own beside it, so that it looked like another program.
        command.env("PYTHONUNBUFFERED", "1");
        command.env("PYTHONDONTWRITEBYTECODE", "1");
        if let Some(folder) = &program.folder {
            command.current_dir(folder);
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut process = Self(command.spawn()?);
        if let Some(stdout) = process.0.stdout.take() {
            output.follow(stdout)?;
        }
        if let Some(stderr) = process.0.stderr.take() {
            output.follow(stderr)?;
        }
        Ok(process)
    }

    pub fn has_ended(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }

    /// Gives it `time` to end by itself. Returns how it did, or `None` when it had to
    /// be ended. Its connection must be closed.
    pub fn end(mut self, time: Duration) -> Option<ExitStatus> {
        let deadline = wall_time() + time;
        loop {
            match self.0.try_wait() {
                Ok(None) if wall_time() < deadline => thread::sleep(Duration::from_millis(10)),
                Ok(status) => return status,
                Err(_) => return None,
            }
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // It has usually ended already.
        if !self.has_ended() {
            end_all(self.0.id());
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// Ends the program with this id and all that it has started, for example when it is
/// a script that starts the real one. The standard library can only end the first.
fn end_all(id: u32) {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("taskkill");
        command.args(["/T", "/F", "/PID", &id.to_string()]);
        command
    } else {
        // Its process group has the same number.
        let mut command = Command::new("kill");
        command.args(["-KILL", "--", &format!("-{id}")]);
        command
    };
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    // Without it, the first one is still ended.
    let _ = command.status();
}
