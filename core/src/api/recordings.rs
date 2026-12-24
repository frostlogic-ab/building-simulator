//! What clients can do with recordings: make one, and read those that there are.
//!
//! A client says which file it means, but never where. Only files in the folder of the
//! recordings can be read.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use tokio::task::spawn_blocking;

use super::protocol::{Command, Json, Recording, RecordingInfo, RecordingNow, ServerMessage};
use crate::clock::Control;
use crate::protocols::AddressBook;
use crate::recorder::run_file::{EXTENSION, RunFile, summary};
use crate::recorder::{self, Interval, Progress, look};
use crate::simulation::Request;

const NO_FOLDER: &str = "you have no folder of your own for recordings";

/// What a client gets back, besides that it was done.
pub enum Asked {
    List {
        folder: String,
        recordings: Vec<RecordingInfo>,
    },
    Recording(Box<Recording>),
    Part(Vec<Json>),
}

impl Asked {
    /// The answer to the command with this id.
    pub fn into_message(self, id: u32) -> ServerMessage {
        match self {
            Self::List { folder, recordings } => ServerMessage::Recordings {
                id,
                folder,
                recordings,
            },
            Self::Recording(recording) => ServerMessage::Recording { id, recording },
            Self::Part(samples) => ServerMessage::RecordingPart { id, samples },
        }
    }
}

/// The recordings of the user, and the one that is being made.
pub struct Recordings {
    control: Control<Request>,
    network: AddressBook,
    folder: Option<PathBuf>,
    current: Mutex<Option<Current>>,
    /// The one that was opened last, because its parts are asked for one after the other.
    opened: Mutex<Option<(String, Arc<RunFile>)>>,
    /// The addresses that the BMS writes from.
    bms: Mutex<BTreeSet<String>>,
}

struct Current {
    file: String,
    recording: recorder::Recording,
}

impl Recordings {
    pub fn new(control: Control<Request>, network: AddressBook, folder: Option<PathBuf>) -> Self {
        Self {
            control,
            network,
            folder,
            current: Mutex::default(),
            opened: Mutex::default(),
            bms: Mutex::default(),
        }
    }

    /// How the recording goes that is being made. `None` when there is none.
    pub fn now(&self) -> Option<RecordingNow> {
        // It is taken away before the wait for its end, so this never waits for a file.
        let current = lock(&self.current);
        current.as_ref().map(|Current { file, recording }| {
            let Progress {
                seconds,
                bytes,
                problem,
            } = recording.progress();
            RecordingNow {
                file: file.clone(),
                seconds,
                bytes,
                problem,
            }
        })
    }

    /// Does what a command about recordings asks for. The error says why not.
    pub async fn carry_out(self: &Arc<Self>, command: Command) -> Result<Option<Asked>, String> {
        let this = Arc::clone(self);
        // Files can be slow, and other clients must not wait for them.
        let done = spawn_blocking(move || match command {
            Command::StartRecording { interval } => this.start(interval).map(|()| None),
            Command::StopRecording => this.stop().map(|()| None),
            Command::NameBms { addresses } => {
                this.name_bms(addresses);
                Ok(None)
            }
            Command::ListRecordings => this.list().map(Some),
            Command::OpenRecording { file } => this.open(file).map(Some),
            Command::ReadRecording { file, part } => this.read(&file, part).map(Some),
            _ => unreachable!("it is not about recordings"),
        });
        done.await.map_err(|error| error.to_string())?
    }

    fn start(&self, seconds: f64) -> Result<(), String> {
        let interval = Interval::from_seconds(seconds);
        let interval = interval
            .ok_or("the interval must be a multiple of 0.5 seconds, and more than 0".to_owned())?;
        let folder = self.folder.as_deref().ok_or(NO_FOLDER)?;
        let name = self.name_of_building()?;
        // Held until it is there, so that two clients cannot both start one.
        let mut current = lock(&self.current);
        if current.is_some() {
            return Err("the run is being recorded already".to_owned());
        }
        let cannot = |error: io::Error| format!("no file can be made for the recording: {error}");
        fs::create_dir_all(folder).map_err(cannot)?;
        let mut number = 1 + last_number(folder, &name).map_err(cannot)?;
        let (file, recording) = loop {
            let file = format!("{name} {number}.{EXTENSION}");
            let (control, network) = (self.control.clone(), self.network.clone());
            let path = folder.join(&file);
            match recorder::Recording::start(&path, interval, control, network) {
                Ok(recording) => break (file, recording),
                // Another program was faster.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(cannot(error)),
            }
        };
        recording.name_bms(lock(&self.bms).iter().cloned().collect());
        *current = Some(Current { file, recording });
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        let current = lock(&self.current).take();
        let Current { recording, .. } = current.ok_or("nothing is being recorded")?;
        recording.stop();
        Ok(())
    }

