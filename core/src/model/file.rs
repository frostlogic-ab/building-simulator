//! A building as a folder of JSON files.
//!
//! The order of rooms, equipment and connections in the files is kept, and the
//! same building always gives the same text, so Git shows only real changes.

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
use super::room::{Room, Stairs};
use super::values::Values;
use super::weather::RealWeather;
use super::{Building, Location, Problem, check};
use crate::equipment::Library;

/// The version of the building format that this program reads and writes.
pub const FORMAT_VERSION: u32 = 1;

pub(super) const BUILDING: &str = "building.json";
pub(super) const CONSTRUCTIONS: &str = "constructions.json";
pub(super) const ROOMS: &str = "rooms.json";
pub(crate) const EQUIPMENT: &str = "equipment.json";
pub(crate) const CONNECTIONS: &str = "connections.json";

/// The building itself: format version, name and settings.
#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
struct BuildingFile {
    /// The version of the building format, for all files in the folder.
    format_version: u32,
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
    /// How it looks from outside.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Shell::is_default")]
    shell: Shell,
    /// What is around it.
    #[garde(dive)]
    #[serde(default, skip_serializing_if = "Surroundings::is_default")]
    surroundings: Surroundings,
}

fn check_start(start: &NaiveDateTime, _: &()) -> garde::Result {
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
    let version =
        read_text(folder, BUILDING).and_then(|text| check_version(BUILDING, &text, FORMAT_VERSION));
    version.map_err(|problem| vec![problem])?;

    let mut problems = Vec::new();
    let building = read::<BuildingFile>(folder, BUILDING, &mut problems);
    let constructions = read::<ConstructionsFile>(folder, CONSTRUCTIONS, &mut problems);
    let rooms = read::<RoomsFile>(folder, ROOMS, &mut problems);
    let equipment = read::<EquipmentFile>(folder, EQUIPMENT, &mut problems);
    let connections = read::<ConnectionsFile>(folder, CONNECTIONS, &mut problems);
    let (Some(building), Some(constructions), Some(rooms), Some(equipment), Some(connections)) =
        (building, constructions, rooms, equipment, connections)
    else {
        return Err(problems);
    };

    let building = Building {
        name: building.name,
        description: building.description,
        start: building.start,
        random_seed: building.random_seed,
        location: building.location,
        settings: building.settings,
        weather: building.weather,
        shell: building.shell,
        surroundings: building.surroundings,
        constructions: constructions.constructions,
        window_types: constructions.window_types,
        rooms: rooms.rooms,
        stairs: rooms.stairs,
        equipment: equipment.equipment,
        connections: connections.connections,
        types: library.clone(),
    };
    check::check_all(&building, &mut problems);
    if problems.is_empty() {
        Ok(building)
    } else {
        Err(problems)
    }
}

/// Writes the building to `folder`, which is created if needed. Other files in
/// the folder are left alone.
///
/// # Errors
/// The first file that could not be written.
pub fn save(building: &Building, folder: &Path) -> Result<(), Problem> {
    fs::create_dir_all(folder).map_err(|error| {
        let message = format!("cannot create {}: {error}", folder.display());
        Problem::new(BUILDING, "", message)
    })?;
    let building = building.clone();
    write(
        folder,
        BUILDING,
        &BuildingFile {
            format_version: FORMAT_VERSION,
            name: building.name,
            description: building.description,
            start: building.start,
            random_seed: building.random_seed,
            location: building.location,
            settings: building.settings,
            weather: building.weather,
            shell: building.shell,
            surroundings: building.surroundings,
        },
    )?;
    write(
        folder,
        CONSTRUCTIONS,
        &ConstructionsFile {
            constructions: building.constructions,
            window_types: building.window_types,
        },
    )?;
    write(
        folder,
        ROOMS,
        &RoomsFile {
            rooms: building.rooms,
            stairs: building.stairs,
        },
    )?;
    write(
        folder,
        EQUIPMENT,
        &EquipmentFile {
            equipment: building.equipment,
        },
    )?;
    write(
        folder,
        CONNECTIONS,
        &ConnectionsFile {
            connections: building.connections,
        },
    )
}

/// The JSON Schema of each file in a building folder, as file name and content.
pub fn schemas() -> Vec<(String, String)> {
    [
        (BUILDING, schema_for!(BuildingFile)),
        (CONSTRUCTIONS, schema_for!(ConstructionsFile)),
        (ROOMS, schema_for!(RoomsFile)),
        (EQUIPMENT, schema_for!(EquipmentFile)),
        (CONNECTIONS, schema_for!(ConnectionsFile)),
    ]
    .into_iter()
    .map(|(file, schema)| (file.replace(".json", ".schema.json"), to_text(&schema)))
    .collect()
}

/// Looks only at the version, so that a file from another version is recognised
/// even when everything else in it has changed.
pub(crate) fn check_version(file: &str, text: &str, expected: u32) -> Result<(), Problem> {
    #[derive(Deserialize)]
    struct Version {
        format_version: u32,
    }

    let Version { format_version } = parse(file, text)?;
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

/// Reads one file and checks each value on its own. `None` when the file could
/// not be read at all.
fn read<T>(folder: &Path, file: &str, problems: &mut Vec<Problem>) -> Option<T>
where
    T: DeserializeOwned + Validate<Context = ()>,
{
    match read_text(folder, file) {
        Ok(text) => parse_and_validate(file, &text, problems),
        Err(problem) => {
            problems.push(problem);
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

fn read_text(folder: &Path, file: &str) -> Result<String, Problem> {
    let path = folder.join(file);
    fs::read_to_string(&path)
        .map_err(|error| Problem::new(file, "", format!("cannot read {}: {error}", path.display())))
}

fn parse<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, Problem> {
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

fn write(folder: &Path, file: &str, content: &impl Serialize) -> Result<(), Problem> {
    let path = folder.join(file);
    fs::write(&path, to_text(content)).map_err(|error| {
        Problem::new(
            file,
            "",
            format!("cannot write {}: {error}", path.display()),
        )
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
