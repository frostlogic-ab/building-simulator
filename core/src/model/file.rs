//! A building as a folder of JSON files.
//!
//! The order of rooms, equipment and connections in the files is kept, and the
//! same building always gives the same text, so Git shows only real changes.
//!
//! A building of an older version is converted when it is read: see [`super::upgrade`].

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use chrono::{Datelike, NaiveDateTime, Timelike};
use garde::Validate;
use schemars::{JsonSchema, schema_for};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::connection::Connection;
use super::construction::{Construction, WindowType};
use super::equipment::Equipment;
use super::exterior::{Shell, Surroundings};
use super::film::Film;
use super::room::{Room, Stairs};
use super::template::{self, TemplateVersion};
use super::tour::Tours;
use super::upgrade::{UPGRADES, Upgrade, keep_original, upgrade};
use super::values::Values;
use super::weather::RealWeather;
use super::{Building, Id, Location, Problem, check};
use crate::equipment::Library;

/// The version of the building format that this program reads and writes.
pub const FORMAT_VERSION: u32 = 1;

pub(super) const BUILDING: &str = "building.json";
pub(super) const CONSTRUCTIONS: &str = "constructions.json";
pub(super) const ROOMS: &str = "rooms.json";
pub(crate) const EQUIPMENT: &str = "equipment.json";
pub(crate) const CONNECTIONS: &str = "connections.json";
/// Only in a building with shots for the film view.
const FILM: &str = "film.json";
/// Only in a building with guided tours.
const TOURS: &str = "tours.json";

/// Those that a building can do without.
const OPTIONAL: [&str; 2] = [FILM, TOURS];

/// All files of a building. Those in [`OPTIONAL`] are not always there.
pub(super) const FILES: [&str; 7] = [
    BUILDING,
    CONSTRUCTIONS,
    ROOMS,
    EQUIPMENT,
    CONNECTIONS,
    FILM,
    TOURS,
];

/// The text of each of [`FILES`], or why it cannot be read.
pub(super) type Texts = BTreeMap<&'static str, Result<String, Problem>>;

/// The building itself: format version, name and settings.
#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
struct BuildingFile {
    /// The version of the building format, for all files in the folder.
    format_version: u32,
    /// Says which building this is, for its saved moments. Without it, that follows from
    /// the name. Give it before you change the name, and saved moments can still be opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Id>,
    #[garde(length(min = 1))]
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    /// The simulated date and time at which a run starts, for example
    /// `2026-01-12T00:00:00`. Local standard time, without summer time.
    #[garde(custom(check_start))]
    start: NaiveDateTime,
    /// Where the random numbers of a run start. The same seed gives the same run.
    random_seed: u32,
    /// Where the building stands. Without a location, the sun never shines on it.
    #[garde(dive)]
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<Location>,
    settings: Values,
    /// Real weather, in place of the outdoor temperature in the settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    weather: Option<RealWeather>,
    /// The template that this building was copied from. It says only where the building
    /// comes from: a newer version of the template does not change it.
    #[serde(skip_serializing_if = "Option::is_none")]
    template: Option<TemplateVersion>,
    /// How it looks from outside.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Shell::is_default")]
    shell: Shell,
    /// What is around it.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Surroundings::is_default")]
    surroundings: Surroundings,
}

pub(super) fn check_start(start: &NaiveDateTime, _: &()) -> garde::Result {
    if !(1900..=2200).contains(&start.year()) {
        Err(garde::Error::new("the year must be from 1900 to 2200"))
    } else if start.nanosecond() != 0 {
        Err(garde::Error::new("must be a whole second"))
    } else {
        Ok(())
    }
}

/// What walls, floors, ceilings and windows are made of.
#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
struct ConstructionsFile {
    #[garde(dive)]
    constructions: Vec<Construction>,
    #[garde(dive)]
    window_types: Vec<WindowType>,
}

/// The rooms of the building, and its stairs.
#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
struct RoomsFile {
    #[garde(dive)]
    rooms: Vec<Room>,
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    stairs: Vec<Stairs>,
}

/// The equipment in the building.
#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
struct EquipmentFile {
    #[garde(dive)]
    equipment: Vec<Equipment>,
}

/// The ducts, pipes, cables and other links in the building.
#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
struct ConnectionsFile {
    connections: Vec<Connection>,
}

/// Reads the building in `folder` and checks it against the equipment types in
/// `library`.
///
/// # Errors
/// All problems found, when the folder does not hold a valid building.
pub fn load(folder: &Path, library: &Library) -> Result<Building, Vec<Problem>> {
    load_with(folder, library, UPGRADES)
}

