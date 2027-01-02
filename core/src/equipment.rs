//! The common equipment format, the built-in library, and the equipment of a
//! building at work.
//!
//! A type of equipment is a folder with an `equipment.json`. The name of the
//! folder is the id of the type. Built-in equipment is loaded with the same code
//! as your own. It lies in `equipment/`, and is copied into the program when that
//! is built.

mod air;
mod check;
mod controller;
mod custom;
pub mod description;
mod electricity;
mod electronics;
mod new;
mod own;
mod parts;
mod plant;
mod points;
mod refrigeration;

use std::collections::BTreeMap;
use std::fs;
use std::path::{self, Path, PathBuf};
use std::sync::Arc;

pub use controller::{Controllers, Decision, FunctionType, Program};
pub use custom::{Interface, PartValues, interfaces};
pub use description::EquipmentType;
pub use electronics::Electronics;
pub use new::{copy, create};
pub(crate) use own::{Change, changes};
pub use own::{OwnEquipment, OwnTypes, folder_of_user};
pub use parts::PartType;
pub(crate) use plant::people_in;
pub use plant::{
    BeamState, CaseState, CoilState, CustomPartNow, DoorState, EntranceState, OpeningState,
    OutdoorExchange, Plant, RoomState, air_parts,
};
pub use refrigeration::RefrigerantName;

use crate::model::file::{check_version, parse_and_validate, to_text};
use crate::model::{Building, Id, Problem};
use schemars::schema_for;

/// The version of the equipment format that this program reads.
pub const FORMAT_VERSION: u32 = 1;

const FILE: &str = "equipment.json";

/// The equipment types a building can use, by id.
pub type Library = BTreeMap<Id, Arc<EquipmentType>>;

/// The folder and the `equipment.json` of each built-in type.
const BUILT_IN: [(&str, &str); 42] = [
    ("ahu", include_str!("../../equipment/ahu/equipment.json")),
    (
        "borehole-field",
        include_str!("../../equipment/borehole-field/equipment.json"),
    ),
    (
        "buffer-tank",
        include_str!("../../equipment/buffer-tank/equipment.json"),
    ),
    (
        "ceiling-cooler",
        include_str!("../../equipment/ceiling-cooler/equipment.json"),
    ),
    (
        "ceiling-panel",
        include_str!("../../equipment/ceiling-panel/equipment.json"),
    ),
    (
        "chilled-cabinet",
        include_str!("../../equipment/chilled-cabinet/equipment.json"),
    ),
    (
        "chiller",
        include_str!("../../equipment/chiller/equipment.json"),
    ),
    (
        "cloth-duct",
        include_str!("../../equipment/cloth-duct/equipment.json"),
    ),
    (
        "co2-plant",
        include_str!("../../equipment/co2-plant/equipment.json"),
    ),
    (
        "deli-counter",
        include_str!("../../equipment/deli-counter/equipment.json"),
    ),
    (
        "district-heating",
        include_str!("../../equipment/district-heating/equipment.json"),
    ),
    (
        "district-heating-substation",
        include_str!("../../equipment/district-heating-substation/equipment.json"),
    ),
    (
        "chilled-beam",
        include_str!("../../equipment/chilled-beam/equipment.json"),
    ),
    (
        "cold-water-pump",
        include_str!("../../equipment/cold-water-pump/equipment.json"),
    ),
    (
        "dry-cooler",
        include_str!("../../equipment/dry-cooler/equipment.json"),
    ),
    (
        "electric-heater",
        include_str!("../../equipment/electric-heater/equipment.json"),
    ),
    (
        "electricity-supply",
        include_str!("../../equipment/electricity-supply/equipment.json"),
    ),
    (
        "energy-meter",
        include_str!("../../equipment/energy-meter/equipment.json"),
    ),
    (
        "entrance",
        include_str!("../../equipment/entrance/equipment.json"),
    ),
    (
        "evaporator",
        include_str!("../../equipment/evaporator/equipment.json"),
    ),
    (
        "floor-board",
        include_str!("../../equipment/floor-board/equipment.json"),
    ),
    (
        "freezer-island",
        include_str!("../../equipment/freezer-island/equipment.json"),
    ),
    (
        "gas-cooler",
        include_str!("../../equipment/gas-cooler/equipment.json"),
    ),
    (
        "heat-source",
        include_str!("../../equipment/heat-source/equipment.json"),
    ),
    (
        "hot-water-station",
        include_str!("../../equipment/hot-water-station/equipment.json"),
    ),
    (
        "lighting",
        include_str!("../../equipment/lighting/equipment.json"),
    ),
    (
        "main-switchboard",
        include_str!("../../equipment/main-switchboard/equipment.json"),
    ),
    (
        "modbus-gateway",
        include_str!("../../equipment/modbus-gateway/equipment.json"),
    ),
    (
        "plug-in-cabinet",
        include_str!("../../equipment/plug-in-cabinet/equipment.json"),
    ),
    (
        "radiator",
        include_str!("../../equipment/radiator/equipment.json"),
    ),
    (
        "refrigeration-plant",
        include_str!("../../equipment/refrigeration-plant/equipment.json"),
    ),
    (
        "room-cooler",
        include_str!("../../equipment/room-cooler/equipment.json"),
    ),
    (
        "room-unit",
        include_str!("../../equipment/room-unit/equipment.json"),
    ),
    (
        "server-rack",
        include_str!("../../equipment/server-rack/equipment.json"),
    ),
    (
        "shut-off-valve",
        include_str!("../../equipment/shut-off-valve/equipment.json"),
    ),
    (
        "sockets",
        include_str!("../../equipment/sockets/equipment.json"),
    ),
    ("tap", include_str!("../../equipment/tap/equipment.json")),
    (
        "tall-freezer",
        include_str!("../../equipment/tall-freezer/equipment.json"),
    ),
    (
        "vav-damper",
        include_str!("../../equipment/vav-damper/equipment.json"),
    ),
    (
        "vav-extract-damper",
        include_str!("../../equipment/vav-extract-damper/equipment.json"),
    ),
    (
        "water-main",
        include_str!("../../equipment/water-main/equipment.json"),
    ),
    (
        "weather-station",
        include_str!("../../equipment/weather-station/equipment.json"),
    ),
];

