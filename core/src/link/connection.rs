//! Lines of JSON to and from a program.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::message::ToProgram;

/// The longest line that is read, in bytes.
pub const LONGEST: usize = 64 * 1024;

/// How long [`Connection::hear`] waits at most.
const MOMENT: Duration = Duration::from_millis(50);

/// How long a program may keep the simulator from sending. One that stands at a
/// breakpoint does not: the system takes a message for it.
const SENDING_TIME: Duration = Duration::from_secs(5);

pub struct Connection {
    stream: TcpStream,
    /// What came after the last whole line.
    heard: Vec<u8>,
}

impl Connection {
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        // The listener does not block, and on some systems its streams do as it does.
        stream.set_nonblocking(false)?;
        // Small messages must not wait for more to send.
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(MOMENT))?;
        stream.set_write_timeout(Some(SENDING_TIME))?;
        Ok(Self {
            stream,
            heard: Vec::new(),
        })
    }

    pub fn say(&mut self, message: &ToProgram<'_>) -> io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        self.stream.write_all(&line)
    }

    /// The next line. `None` when it is not there yet after a moment.
    ///
    /// # Errors
    /// If the program is gone. With [`io::ErrorKind::InvalidData`], its line is too
    /// long, and nothing after it can be understood.
    pub fn hear(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut from = 0;
        loop {
            if let Some(length) = self.heard[from..].iter().position(|&it| it == b'\n') {
                return Ok(Some(self.heard.drain(..=from + length).collect()));
            }
            if self.heard.len() >= LONGEST {
                return Err(io::ErrorKind::InvalidData.into());
            }
            from = self.heard.len();
            let mut data = [0; 4096];
            match self.stream.read(&mut data) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(length) => self.heard.extend(&data[..length]),
                // Which of the first two it is depends on the system.
                Err(error) => match error.kind() {
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => return Ok(None),
                    io::ErrorKind::Interrupted => {}
                    _ => return Err(error),
                },
            }
        }
    }
}
