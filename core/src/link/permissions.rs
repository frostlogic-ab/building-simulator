//! Which programs a person has allowed to start.
//!
//! Equipment from someone else comes with a program that runs on your computer, so
//! nothing starts one before a person has allowed it. [`super::Links`] asks here
//! each time. A permission is for one exact program: when its command or one of its
//! files has changed, a person is asked again.
//!
//! The permissions are kept in the user's own folder. A building or a type of
//! equipment could otherwise bring its own.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use super::found::Found;

/// The environment variable that names another folder than the user's own. Tests
/// use it.
pub const FOLDER_VARIABLE: &str = "BSIM_USER_FOLDER";

const FILE: &str = "allowed-programs.json";

/// The permissions that people have given. Its clones share them.
#[derive(Clone, Debug)]
pub struct Permissions(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    /// `None` when the user has no folder of their own.
    file: Option<PathBuf>,
    allowed: Mutex<Vec<Allowed>>,
}

/// One program that may start.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Allowed {
    /// Only for people who read the file. The fingerprint decides.
    program: PathBuf,
    arguments: Vec<String>,
    /// The equipment folder.
    folder: Option<PathBuf>,
    fingerprint: String,
}

impl Permissions {
    /// Those that the user of this computer has given.
    pub fn of_user() -> Self {
        Self::at(user_folder())
    }

    /// Those that are kept in `folder`.
    pub fn in_folder(folder: &Path) -> Self {
        Self::at(Some(folder.to_owned()))
    }

    fn at(folder: Option<PathBuf>) -> Self {
        let file = folder.map(|it| it.join(FILE));
        let allowed = file.as_deref().map(read).unwrap_or_default();
        Self(Arc::new(Shared {
            file,
            allowed: Mutex::new(allowed),
        }))
    }

    pub fn is_allowed(&self, program: &Found) -> bool {
        let allowed = self.lock();
        allowed
            .iter()
            .any(|it| it.fingerprint == program.fingerprint)
    }

    /// Whether another program in the same equipment folder was allowed before, so
    /// that this one is a changed one.
    pub fn is_changed(&self, program: &Found) -> bool {
        let mut allowed = self.lock().clone().into_iter();
        !self.is_allowed(program) && allowed.any(|it| it.folder == program.folder)
    }

    /// Lets this exact program start from now on, and no longer an earlier one from
    /// the same folder.
    ///
    /// # Errors
    /// If it cannot be stored. Then it counts until the simulator ends.
    pub fn allow(&self, program: &Found) -> io::Result<()> {
        let mut allowed = self.lock();
        // Another simulator may have added some since.
        for other in self.0.file.as_deref().map(read).unwrap_or_default() {
            if !allowed.contains(&other) {
                allowed.push(other);
            }
        }
        allowed.retain(|it| it.folder != program.folder);
        allowed.push(Allowed {
            program: program.path.clone(),
            arguments: program.arguments.clone(),
            folder: program.folder.clone(),
            fingerprint: program.fingerprint.clone(),
        });

        let no_folder = || io::Error::new(io::ErrorKind::NotFound, "you have no folder for it");
        let file = self.0.file.as_deref().ok_or_else(no_folder)?;
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // First beside it, so that nobody ever reads half a file.
        let new = file.with_extension(format!("{}.new", process::id()));
        fs::write(&new, serde_json::to_vec_pretty(&*allowed)?)?;
        fs::rename(&new, file)
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Allowed>> {
        self.0.allowed.lock().expect("nothing panics with the lock")
    }
}

/// Without a file that can be read, nothing is allowed and people are asked again.
fn read(file: &Path) -> Vec<Allowed> {
    let text = fs::read(file).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

/// Where programs keep the settings of a user on this system.
pub(crate) fn user_folder() -> Option<PathBuf> {
    let variable = |name| env::var_os(name).filter(|it: &OsString| !it.is_empty());
    if let Some(folder) = variable(FOLDER_VARIABLE) {
        return Some(folder.into());
    }
    let folder = if cfg!(windows) {
        PathBuf::from(variable("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(variable("HOME")?).join("Library/Application Support")
    } else {
        variable("XDG_CONFIG_HOME").map_or_else(
            || Some(PathBuf::from(variable("HOME")?).join(".config")),
            |it| Some(it.into()),
        )?
    };
    Some(folder.join("Building Simulator"))
}