/// As [`load`], with these upgrades for older buildings.
///
/// # Errors
/// All problems found, when the folder does not hold a valid building.
pub fn load_with(
    folder: &Path,
    library: &Library,
    upgrades: &[Upgrade],
) -> Result<Building, Vec<Problem>> {
    build(texts_in(folder), library, upgrades)
}

pub(super) fn texts_in(folder: &Path) -> Texts {
    let files = FILES.into_iter();
    let files = files.filter(|it| !OPTIONAL.contains(it) || folder.join(it).exists());
    files.map(|file| (file, read_text(folder, file))).collect()
}

/// The building that these files describe.
pub(super) fn build(
    mut texts: Texts,
    library: &Library,
    upgrades: &[Upgrade],
) -> Result<Building, Vec<Problem>> {
    upgrade(&mut texts, upgrades).map_err(|problem| vec![problem])?;

    let mut problems = Vec::new();
    let building = read::<BuildingFile>(&texts, BUILDING, &mut problems);
    let constructions = read::<ConstructionsFile>(&texts, CONSTRUCTIONS, &mut problems);
    let rooms = read::<RoomsFile>(&texts, ROOMS, &mut problems);
    let equipment = read::<EquipmentFile>(&texts, EQUIPMENT, &mut problems);
    let connections = read::<ConnectionsFile>(&texts, CONNECTIONS, &mut problems);
    let film = if texts.contains_key(FILM) {
        read::<Film>(&texts, FILM, &mut problems)
    } else {
        None
    };
    let tours = if texts.contains_key(TOURS) {
        read::<Tours>(&texts, TOURS, &mut problems)
    } else {
        None
    };
    let (Some(building), Some(constructions), Some(rooms), Some(equipment), Some(connections)) =
        (building, constructions, rooms, equipment, connections)
    else {
        return Err(problems);
    };

    let mut building = Building {
        id: building.id,
        name: building.name,
        description: building.description,
        start: building.start,
        random_seed: building.random_seed,
        location: building.location,
        settings: building.settings,
        weather: building.weather,
        template: building.template,
        shell: building.shell,
        surroundings: building.surroundings,
        constructions: constructions.constructions,
        window_types: constructions.window_types,
        rooms: rooms.rooms,
        stairs: rooms.stairs,
        equipment: equipment.equipment,
        connections: connections.connections,
        film,
        tours,
        types: library.clone(),
    };
    building.add_new_settings();
    check::check_all(&building, &mut problems);
    if problems.is_empty() {
        Ok(building)
    } else {
        Err(problems)
    }
}

/// Writes the building to `folder`, which is created if needed. Other files in
/// the folder are left alone, and so are files that say the same already. Those of an older
/// version are kept in a folder of their own.
///
/// # Errors
/// The first file that could not be written.
pub fn save(building: &Building, folder: &Path) -> Result<(), Problem> {
    fs::create_dir_all(folder).map_err(|error| {
        let message = format!("cannot create {}: {error}", folder.display());
        Problem::new(BUILDING, "", message)
    })?;
    keep_original(folder)?;
    for (file, text) in texts(building) {
        let path = folder.join(file);
        if !fs::read(&path).is_ok_and(|it| it == text.as_bytes()) {
            write_text(&path, &text)?;
        }
    }
    Ok(())
}

/// The name and the content of each file.
fn texts(building: &Building) -> Vec<(&'static str, String)> {
    let building = building.clone();
    let start = BuildingFile {
        format_version: FORMAT_VERSION,
        id: building.id,
        name: building.name,
        description: building.description,
        start: building.start,
        random_seed: building.random_seed,
        location: building.location,
        settings: building.settings,
        weather: building.weather,
        template: building.template,
        shell: building.shell,
        surroundings: building.surroundings,
    };
    let constructions = ConstructionsFile {
        constructions: building.constructions,
        window_types: building.window_types,
    };
    let rooms = RoomsFile {
        rooms: building.rooms,
        stairs: building.stairs,
    };
    let equipment = EquipmentFile {
        equipment: building.equipment,
    };
    let connections = ConnectionsFile {
        connections: building.connections,
    };
    let film = building.film.map(|it| (FILM, to_text(&it)));
    let tours = building.tours.map(|it| (TOURS, to_text(&it)));
    let files = [
        (BUILDING, to_text(&start)),
        (CONSTRUCTIONS, to_text(&constructions)),
        (ROOMS, to_text(&rooms)),
        (EQUIPMENT, to_text(&equipment)),
        (CONNECTIONS, to_text(&connections)),
    ];
    files.into_iter().chain(film).chain(tours).collect()
}

