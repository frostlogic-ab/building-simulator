//! Recording a building while it runs, on a thread of its own.
//!
//! The clock is held at each step where a sample is due, for as long as it takes to copy
//! what is new. So the samples are at the same simulated times at every speed. The rest of
//! the work is done while the building goes on. If the disk is slow, simulated time slows
//! down and no sample is lost.

use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::Interval;
use super::run_file::RunWriter;
use crate::api::client::Picture;
use crate::clock::{Control, Hold, Moment, Waited};
use crate::protocols::AddressBook;
use crate::simulation::{Request, Simulation};

/// How often to look whether the recording is to end, while the clock is paused.
const LOOK: Duration = Duration::from_millis(50);

/// A recording that is being made. It ends when this is dropped.
pub struct Recording {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    is_over: AtomicBool,
    progress: Mutex<Progress>,
    /// The addresses of the BMS that the writer has not heard of yet.
    new_bms: Mutex<Vec<String>>,
}

/// How far a recording is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// The simulated seconds from the first sample to the last.
    pub seconds: f64,
    /// The size of the file.
    pub bytes: u64,
    /// Why it could not go on. What was recorded before is kept.
    pub problem: Option<String>,
}

impl Recording {
    /// Records to a new file at `path`, from now on. `control` is that of the clock, and
    /// `network` says where each device is served.
    ///
    /// # Errors
    /// If there is a file already, or none can be made.
    pub fn start(
        path: &Path,
        interval: Interval,
        control: Control<Request>,
        network: AddressBook,
    ) -> io::Result<Self> {
        let file = File::create_new(path)?;
        let shared = Arc::new(Shared::default());
        let writer = RunWriter::new(file, interval);
        // The thread takes a while to begin. The clock must not go on without it.
        let hold = control.hold("the recording");
        let thread = thread::Builder::new().name("recording".to_owned()).spawn({
            let shared = Arc::clone(&shared);
            move || {
                if let Err(error) = record(writer, &hold, &control, &network, &shared) {
                    shared.progress().problem = Some(error.to_string());
                }
            }
        })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn progress(&self) -> Progress {
        self.shared.progress().clone()
    }

    /// The BMS writes from these addresses too.
    pub fn name_bms(&self, addresses: Vec<String>) {
        let mut new = self.shared.new_bms.lock().expect(NOT_POISONED);
        new.extend(addresses);
    }

    /// Takes a last sample, and completes the file. It waits for that.
    pub fn stop(mut self) -> Progress {
        self.end();
        self.progress()
    }

    fn end(&mut self) {
        self.shared.is_over.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            // After a panic there, the file is as if it was cut off.
            let _ = thread.join();
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.end();
    }
}

impl Shared {
    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().expect(NOT_POISONED)
    }

    fn tell(&self, writer: &RunWriter<File>) {
        let mut progress = self.progress();
        progress.seconds = writer.length();
        progress.bytes = writer.bytes();
    }
}

const NOT_POISONED: &str = "nothing panics while it has the lock";

fn record(
    mut writer: RunWriter<File>,
    hold: &Hold<Request>,
    control: &Control<Request>,
    network: &AddressBook,
    shared: &Shared,
) -> io::Result<()> {
    loop {
        let is_last = loop {
            if shared.is_over.load(Ordering::Relaxed) {
                break true;
            }
            match hold.wait_at_most(LOOK) {
                Waited::Here(_) => break false,
                Waited::NotYet => {}
                Waited::Ended => {
                    return finish(&mut writer, shared);
                }
            }
        };
        let known = writer.known();
        let picture = look(control, move |now, simulation| {
            Picture::take(now, simulation, known.building.as_ref(), known.activity)
        });
        if let Some(picture) = &picture
            && !is_last
        {
            hold.run_until(writer.next_after(picture.now.step()));
        }
        writer.name_bms(shared.new_bms.lock().expect(NOT_POISONED).drain(..));
        if let Some(picture) = picture.filter(|it| writer.is_new(it)) {
            writer.write(picture, network)?;
            shared.tell(&writer);
        }
        if is_last {
            return finish(&mut writer, shared);
        }
    }
}

fn finish(writer: &mut RunWriter<File>, shared: &Shared) -> io::Result<()> {
    writer.finish()?;
    shared.tell(writer);
    Ok(())
}

/// Waits until `show` has seen the simulation between two steps, and gives what it made of
/// it. `None` when the clock has ended.
pub(crate) fn look<T: Send + 'static>(
    control: &Control<Request>,
    show: impl FnOnce(Moment, &Simulation) -> T + Send + 'static,
) -> Option<T> {
    let (tell, told) = sync_channel(1);
    control.send(Request::Look(Box::new(move |now, simulation| {
        drop(tell.send(show(now, simulation)));
    })));
    // The clock may have ended before it came to this. Then nobody ever answers, and
    // nobody drops the request either.
    loop {
        match told.recv_timeout(LOOK) {
            Ok(seen) => return Some(seen),
            Err(_) if control.has_ended() => return None,
            Err(_) => {}
        }
    }
}
