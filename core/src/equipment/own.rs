//! Types of equipment of your own, which are read again when one of their files changes.
//!
//! They lie in a folder with a folder for each type, as the built-in ones do in
//! `equipment/`. By default that is `equipment` in the user's own folder. A single folder
//! can also be named by itself, wherever it is. All of them are read with the same code
//! as built-in equipment.
//!
//! A mistake in one type never stops the others or the building. It is a [`Problem`] that
//! people see until it is corrected.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use super::{EquipmentType, FILE, Library, file_in, library, load, type_in};
use crate::clock::Control;
use crate::link::user_folder;
use crate::model::{Id, Problem};
use crate::simulation::Request;

/// How often to look for a change, in real time. A change counts when it is the same
/// twice, so that half a file is never read.
const LOOK: Duration = Duration::from_millis(250);

/// Where the user of this computer keeps own equipment. It may not be there yet.
pub fn folder_of_user() -> Option<PathBuf> {
    Some(user_folder()?.join("equipment"))
}

/// The folders where own equipment is looked for.
#[derive(Clone, Debug, Default)]
pub struct OwnEquipment {
    /// Folders with one type each.
    pub types: Vec<PathBuf>,
    /// A folder with a folder for each type.
    pub all: Option<PathBuf>,
}

/// What was found there.
#[derive(Clone, Debug, Default)]
pub struct OwnTypes {
    /// Every type without mistakes.
    pub types: Library,
    /// What is wrong with the others.
    pub problems: Vec<Problem>,
}

impl OwnTypes {
    /// The built-in types, and these.
    pub fn with_built_in(&self) -> Library {
        let mut all = library();
        all.extend(self.types.clone());
        all
    }

    /// Whether the type with this id is there, but has a mistake.
    pub(crate) fn is_wrong(&self, id: &Id) -> bool {
        self.problems.iter().any(|it| type_in(it) == id.as_str())
    }
}

/// What is in the files, to see whether one has changed.
type Texts = BTreeMap<PathBuf, Result<String, io::ErrorKind>>;

impl OwnEquipment {
    /// Reads all types.
    pub fn read(&self) -> OwnTypes {
        let mut found = OwnTypes::default();
        let built_in: BTreeSet<_> = library().into_keys().collect();
        for folder in self.folders() {
            match load(&folder) {
                Err(problems) => found.problems.extend(problems),
                Ok((id, _)) if built_in.contains(&id) || found.types.contains_key(&id) => {
                    let message = format!(
                        "there is already a type of equipment with the id \"{id}\". Give the \
                         folder {} another name",
                        folder.display()
                    );
                    let problem = Problem::new(&file_in(id.as_str()), "", message);
                    found.problems.push(problem);
                }
                Ok((id, equipment_type)) => {
                    found.types.insert(id, equipment_type);
                }
            }
        }
        found
    }

    /// Every folder with a type, always in the same order.
    fn folders(&self) -> Vec<PathBuf> {
        let mut folders = self.types.clone();
        let entries = self.all.as_deref().map(fs::read_dir);
        // Without the folder, there is no own equipment.
        let entries = entries.into_iter().flatten().flatten().flatten();
        let mut found: Vec<_> = entries.map(|it| it.path()).collect();
        found.sort();
        let is_hidden = |it: &Path| {
            let name = it.file_name().unwrap_or_default();
            name.to_string_lossy().starts_with('.')
        };
        folders.extend(found.into_iter().filter(|it| it.is_dir() && !is_hidden(it)));
        folders
    }

    fn texts(&self) -> Texts {
        let folders = self.folders().into_iter();
        let texts = folders.map(|folder| {
            let text = fs::read_to_string(folder.join(FILE));
            (folder, text.map_err(|error| error.kind()))
        });
        texts.collect()
    }

    /// Tells the building behind `control` what is there, and again after each change, on a
    /// thread of its own. That ends with the run.
    ///
    /// # Errors
    /// If the computer has no thread to give.
    pub fn follow(self, control: Control<Request>) -> io::Result<()> {
        let thread = thread::Builder::new().name("own-equipment".to_owned());
        thread.spawn(move || {
            let mut known = None;
            let mut seen = self.texts();
            while !control.has_ended() {
                if known.as_ref() != Some(&seen) {
                    known = Some(seen.clone());
                    control.send(Request::UseEquipment(self.read()));
                }
                // Until it has changed, and then stays the same.
                loop {
                    thread::sleep(LOOK);
                    let now = self.texts();
                    let is_still = now == seen;
                    seen = now;
                    if control.has_ended() || (is_still && known.as_ref() != Some(&seen)) {
                        break;
                    }
                }
            }
        })?;
        Ok(())
    }
}

/// What becomes of the types that a building knows when `found` is there now.
pub(crate) enum Change {
    /// It is new, or another one.
    Put(Id, Arc<EquipmentType>),
    /// Its folder is gone.
    Remove(Id),
}

/// What is different from the types in `now`. A type with a mistake stays as it was.
pub(crate) fn changes(now: &Library, found: &OwnTypes) -> Vec<Change> {
    let gone = now.iter().filter(|(id, it)| {
        it.own_file.is_some() && !found.types.contains_key(*id) && !found.is_wrong(id)
    });
    let gone = gone.map(|(id, _)| Change::Remove(id.clone()));
    let put = found
        .types
        .iter()
        .filter(|(id, it)| now.get(*id) != Some(*it));
    let put = put.map(|(id, it)| Change::Put(id.clone(), Arc::clone(it)));
    gone.chain(put).collect()
}
