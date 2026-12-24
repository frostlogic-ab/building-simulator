//! A program of your own as it is on this computer now.

use std::env::{self, consts::EXE_SUFFIX};
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::equipment::description;

/// A folder in the equipment folder where a program may write. What is in it does
/// not count as a part of the program. A file that its command names always does,
/// because that is how a script is started.
const DATA: &str = "data";

/// Where a program is, how it is started, and what tells it from any other.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The file that is started.
    pub path: PathBuf,
    pub arguments: Vec<String>,
    /// Where it runs: the equipment folder.
    pub folder: Option<PathBuf>,
    /// Another one when the command, the path or any file of the program differs.
    pub fingerprint: String,
}

impl Found {
    /// Looks the program up and reads all of its files. `None` when a person starts
    /// it.
    ///
    /// # Errors
    /// If it is not there, or if a file in its folder cannot be read. Nobody could
    /// then tell whether it has changed.
    pub fn find(program: &description::Program) -> io::Result<Option<Self>> {
        let Some((name, arguments)) = program.command.as_deref().and_then(<[_]>::split_first)
        else {
            return Ok(None);
        };
        let folder = program.folder.as_deref();
        let path = locate(name, folder)?;
        let fingerprint = fingerprint(&path, name, arguments, folder)?;
        Ok(Some(Self {
            path,
            arguments: arguments.to_vec(),
            folder: folder.map(Path::to_owned),
            fingerprint,
        }))
    }
}

/// A program that lies in the equipment folder comes first. Its ending may be left
/// out, so that the same description works on every system. Any other is looked for
/// where a terminal does.
pub fn locate(name: &str, folder: Option<&Path>) -> io::Result<PathBuf> {
    let endings = ["", EXE_SUFFIX].into_iter();
    let own = folder.into_iter().flat_map(|folder| {
        let files = endings.clone();
        files.map(move |ending| folder.join(format!("{name}{ending}")))
    });
    let mut own = own.filter(|it| it.is_file());
    if let Some(own) = own.next() {
        return Ok(own);
    }

    // Windows only starts files with an ending.
    let has_ending = Path::new(name).extension().is_some();
    let ending = if has_ending { "" } else { EXE_SUFFIX };
    let is_name = Path::new(name).components().count() == 1;
    let folders = env::var_os("PATH").filter(|_| is_name).unwrap_or_default();
    let mut files = env::split_paths(&folders).map(|it| it.join(format!("{name}{ending}")));
    let found = files.find(|it| it.is_absolute() && can_start(it));
    found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "there is no such program"))
}

#[cfg(unix)]
fn can_start(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
}

/// Programs from the Microsoft Store are links that only Windows itself can follow.
#[cfg(not(unix))]
fn can_start(path: &Path) -> bool {
    path.is_file() || fs::symlink_metadata(path).is_ok_and(|it| it.is_symlink())
}

/// A person allows all that is run, not only the file that is started: `python` is
/// the same for every script. So every file that comes with the equipment counts.
fn fingerprint(
    path: &Path,
    name: &str,
    arguments: &[String],
    folder: Option<&Path>,
) -> io::Result<String> {
    let mut hash = Sha256::new();
    // With its length, so that nothing can pass for a part of what is next to it.
    let mut add = |what: &[u8]| {
        hash.update((what.len() as u64).to_le_bytes());
        hash.update(what);
    };
    add(path.as_os_str().as_encoded_bytes());
    add(name.as_bytes());
    add(&(arguments.len() as u64).to_le_bytes());
    for argument in arguments {
        add(argument.as_bytes());
    }
    if let Some(folder) = folder {
        add(folder.as_os_str().as_encoded_bytes());
        add_folder(folder, folder, &mut add)?;
    }

    // Also when they lie in the folder: a program can be started from `data` too.
    // Some systems let one be started but not read. Its path has to do then.
    add(&fs::read(path).map(Sha256::digest).unwrap_or_default());
    for argument in arguments {
        let file = folder.map_or_else(|| argument.into(), |it| it.join(argument));
        if file.is_file() {
            add(&Sha256::digest(fs::read(file)?));
        }
    }

    let mut text = String::new();
    for byte in hash.finalize() {
        let _ = write!(text, "{byte:02x}");
    }
    Ok(text)
}

/// Every file below `folder`, always in the same order.
fn add_folder(root: &Path, folder: &Path, add: &mut impl FnMut(&[u8])) -> io::Result<()> {
    let about = |path: &Path, error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("cannot read {}: {error}", path.display()),
        )
    };
    let entries = fs::read_dir(folder).and_then(Iterator::collect::<io::Result<Vec<_>>>);
    let mut entries = entries.map_err(|error| about(folder, error))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if folder == root && entry.file_name() == DATA {
            continue;
        }
        let kind = entry.file_type().map_err(|error| about(&path, error))?;
        if kind.is_dir() {
            add_folder(root, &path, add)?;
            continue;
        }
        let name = path.strip_prefix(root).unwrap_or(&path);
        add(name.as_os_str().as_encoded_bytes());
        if kind.is_symlink() && path.is_dir() {
            // It may lead back to here. Where it leads has to do.
            let to = fs::read_link(&path).map_err(|error| about(&path, error))?;
            add(to.as_os_str().as_encoded_bytes());
        } else {
            let content = fs::read(&path).map_err(|error| about(&path, error))?;
            add(&Sha256::digest(content));
        }
    }
    Ok(())
}
