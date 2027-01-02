//! The fields of a building and its BMS setup, by their paths.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value as Json;

use super::super::Problem;
use super::super::file::{FILES, Texts, parse, read_text, texts_in, to_text, write_text};

/// The files of a template, with changes that are only in memory.
#[derive(Clone)]
pub(super) struct Contents {
    folder: PathBuf,
    /// Those that were read so far.
    files: BTreeMap<String, Json>,
}

impl Contents {
    pub fn of(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            files: BTreeMap::new(),
        }
    }

    /// The content of a file, for example `bms/control.json`.
    pub fn get(&mut self, file: &str) -> Result<&mut Json, Problem> {
        if !self.files.contains_key(file) {
            let json = parse(file, &read_text(&self.folder, file)?)?;
            self.files.insert(file.to_owned(), json);
        }
        Ok(self.files.get_mut(file).expect("it was just read"))
    }

    /// The files of the building, with the changes.
    pub fn texts(&self) -> Texts {
        let mut texts = texts_in(&self.folder);
        for file in FILES {
            if let Some(json) = self.files.get(file) {
                texts.insert(file, Ok(to_text(json)));
            }
        }
        texts
    }

    /// Writes the files that are not of the building, if they have been read. The others are
    /// as they were in the template.
    pub fn save_others(&self, folder: &Path) -> Result<(), Problem> {
        let mut others = self.files.iter();
        others.try_for_each(|(file, json)| match FILES.contains(&file.as_str()) {
            true => Ok(()),
            false => write_text(&folder.join(file), &to_text(json)),
        })
    }
}

/// Where the fields are that `path` names, as JSON pointers. A path is for example
/// `rooms[open-office].in_use.*.start`: in the list `rooms` the one with that id, and in
/// `in_use` every field that is there. A number in brackets counts from 0, and `[*]` is
/// everything in a list. What does not have the rest of the path is left out after a star.
pub(super) fn find(json: &Json, path: &str) -> Vec<String> {
    let path = path.replace('[', ".[");
    let mut found = vec![(String::new(), json)];
    for step in path.split('.') {
        let step = step
            .strip_prefix('[')
            .and_then(|it| it.strip_suffix(']'))
            .map_or(Step::Field(step), Step::Item);
        found = found
            .into_iter()
            .flat_map(|(at, json)| {
                let next = step.of(json).into_iter();
                next.map(move |(name, json)| (format!("{at}/{}", escaped(&name)), json))
            })
            .collect();
    }
    found.into_iter().map(|(at, _)| at).collect()
}

#[derive(Clone, Copy)]
enum Step<'a> {
    Field(&'a str),
    Item(&'a str),
}

impl Step<'_> {
    fn of<'j>(&self, json: &'j Json) -> Vec<(String, &'j Json)> {
        match (self, json) {
            (Self::Field("*"), Json::Object(fields)) => {
                fields.iter().map(|(name, it)| (name.clone(), it)).collect()
            }
            (Self::Field(name), Json::Object(fields)) => {
                let field = fields.get(*name);
                field
                    .map(|it| ((*name).to_owned(), it))
                    .into_iter()
                    .collect()
            }
            (Self::Item(wanted), Json::Array(items)) => {
                let items = items.iter().enumerate();
                let items = items.filter(|(index, it)| {
                    *wanted == "*" || wanted.parse() == Ok(*index) || it["id"] == **wanted
                });
                items.map(|(index, it)| (index.to_string(), it)).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// As a JSON pointer wants it.
fn escaped(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

/// Whether both say the same. 7 and 7.0 do.
pub(super) fn is_same(a: &Json, b: &Json) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_path_finds_things_by_id_by_number_and_by_star() {
        let json = json!({
            "rooms": [
                { "id": "hall", "in_use": { "monday": { "start": 7 }, "friday": { "start": 8 } } },
                { "id": "store" },
                { "id": "shop", "in_use": { "sunday": { "start": 9 } } },
            ],
            "layers": [{ "size": 1 }, { "size": 2 }],
        });
        for (path, expected) in [
            ("layers[1].size", vec!["/layers/1/size"]),
            ("layers[2].size", vec![]),
            (
                "rooms[shop].in_use.sunday.start",
                vec!["/rooms/2/in_use/sunday/start"],
            ),
            (
                "rooms[hall].in_use.*.start",
                vec![
                    "/rooms/0/in_use/monday/start",
                    "/rooms/0/in_use/friday/start",
                ],
            ),
            (
                "rooms[*].in_use.*.start",
                vec![
                    "/rooms/0/in_use/monday/start",
                    "/rooms/0/in_use/friday/start",
                    "/rooms/2/in_use/sunday/start",
                ],
            ),
            ("rooms.hall", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(find(&json, path), expected, "{path}");
        }
    }
}