/// The JSON Schema of each file in the folder of a building or a template, as file name and
/// content.
pub fn schemas() -> Vec<(String, String)> {
    [
        (BUILDING, schema_for!(BuildingFile)),
        (CONSTRUCTIONS, schema_for!(ConstructionsFile)),
        (ROOMS, schema_for!(RoomsFile)),
        (EQUIPMENT, schema_for!(EquipmentFile)),
        (CONNECTIONS, schema_for!(ConnectionsFile)),
        (FILM, schema_for!(Film)),
        (TOURS, schema_for!(Tours)),
        (template::FILE, template::schema()),
    ]
    .into_iter()
    .map(|(file, schema)| (file.replace(".json", ".schema.json"), to_text(&schema)))
    .collect()
}

/// Looks only at the version, so that a file from another version is recognised
/// even when everything else in it has changed.
pub(crate) fn check_version(file: &str, text: &str, expected: u32) -> Result<(), Problem> {
    let format_version = version_of(file, text)?;
    if format_version == expected {
        Ok(())
    } else {
        Err(Problem::new(
            file,
            "format_version",
            format!("this program reads version {expected}, not {format_version}"),
        ))
    }
}

pub(super) fn version_of(file: &str, text: &str) -> Result<u32, Problem> {
    #[derive(Deserialize)]
    struct Version {
        format_version: u32,
    }

    parse::<Version>(file, text).map(|it| it.format_version)
}

/// Reads one file and checks each value on its own. `None` when the file could
/// not be read at all.
fn read<T>(texts: &Texts, file: &str, problems: &mut Vec<Problem>) -> Option<T>
where
    T: DeserializeOwned + Validate<Context = ()>,
{
    match &texts[file] {
        Ok(text) => parse_and_validate(file, text, problems),
        Err(problem) => {
            problems.push(problem.clone());
            None
        }
    }
}

/// The content of one file, with each value checked on its own. `None` when the
/// text makes no sense.
pub(crate) fn parse_and_validate<T>(
    file: &str,
    text: &str,
    problems: &mut Vec<Problem>,
) -> Option<T>
where
    T: DeserializeOwned + Validate<Context = ()>,
{
    let content: T = match parse(file, text) {
        Ok(content) => content,
        Err(problem) => {
            problems.push(problem);
            return None;
        }
    };
    if let Err(report) = content.validate() {
        problems.extend(
            report
                .iter()
                .map(|(path, error)| Problem::new(file, path.to_string(), error.message())),
        );
    }
    Some(content)
}

pub(super) fn read_text(folder: &Path, file: &str) -> Result<String, Problem> {
    let path = folder.join(file);
    fs::read_to_string(&path)
        .map_err(|error| Problem::new(file, "", format!("cannot read {}: {error}", path.display())))
}

pub(super) fn parse<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, Problem> {
    let mut json = serde_json::Deserializer::from_str(text);
    let content = serde_path_to_error::deserialize(&mut json).map_err(|error| {
        let path = error.path().to_string();
        let error = error.inner();
        if error.is_syntax() || error.is_eof() {
            // The field where it was noticed is seldom the one with the mistake.
            let message = format!(
                "this is not JSON: {error}. Look for a comma, a quote or a bracket that is missing \
                 or too much, there or just before"
            );
            return Problem::new(file, "", message);
        }
        // "." stands for the whole file.
        let field = if path == "." { String::new() } else { path };
        Problem::new(file, field, error.to_string())
    })?;
    json.end()
        .map_err(|error| Problem::new(file, "", error.to_string()))?;
    Ok(content)
}

/// Replaces a file with this text. A computer that stops in the middle leaves the old one.
pub(super) fn write_text(path: &Path, text: &str) -> Result<(), Problem> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    let file = name.to_string_lossy().into_owned();
    name.push(".new");
    let new = path.with_file_name(name);
    let written = fs::write(&new, text).and_then(|()| fs::rename(&new, path));
    written.map_err(|error| {
        // It may not even be there.
        let _ = fs::remove_file(&new);
        let message = format!("cannot write {}: {error}", path.display());
        Problem::new(&file, "", message)
    })
}

pub(crate) fn to_text(content: &impl Serialize) -> String {
    let mut json = serde_json::to_value(content).expect("the model fits in JSON");
    shorten_whole_numbers(&mut json);
    format!("{json:#}\n")
}

/// Writes 150 and not 150.0, as a person would.
fn shorten_whole_numbers(json: &mut serde_json::Value) {
    /// Up to here every whole number has an exact f64.
    const LARGEST: f64 = 9_007_199_254_740_992.0;

    match json {
        serde_json::Value::Number(number) => {
            if let Some(float) = number.as_f64()
                && number.is_f64()
                && float.fract() == 0.0
                && float.abs() <= LARGEST
            {
                *number = (float as i64).into();
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(shorten_whole_numbers),
        serde_json::Value::Object(fields) => fields.values_mut().for_each(shorten_whole_numbers),
        _ => {}
    }
}
