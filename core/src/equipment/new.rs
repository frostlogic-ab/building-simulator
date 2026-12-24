//! Makes a folder for a new type of equipment, to begin with: from nothing, or from an
//! example.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{FILE, library, load};
use crate::model::{Id, Problem};

/// An electric heater with a thermostat: the least that does something in a room. It
/// needs no program, so it works from the start.
const TEMPLATE: &str = include_str!("../../data/new-equipment.json");
/// Its name in the template.
const NAME: &str = "\"NAME\"";

/// Makes a folder in `parent` for a type of equipment that is called `name`, for example
/// "Smart heater". Its id, and so the name of the folder, is made from that:
/// `smart-heater`. It can be placed in a building as it is.
///
/// # Errors
/// Why there can be no such folder. Nothing that is there already is changed.
pub fn create(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    let id = id_from(name)?;
    let shown = if name == id.as_str() {
        in_words(name)
    } else {
        name.to_owned()
    };
    let shown = serde_json::to_string(&shown).map_err(|error| error.to_string())?;
    let text = TEMPLATE.replace(NAME, &shown);
    make(parent, &id, |new| fs::write(new.join(FILE), text))
}

/// Copies the type of equipment in the folder `from`, such as one in `examples/`, to
/// `parent`, where it can be changed.
///
/// # Errors
/// Why there can be no such copy. Nothing that is there already is changed.
pub fn copy(parent: &Path, from: &Path) -> Result<PathBuf, String> {
    let (id, _) = load(from).map_err(in_lines)?;
    make(parent, &id, |new| {
        copy_all(from, new)?;
        if cfg!(windows) {
            return Ok(());
        }
        // Python has another name on macOS and Linux.
        let file = new.join(FILE);
        let text = fs::read_to_string(&file)?;
        fs::write(&file, text.replace("\"python\"", "\"python3\""))
    })
}

/// Makes the folder of the type `id` in `parent`, with what `fill` puts into it.
fn make(
    parent: &Path,
    id: &Id,
    fill: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<PathBuf, String> {
    if library().contains_key(id) {
        return Err(format!(
            "there is built-in equipment with the id \"{id}\". Choose another name"
        ));
    }
    let folder = parent.join(id.as_str());
    let fails = |error| format!("cannot make {}: {error}", folder.display());
    fs::create_dir_all(parent).map_err(fails)?;
    if folder.exists() {
        return Err(format!(
            "{} is there already. Choose another name, or remove it first",
            folder.display()
        ));
    }
    // First beside it, so that a building that runs never sees a folder without its files.
    let new = parent.join(format!(".{id}.new"));
    if new.exists() {
        // From one that was interrupted.
        fs::remove_dir_all(&new).map_err(fails)?;
    }
    fs::create_dir(&new).map_err(fails)?;
    fill(&new).map_err(fails)?;
    fs::rename(&new, &folder).map_err(fails)?;
    load(&folder).map_err(in_lines)?;
    Ok(folder)
}

fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir(&to)?;
            copy_all(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn in_lines(problems: Vec<Problem>) -> String {
    let texts: Vec<_> = problems.iter().map(ToString::to_string).collect();
    texts.join("\n")
}

/// `Smart heater 2` becomes `smart-heater-2`.
fn id_from(name: &str) -> Result<Id, String> {
    let small = name.to_lowercase();
    let small: String = small
        .chars()
        .map(|it| match it {
            'å' | 'ä' | 'á' | 'à' => 'a',
            'ö' | 'ø' | 'ó' => 'o',
            'é' | 'è' => 'e',
            'ü' => 'u',
            other => other,
        })
        .collect();
    let words = small.split(|it: char| !it.is_ascii_alphanumeric());
    let words: Vec<_> = words.filter(|it| !it.is_empty()).collect();
    let refused = |_| format!("\"{name}\" has no letter from a to z and no digit to name a folder");
    Id::try_from(words.join("-")).map_err(refused)
}

/// `smart-heater` becomes `Smart heater`.
fn in_words(id: &str) -> String {
    let words = id.replace('-', " ");
    let mut letters = words.chars();
    let first = letters.next().map(|it| it.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}