    fn name_bms(&self, addresses: Vec<String>) {
        // Let go of before the other lock: `start` takes this one while it has that one.
        let new: Vec<_> = {
            let mut known = lock(&self.bms);
            let new = addresses.into_iter();
            new.filter(|it| known.insert(it.clone())).collect()
        };
        if let Some(Current { recording, .. }) = &*lock(&self.current) {
            recording.name_bms(new);
        }
    }

    fn list(&self) -> Result<Asked, String> {
        let folder = self.folder.as_deref().ok_or(NO_FOLDER)?;
        let mut recordings: Vec<_> = files_in(folder)
            .map_err(|error| format!("the recordings cannot be listed: {error}"))?
            .into_iter()
            // One that cannot be read may have been taken away just now.
            .filter_map(|file| info(folder, file).ok())
            .collect();
        recordings.sort_by(|a, b| b.changed_ms.total_cmp(&a.changed_ms));
        Ok(Asked::List {
            folder: folder.display().to_string(),
            recordings,
        })
    }

    fn open(&self, file: String) -> Result<Asked, String> {
        let run = Arc::new(self.open_file(&file)?);
        *lock(&self.opened) = Some((file.clone(), Arc::clone(&run)));
        Ok(Asked::Recording(Box::new(Recording {
            file,
            interval: run.interval(),
            first: run.first(),
            last: run.last(),
            parts: run.parts().collect(),
            model: run.model().clone(),
            changes: run.changes().to_vec(),
            activity: run.activity().to_vec(),
            bms: run.bms().to_vec(),
        })))
    }

    fn read(&self, file: &str, part: usize) -> Result<Asked, String> {
        let opened = lock(&self.opened).clone();
        let run = match opened.filter(|(name, _)| name == file) {
            Some((_, run)) => run,
            None => Arc::new(self.open_file(file)?),
        };
        let samples = run.read(part);
        let samples = samples.map_err(|error| format!("the recording cannot be read: {error}"))?;
        let samples = samples.ok_or_else(|| format!("the recording has no part {part}"))?;
        Ok(Asked::Part(samples))
    }

    /// Opens one of the files that are in the folder. A name such as `../other` is none.
    fn open_file(&self, file: &str) -> Result<RunFile, String> {
        let folder = self.folder.as_deref().ok_or(NO_FOLDER)?;
        let files = files_in(folder).unwrap_or_default();
        if !files.iter().any(|it| it == file) {
            return Err(format!("there is no recording \"{file}\""));
        }
        RunFile::open(&folder.join(file)).map_err(|problem| problem.to_string())
    }

    /// The name of the building, with only what every system allows in the name of a file.
    fn name_of_building(&self) -> Result<String, String> {
        let name = look(&self.control, |_, simulation| {
            simulation.building().name().to_owned()
        });
        let name = name.ok_or("the clock has ended")?;
        let words = name.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|it| !it.is_empty()).collect();
        // A name can be long, but the name of a file cannot.
        let name: String = words.join(" ").chars().take(60).collect();
        Ok(if name.is_empty() {
            "Recording".to_owned()
        } else {
            name
        })
    }
}

/// The names of the recordings in `folder`. There are none as long as it is not there.
fn files_in(folder: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let names = entries.filter_map(|it| it.ok()?.file_name().into_string().ok());
    let is_recording = |name: &String| {
        Path::new(name)
            .extension()
            .is_some_and(|it| it == EXTENSION)
    };
    Ok(names.filter(is_recording).collect())
}

/// The highest number of a recording with this name.
fn last_number(folder: &Path, name: &str) -> io::Result<u32> {
    let files = files_in(folder)?;
    let numbers = files.iter().filter_map(|file| {
        let number = file.strip_prefix(name)?.strip_suffix(EXTENSION)?;
        number.strip_prefix(' ')?.strip_suffix('.')?.parse().ok()
    });
    Ok(numbers.max().unwrap_or(0))
}

fn info(folder: &Path, file: String) -> io::Result<RecordingInfo> {
    let path = folder.join(&file);
    let summary = summary(&path).map_err(io::Error::other)?;
    let metadata = fs::metadata(&path)?;
    let changed = metadata.modified()?.duration_since(UNIX_EPOCH);
    Ok(RecordingInfo {
        file,
        building: summary.building,
        from: summary.from,
        length: summary.length,
        bytes: metadata.len(),
        changed_ms: changed.map_or(0.0, |it| it.as_secs_f64() * 1000.0),
    })
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().expect("nothing panics while it has the lock")
}
