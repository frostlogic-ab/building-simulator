//! Saving the building and its moments, for the commands of a client.
//!
//! The files are written outside the thread of the clock, which only hands over what is to
//! be saved. Opening is not here: another building or another moment is another run, with a
//! `bsim-core serve` of its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::{Mutex, oneshot};
use tokio::task::spawn_blocking;

use crate::clock::{Control, Moment};
use crate::model::{Problem, file};
use crate::simulation::{Request, Simulation};

/// Where the building is stored.
pub struct Files {
    /// `None` when it is in no folder. Whoever has the lock is saving, so two clients never
    /// write the same files at once.
    folder: Mutex<Option<PathBuf>>,
}

impl Files {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder: Mutex::new(folder),
        }
    }

    /// Saves the building in its folder.
    pub async fn save(&self, control: &Control<Request>) -> Result<(), String> {
        let folder = self.folder.lock().await;
        let folder = folder.clone().ok_or("this building has no folder")?;
        save_in(folder, control).await
    }

    /// Saves the building in another folder, which is its folder from then on.
    pub async fn save_as(&self, folder: &str, control: &Control<Request>) -> Result<(), String> {
        let new = absolute(folder)?;
        let mut folder = self.folder.lock().await;
        if folder.as_ref() != Some(&new) && !is_free(&new) {
            return Err(format!(
                "there are files in {} already. Choose a new folder",
                new.display()
            ));
        }
        save_in(new.clone(), control).await?;
        *folder = Some(new);
        Ok(())
    }
}

async fn save_in(folder: PathBuf, control: &Control<Request>) -> Result<(), String> {
    let building = look(control, |_, simulation| Arc::clone(simulation.building())).await?;
    let saved = Arc::clone(&building);
    write(move || file::save(&building, &folder)).await?;
    // It may have changed again in the meantime. The simulation compares the two.
    control.send(Request::Saved(saved));
    // So that whoever saved it sees no unsaved changes from now on.
    look(control, |_, _| ()).await
}

/// Saves the state of the run in this file.
pub async fn save_moment(path: &str, control: &Control<Request>) -> Result<(), String> {
    let path = absolute(path)?;
    let moment = look(control, |now, simulation| simulation.save_moment(now)).await?;
    write(move || {
        if let Some(folder) = path.parent() {
            // If it cannot be made, the file cannot be written, and that says why.
            let _ = std::fs::create_dir_all(folder);
        }
        moment.save(&path)
    })
    .await
}

/// What `see` finds in the simulation between two steps.
async fn look<T: Send + 'static>(
    control: &Control<Request>,
    see: impl FnOnce(Moment, &Simulation) -> T + Send + 'static,
) -> Result<T, String> {
    let (show, shown) = oneshot::channel();
    control.send(Request::Look(Box::new(move |now, simulation| {
        // The client may have left in the meantime.
        drop(show.send(see(now, simulation)));
    })));
    shown.await.map_err(|_| "the clock has ended".to_owned())
}

/// The disk may be slow, and other clients should not wait for it.
async fn write(write: impl FnOnce() -> Result<(), Problem> + Send + 'static) -> Result<(), String> {
    let written = spawn_blocking(write).await;
    let written = written.map_err(|error| error.to_string())?;
    written.map_err(|problem| problem.message)
}

/// Nobody knows from where a relative path would count.
fn absolute(path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("{} is not a complete path", path.display()))
    }
}

/// Whether nothing is there that could be overwritten.
fn is_free(folder: &Path) -> bool {
    match folder.read_dir() {
        Ok(mut files) => files.next().is_none(),
        Err(_) => !folder.exists(),
    }
}