/// The built-in equipment types.
///
/// # Panics
/// If one of them has a mistake, which a test would have found.
pub fn library() -> Library {
    let types = BUILT_IN.iter().map(|(name, text)| {
        read(name, text, None)
            .unwrap_or_else(|problems| panic!("built-in equipment: {problems:#?}"))
    });
    types.collect()
}

/// Reads the equipment type in `folder`, to put in a [`Library`].
///
/// # Errors
/// All problems found, when the folder does not hold a valid equipment type.
pub fn load(folder: &Path) -> Result<(Id, Arc<EquipmentType>), Vec<Problem>> {
    // Not `file_name`, which has none for a path such as ".".
    let absolute = folder.canonicalize();
    let name = absolute.as_deref().unwrap_or(folder).file_name();
    let name = name.map_or_else(String::new, |it| it.to_string_lossy().into_owned());
    let path = folder.join(FILE);
    let text = fs::read_to_string(&path).map_err(|error| {
        let message = format!("cannot read {}: {error}", path.display());
        vec![Problem::new(&file_in(&name), "", message)]
    })?;
    // Where its program runs, wherever the simulator is started.
    let folder = path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    read(&name, &text, Some(folder))
}

/// The id of the type in the file that a problem is about.
fn type_in(problem: &Problem) -> &str {
    problem
        .file
        .strip_suffix(&format!("/{FILE}"))
        .unwrap_or_default()
}

/// Reads an equipment type from the name of its folder and the text of its file.
fn read(
    name: &str,
    text: &str,
    folder: Option<PathBuf>,
) -> Result<(Id, Arc<EquipmentType>), Vec<Problem>> {
    let file = file_in(name);
    let id = Id::try_from(name.to_owned()).map_err(|message| {
        let message = format!("the name of the folder is the id of the type, but {message}");
        vec![Problem::new(&file, "", message)]
    })?;
    check_version(&file, text, FORMAT_VERSION).map_err(|problem| vec![problem])?;
    let mut problems = Vec::new();
    let Some(mut equipment) = parse_and_validate::<EquipmentType>(&file, text, &mut problems)
    else {
        return Err(problems);
    };
    equipment.own_file = folder.is_some().then(|| text.to_owned());
    let controller = equipment.controller.as_mut();
    if let Some(program) = controller.and_then(|it| it.program.as_mut()) {
        program.folder = folder;
    }
    problems.extend(check::check(&file, &equipment));
    if problems.is_empty() {
        Ok((id, Arc::new(equipment)))
    } else {
        Err(problems)
    }
}

/// How problems name the file, since every type has one with the same name.
pub(crate) fn file_in(folder: &str) -> String {
    format!("{folder}/{FILE}")
}

/// The JSON Schema of `equipment.json`, as file name and content.
pub fn schema() -> (String, String) {
    let name = FILE.replace(".json", ".schema.json");
    (name, to_text(&schema_for!(EquipmentType)))
}

/// Whether the building has an electricity supply. Without one, everything has power.
pub(crate) fn has_electricity(building: &Building) -> bool {
    electricity::supplies_of(building).next().is_some()
}

/// What is wrong with a building when its equipment is put together, although
/// every value in it is right on its own.
pub(crate) fn problems_in(building: &Building) -> Vec<Problem> {
    plant::impossible_parts(building)
}
