//! Makes a folder for a new type of equipment, to begin with.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::{FILE, library, load};
use crate::model::Id;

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
    if library().contains_key(&id) {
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
    let shown = if name == id.as_str() {
        in_words(name)
    } else {
        name.to_owned()
    };
    let shown = serde_json::to_string(&shown).map_err(|error| error.to_string())?;
    // First beside it, so that a building that runs never sees a folder without its file.
    let new = parent.join(format!(".{id}.new"));
    let _ = fs::remove_file(new.join(FILE));
    fs::create_dir_all(&new).map_err(fails)?;
    let mut file = fs::File::create(new.join(FILE)).map_err(fails)?;
    let text = TEMPLATE.replace(NAME, &shown);
    file.write_all(text.as_bytes()).map_err(fails)?;
    drop(file);
    fs::rename(&new, &folder).map_err(fails)?;
    load(&folder).map_err(|problems| {
        let texts: Vec<_> = problems.iter().map(ToString::to_string).collect();
        texts.join("\n")
    })?;
    Ok(folder)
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
