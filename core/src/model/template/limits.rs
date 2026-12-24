//! What is normal in a template: how cold and how warm each room may get. The program does
//! nothing with it. `tests/templates/run.mjs` compares a week from each saved moment with it.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::file::ROOMS;
use super::super::{Id, Problem};
use super::FILE;
use super::fields::Contents;

/// The normal temperatures in the week after a saved moment.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NormalTemperatures {
    /// One of the saved moments of the template, for example `moments/winter.json`.
    pub moment: String,
    /// By the id of the room. Every room must be here.
    pub rooms: BTreeMap<Id, Limits>,
}

/// The air must be from `min_c` to `max_c`, on average over each hour.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// °C
    pub min_c: f64,
    /// °C
    pub max_c: f64,
    /// Why these are the limits.
    pub reason: String,
}

/// Finds what is wrong with the limits. `moments` are those of the template.
pub(super) fn check(
    all: &[NormalTemperatures],
    moments: &[&str],
    contents: &mut Contents,
    problems: &mut Vec<Problem>,
) {
    if all.is_empty() {
        return;
    }
    let rooms: BTreeSet<String> = match contents.get(ROOMS) {
        Ok(json) => {
            let rooms = json["rooms"].as_array().into_iter().flatten();
            let ids = rooms.filter_map(|it| it["id"].as_str());
            ids.map(ToOwned::to_owned).collect()
        }
        Err(problem) => return problems.push(problem),
    };
    let mut seen = BTreeSet::new();
    for (index, normal) in all.iter().enumerate() {
        let field = format!("normal_temperatures[{index}]");
        let mut wrong = |field: String, why: String| problems.push(Problem::new(FILE, field, why));
        if !moments.contains(&normal.moment.as_str()) {
            let why = format!("the template has no saved moment \"{}\"", normal.moment);
            wrong(format!("{field}.moment"), why);
        }
        if !seen.insert(&normal.moment) {
            let why = format!("\"{}\" has limits already", normal.moment);
            wrong(format!("{field}.moment"), why);
        }
        for (room, limits) in &normal.rooms {
            let field = format!("{field}.rooms.{room}");
            if !rooms.contains(room.as_str()) {
                wrong(field, format!("there is no room \"{room}\""));
            } else if limits.min_c >= limits.max_c {
                wrong(field, "min_c must be below max_c".to_owned());
            }
        }
        let has_limits = |it: &&String| normal.rooms.keys().any(|id| id.as_str() == it.as_str());
        for room in rooms.iter().filter(|it| !has_limits(it)) {
            let why = format!("the room \"{room}\" has no limits");
            wrong(format!("{field}.rooms"), why);
        }
    }
}
