//! Buildings from older versions of the building format.
//!
//! An [`Upgrade`] changes the files of one version to those of the next, so a building that
//! is several versions behind goes through all of them. This happens when a building is
//! read, and only in memory. Its files stay as they are until someone saves it: the old ones
//! are then kept in a folder beside the new ones, such as `version-1`.
//!
//! To change the format, raise [`FORMAT_VERSION`] in `file.rs` and add an upgrade to
//! [`UPGRADES`] that starts from the version before.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::Value as Json;

use super::Problem;
use super::file::{BUILDING, FILES, FORMAT_VERSION, Texts, parse, to_text, version_of};

/// How the files of one version become those of the next.
#[derive(Clone, Copy, Debug)]
pub struct Upgrade {
    /// The version that it starts from.
    pub from: u32,
    /// Changes the files of the building, by their names. The version in `building.json`
    /// follows by itself. The error says why this building cannot be converted.
    pub convert: fn(&mut BTreeMap<String, Json>) -> Result<(), String>,
}

/// One for each version before this one. There is none yet: version 1 is the first.
pub const UPGRADES: &[Upgrade] = &[];

/// Brings the files to the version that this program reads.
pub(super) fn upgrade(texts: &mut Texts, upgrades: &[Upgrade]) -> Result<(), Problem> {
    let text = match &texts[BUILDING] {
        Ok(text) => text,
        Err(problem) => return Err(problem.clone()),
    };
    let first = version_of(BUILDING, text)?;
    if first == FORMAT_VERSION {
        return Ok(());
    }
    let wrong = |message| Problem::new(BUILDING, "format_version", message);
    let find = |version| upgrades.iter().find(|it| it.from == version);
    let is_known = first < FORMAT_VERSION && (first..FORMAT_VERSION).all(|it| find(it).is_some());
    if !is_known {
        return Err(wrong(format!(
            "this program reads version {FORMAT_VERSION}, not {first}"
        )));
    }

    let mut files = BTreeMap::new();
    for (name, text) in &*texts {
        // What cannot be read is told later, together with everything else.
        if let Ok(text) = text {
            files.insert((*name).to_owned(), parse::<Json>(name, text)?);
        }
    }
    for version in first..FORMAT_VERSION {
        let upgrade = find(version).expect("there is one for each");
        (upgrade.convert)(&mut files)
            .map_err(|why| wrong(format!("cannot convert it from version {version}: {why}")))?;
    }
    if let Some(building) = files.get_mut(BUILDING) {
        building["format_version"] = FORMAT_VERSION.into();
    }
    for name in FILES {
        if let Some(json) = files.get(name) {
            texts.insert(name, Ok(to_text(json)));
        }
    }
    Ok(())
}

/// Keeps the files of a building of another version, before they are replaced. One that was
/// kept before is the original, and stays.
pub(super) fn keep_original(folder: &Path) -> Result<(), Problem> {
    let version = fs::read_to_string(folder.join(BUILDING)).ok();
    let version = version.and_then(|it| version_of(BUILDING, &it).ok());
    let Some(version) = version.filter(|it| *it != FORMAT_VERSION) else {
        return Ok(());
    };
    let kept = folder.join(format!("version-{version}"));
    if kept.exists() {
        return Ok(());
    }
    // First under another name, so that there is never half of an original.
    let new = folder.join(format!("version-{version}.new"));
    let copy = || -> io::Result<()> {
        fs::create_dir_all(&new)?;
        for file in FILES {
            match fs::copy(folder.join(file), new.join(file)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        fs::rename(&new, &kept)
    };
    copy().map_err(|error| {
        let message = format!("cannot keep the original in {}: {error}", kept.display());
        Problem::new(BUILDING, "", message)
    })
}
