//! The options of a template: what can be chosen, and which fields that changes.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::super::file::{FILES, ROOMS};
use super::super::occupancy::Hours;
use super::super::{Id, Problem};
use super::fields::{Contents, find, is_same};
use super::{FILE, is_inside};
use crate::physics::weather::{WeatherYear, years};

/// More would not fit anywhere, and is likely a mistake.
const LONGEST_TEXT: usize = 100;

/// Something that people can choose for a copy. Left at its default, it changes nothing: the
/// files of the template have the defaults already.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateOption {
    pub id: Id,
    /// What people see.
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub kind: OptionKind,
    /// Fields that get a value of their own when something else than the default is chosen.
    /// It is for a `source` that would no longer be true, for example.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Set>,
}

/// What can be chosen, the default, and the fields that follow it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum OptionKind {
    /// Any text of up to 100 letters.
    Text {
        default: String,
        changes: Vec<Field>,
    },
    /// One of several.
    Choice { default: Id, choices: Vec<Choice> },
    /// From when to when, for the days that are open in the template.
    Hours {
        default: Hours,
        /// The earliest start and the latest end.
        within: Hours,
        changes: Vec<PartOfHours>,
    },
    /// How many people work in the building at most. They are shared between the rooms as in
    /// the template, with at least one in each. The fields are the `area-per-person` of
    /// those rooms.
    People {
        default: u32,
        min: u32,
        max: u32,
        changes: Vec<Field>,
        /// What is made for the people of a room, such as the size of a damper.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        made_for: Vec<PeopleOfRoom>,
    },
    /// The place and the year of the weather. There is a choice for each year that comes
    /// with the program.
    Weather {
        default: Id,
        changes: Vec<PartOfWeather>,
    },
    /// Something that a copy can have and the template does not, such as more equipment. It is
    /// off at first. Switched on, it adds things and then changes fields, also of what it added.
    Switch {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        adds: Vec<Add>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<Set>,
    },
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: Id,
    /// What people see.
    pub name: String,
    /// The saved moment that a copy with this choice starts from, as a file in the folder of
    /// the template. Only one option can have them, and then each choice needs one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moment: Option<String>,
    pub changes: Vec<Set>,
}

/// One or more fields of a file.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// A file of the building or of its BMS, for example `rooms.json` or `bms/control.json`.
    pub file: String,
    /// The path to the field, for example `rooms[open-office].in_use.*.start`. In brackets
    /// is the id of something in a list, its number from 0, or a star for all of them.
    pub field: String,
}

/// Fields that get how many people work in a room.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PeopleOfRoom {
    /// As in the other changes.
    pub file: String,
    pub field: String,
    /// One of the rooms that the people are shared between.
    pub room: Id,
    /// More of those rooms, when it is made for the people of several. Theirs are added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub and: Vec<Id>,
}

/// Fields and the value that they get.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Set {
    /// As in the other changes.
    pub file: String,
    pub field: String,
    pub value: Json,
}

/// What comes at the end of a list, for example more equipment with its connections.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Add {
    /// As in the other changes.
    pub file: String,
    /// The path to one list, for example `equipment`.
    pub list: String,
    /// Written as in the file itself. None can have an id that is in the list already.
    pub items: Vec<Json>,
}

/// Fields that get the start or the end of the hours.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PartOfHours {
    /// As in the other changes.
    pub file: String,
    pub field: String,
    pub part: HoursPart,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HoursPart {
    Start,
    End,
}

/// Fields that get something about the weather.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PartOfWeather {
    /// As in the other changes.
    pub file: String,
    pub field: String,
    pub part: WeatherPart,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WeatherPart {
    /// The id of the year, for example `stockholm-2019`.
    Year,
    /// The day that is in the field, but in that year.
    Day,
    /// The name of the place.
    Place,
    Latitude,
    Longitude,
}

/// What someone has chosen for an option.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(
    untagged,
    expecting = "expected a number, a text, true or false, or hours with a start and an end"
)]
pub enum Chosen {
    /// Whether something is on.
    Switch(bool),
    /// How many people.
    Number(f64),
    /// A text, or the id of a choice or of a year of weather.
    Text(String),
    Hours(Hours),
}

/// A field that gets a value.
struct Write<'a> {
    file: &'a str,
    /// A JSON pointer.
    at: String,
    value: Json,
}

/// Makes the changes of everything that is not at its default.
pub(super) fn apply(
    options: &[TemplateOption],
    chosen: &BTreeMap<Id, Chosen>,
    contents: &mut Contents,
) -> Result<(), String> {
    if let Some(id) = chosen
        .keys()
        .find(|id| options.iter().all(|it| it.id != **id))
    {
        return Err(format!("the template has no option \"{id}\""));
    }
    let mut chosen: Vec<_> = options
        .iter()
        .filter_map(|it| Some((it, chosen.get(&it.id)?)))
        .collect();
    // It moves a day to its own year, and another option may set that day.
    chosen.sort_by_key(|(it, _)| matches!(it.kind, OptionKind::Weather { .. }));
    for (option, value) in chosen {
        let in_option = |why| format!("{}: {why}", option.name);
        option.kind.check(value).map_err(in_option)?;
        if option.kind.is_default(value) {
            continue;
        }
        // Before the rest, which can be about what it adds.
        option.kind.add(contents).map_err(in_option)?;
        let mut writes = option.kind.writes(value, contents).map_err(in_option)?;
        writes.extend(sets(&option.also, contents).map_err(in_option)?);
        for Write { file, at, value } in writes {
            let json = contents.get(file).map_err(|it| it.to_string())?;
            *json.pointer_mut(&at).expect("it was just found") = value;
        }
    }
    Ok(())
}

/// The option that decides which saved moment a copy starts from.
pub(super) fn with_moment(options: &[TemplateOption]) -> Option<&TemplateOption> {
    options.iter().find(|it| it.moments().next().is_some())
}

/// Finds what is wrong with the options. The files must have what they say.
pub(super) fn check(
    options: &[TemplateOption],
    contents: &mut Contents,
    problems: &mut Vec<Problem>,
) {
    let mut ids = BTreeSet::new();
    let mut has_moments = false;
    for (index, option) in options.iter().enumerate() {
        let mut wrong = |why: String| {
            let field = format!("options[{index}]");
            problems.push(Problem::new(FILE, field, format!("{}: {why}", option.id)));
        };
        if !ids.insert(&option.id) {
            wrong("there are two options with this id".to_owned());
        }
        if option.moments().next().is_some() {
            if has_moments {
                wrong("another option has saved moments already".to_owned());
            }
            has_moments = true;
        }
        if let Err(why) = option.check(contents) {
            wrong(why);
        }
    }
}

impl TemplateOption {
    /// The name of a copy, which these fields have.
    pub(super) fn name(default: &str, changes: &[(&str, &str)]) -> Self {
        let changes = changes.iter().map(|(file, field)| Field {
            file: (*file).to_owned(),
            field: (*field).to_owned(),
        });
        Self {
            id: Id::try_from("name".to_owned()).expect("a valid id"),
            name: "Name".to_owned(),
            description: None,
            kind: OptionKind::Text {
                default: default.to_owned(),
                changes: changes.collect(),
            },
            also: Vec::new(),
        }
    }

    /// The choices that have a saved moment, with its file.
    pub(super) fn moments(&self) -> impl Iterator<Item = (&Id, &str)> {
        let choices = match &self.kind {
            OptionKind::Choice { choices, .. } => choices.as_slice(),
            _ => &[],
        };
        let moments = choices.iter();
        moments.filter_map(|it| Some((&it.id, it.moment.as_deref()?)))
    }

    /// The saved moment for this choice, or for the default.
    pub(super) fn moment(&self, chosen: Option<&Chosen>) -> Option<&str> {
        let OptionKind::Choice { default, .. } = &self.kind else {
            return None;
        };
        let chosen = match chosen {
            Some(Chosen::Text(id)) => id,
            _ => default.as_str(),
        };
        let mut moments = self.moments();
        moments.find_map(|(id, moment)| (id.as_str() == chosen).then_some(moment))
    }

    fn check(&self, contents: &mut Contents) -> Result<(), String> {
        sets(&self.also, contents)?;
        self.kind.check(&self.kind.default())?;
        if let OptionKind::Choice { choices, .. } = &self.kind {
            let ids: BTreeSet<_> = choices.iter().map(|it| &it.id).collect();
            if ids.len() < choices.len() {
                return Err("there are two choices with the same id".to_owned());
            }
            let moments = self.moments().count();
            if moments != 0 && moments != choices.len() {
                return Err("either every choice has a saved moment, or none".to_owned());
            }
            if self.moments().any(|(_, it)| !is_inside(it)) {
                return Err(format!("a saved moment {}", super::OUTSIDE));
            }
            for choice in choices {
                sets(&choice.changes, contents)?;
            }
        }
        if let OptionKind::Switch { adds, changes } = &self.kind {
            // What it adds is only in a copy, so the files here stay as they are.
            let mut changed = contents.clone();
            self.kind.add(&mut changed)?;
            sets(changes, &mut changed)?;
            if adds.is_empty() && changes.is_empty() {
                return Err("it does nothing when it is on".to_owned());
            }
        }
        if let OptionKind::People { min, max, .. } = &self.kind {
            for people in [min, max] {
                self.kind
                    .writes(&Chosen::Number((*people).into()), contents)?;
            }
        }
        self.kind.check_default(contents)
    }
}

impl OptionKind {
    fn default(&self) -> Chosen {
        match self {
            Self::Text { default, .. } => Chosen::Text(default.clone()),
            Self::Choice { default, .. } | Self::Weather { default, .. } => {
                Chosen::Text(default.to_string())
            }
            Self::Hours { default, .. } => Chosen::Hours(*default),
            Self::People { default, .. } => Chosen::Number((*default).into()),
            Self::Switch { .. } => Chosen::Switch(false),
        }
    }

    fn is_default(&self, chosen: &Chosen) -> bool {
        *chosen == self.default()
    }

    /// Why this cannot be chosen.
    fn check(&self, chosen: &Chosen) -> Result<(), String> {
        match (self, chosen) {
            (Self::Text { .. }, Chosen::Text(text)) => check_text(text),
            (Self::Choice { choices, .. }, Chosen::Text(id)) => {
                one_of(id, choices.iter().map(|it| &it.id))
            }
            (Self::Weather { .. }, Chosen::Text(id)) => one_of(id, years().keys()),
            (Self::Hours { within, .. }, Chosen::Hours(hours)) => {
                let (start, end) = within.as_texts();
                let fits = hours.are_within(within);
                let why = || format!("the hours must be from {start} to {end}");
                fits.then_some(()).ok_or_else(why)
            }
            (Self::People { min, max, .. }, Chosen::Number(people)) => {
                let range = f64::from(*min)..=f64::from(*max);
                let fits = range.contains(people) && people.fract() == 0.0;
                let why = || format!("must be a whole number from {min} to {max}");
                fits.then_some(()).ok_or_else(why)
            }
            (Self::Switch { .. }, Chosen::Switch(_)) => Ok(()),
            (Self::Switch { .. }, _) => Err("must be true or false".to_owned()),
            (Self::Hours { .. }, _) => Err("must have a start and an end".to_owned()),
            (Self::People { .. }, _) => Err("must be a number".to_owned()),
            (Self::Text { .. } | Self::Choice { .. } | Self::Weather { .. }, _) => {
                Err("must be a text".to_owned())
            }
        }
    }

    /// The files must have the default, because it changes nothing.
    fn check_default(&self, contents: &mut Contents) -> Result<(), String> {
        if let Self::People {
            default,
            changes,
            made_for,
            ..
        } = self
        {
            let rooms = rooms_of(changes, contents)?;
            let people: f64 = rooms.iter().map(|it| it.planned().round()).sum();
            if people != f64::from(*default) {
                return Err(format!(
                    "the default is {default} people, but the rooms have {people}"
                ));
            }
            for PeopleOfRoom {
                file,
                field,
                room,
                and,
            } in made_for
            {
                let all = [room].into_iter().chain(and);
                let planned = all.map(|it| Ok(rooms[place_of(it, &rooms)?].planned()));
                let planned = planned.sum::<Result<f64, String>>()?;
                for at in places(file, field, contents)? {
                    let json = contents.get(file).map_err(|it| it.to_string())?;
                    let now = json.pointer(&at).expect("it was just found");
                    let is_right = |it: f64| (it - planned).abs() < 0.05;
                    if !now.as_f64().is_some_and(is_right) {
                        return Err(format!(
                            "{room} has {planned} people, but {file} has {now} at {at}"
                        ));
                    }
                }
            }
            return Ok(());
        }
        for Write { file, at, value } in self.writes(&self.default(), contents)? {
            let json = contents.get(file).map_err(|it| it.to_string())?;
            let now = json.pointer(&at).expect("it was just found");
            // A place can be given more roughly than in the weather.
            let is_place = matches!(self, Self::Weather { .. }) && !value.is_string();
            if !is_place && !is_same(now, &value) {
                return Err(format!(
                    "the default is {value}, but {file} has {now} at {at}"
                ));
            }
        }
        Ok(())
    }

    /// Adds what this has besides its changes, when it is on.
    fn add(&self, contents: &mut Contents) -> Result<(), String> {
        let Self::Switch { adds, .. } = self else {
            return Ok(());
        };
        for Add { file, list, items } in adds {
            let places = places(file, list, contents)?;
            let json = contents.get(file).map_err(|it| it.to_string())?;
            let found = match places.as_slice() {
                [at] => json.pointer_mut(at).and_then(Json::as_array_mut),
                _ => None,
            };
            let found = found.ok_or_else(|| format!("{list} in {file} is not one list"))?;
            for item in items {
                let id = item.get("id");
                if id.is_some() && found.iter().any(|it| it.get("id") == id) {
                    return Err(format!("{file} has {} already", item["id"]));
                }
                found.push(item.clone());
            }
        }
        Ok(())
    }

    /// What to write where for `chosen`, which was checked. What it adds must be there.
    fn writes(&self, chosen: &Chosen, contents: &mut Contents) -> Result<Vec<Write<'_>>, String> {
        let mut writes = Vec::new();
        match (self, chosen) {
            (Self::Text { changes, .. }, Chosen::Text(text)) => {
                for Field { file, field } in changes {
                    for at in places(file, field, contents)? {
                        let value = text.trim().into();
                        writes.push(Write { file, at, value });
                    }
                }
            }
            (Self::Choice { choices, .. }, Chosen::Text(id)) => {
                let choice = choices.iter().find(|it| it.id.as_str() == id);
                writes = sets(&choice.expect("it was checked").changes, contents)?;
            }
            (Self::Switch { changes, .. }, Chosen::Switch(is_on)) => {
                if *is_on {
                    writes = sets(changes, contents)?;
                }
            }
            (Self::Hours { changes, .. }, Chosen::Hours(hours)) => {
                let (start, end) = hours.as_texts();
                for PartOfHours { file, field, part } in changes {
                    let value = match part {
                        HoursPart::Start => &start,
                        HoursPart::End => &end,
                    };
                    for at in places(file, field, contents)? {
                        let value = value.as_str().into();
                        writes.push(Write { file, at, value });
                    }
                }
            }
            (
                Self::People {
                    changes, made_for, ..
                },
                Chosen::Number(people),
            ) => {
                let rooms = rooms_of(changes, contents)?;
                let shares = share(*people, &rooms)?;
                for PeopleOfRoom {
                    file,
                    field,
                    room,
                    and,
                } in made_for
                {
                    let all = [room].into_iter().chain(and);
                    let people = all.map(|it| Ok(shares[place_of(it, &rooms)?]));
                    let people = people.sum::<Result<f64, String>>()?;
                    for at in places(file, field, contents)? {
                        let value = json!(people);
                        writes.push(Write { file, at, value });
                    }
                }
                for (room, people) in rooms.iter().zip(shares) {
                    writes.push(Write {
                        file: ROOMS,
                        at: room.at.clone(),
                        value: json!(area_per_person(room.area, people)),
                    });
                }
            }
            (Self::Weather { changes, .. }, Chosen::Text(id)) => {
                let year = &years()[id.as_str()];
                for PartOfWeather { file, field, part } in changes {
                    for at in places(file, field, contents)? {
                        let json = contents.get(file).map_err(|it| it.to_string())?;
                        let value = part.of(id, year, &json.pointer(&at).cloned())?;
                        writes.push(Write { file, at, value });
                    }
                }
            }
            _ => unreachable!("it was checked"),
        }
        Ok(writes)
    }
}

impl WeatherPart {
    /// What the field gets that has `now`.
    fn of(self, id: &str, year: &WeatherYear, now: &Option<Json>) -> Result<Json, String> {
        Ok(match self {
            Self::Year => id.into(),
            Self::Place => year.place().into(),
            Self::Latitude => year.latitude().into(),
            Self::Longitude => year.longitude().into(),
            Self::Day => {
                let now = now.as_ref().and_then(Json::as_str);
                let day = now.and_then(|it| it.parse::<NaiveDate>().ok());
                let day = day.ok_or("the field for the day has no date")?;
                json!(year.same_day(day))
            }
        })
    }
}

/// Whether this can be the name of something.
pub(super) fn check_text(text: &str) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        Err("must not be empty".to_owned())
    } else if text.chars().count() > LONGEST_TEXT {
        Err(format!("must have at most {LONGEST_TEXT} letters"))
    } else if text.chars().any(char::is_control) {
        Err("must be on one line".to_owned())
    } else {
        Ok(())
    }
}

fn one_of<'a>(id: &str, known: impl Iterator<Item = &'a Id>) -> Result<(), String> {
    let known: Vec<_> = known.map(Id::as_str).collect();
    if known.contains(&id) {
        Ok(())
    } else {
        Err(format!("there is no \"{id}\". Known: {}", known.join(", ")))
    }
}

/// Where the fields are. There must be at least one.
fn places(file: &str, field: &str, contents: &mut Contents) -> Result<Vec<String>, String> {
    let is_known = FILES.contains(&file) || (file.starts_with("bms/") && is_inside(file));
    if !is_known {
        return Err(format!(
            "\"{file}\" is not a file of the building or in \"bms/\""
        ));
    }
    let found = find(contents.get(file).map_err(|it| it.to_string())?, field);
    if found.is_empty() {
        return Err(format!("{file} has no field {field}"));
    }
    Ok(found)
}

fn sets<'a>(sets: &'a [Set], contents: &mut Contents) -> Result<Vec<Write<'a>>, String> {
    let mut writes = Vec::new();
    for Set { file, field, value } in sets {
        let places = places(file, field, contents)?.into_iter();
        writes.extend(places.map(|at| Write {
            file,
            at,
            value: value.clone(),
        }));
    }
    Ok(writes)
}

/// A room where people work.
struct Workplace {
    id: String,
    /// Where its `area-per-person` is.
    at: String,
    /// Of the floor, in m².
    area: f64,
    /// In m².
    area_per_person: f64,
}

impl Workplace {
    /// How many people there are now. It need not be a whole number.
    fn planned(&self) -> f64 {
        self.area / self.area_per_person
    }

    /// One for each m², as in [`Room::most_people`](super::super::room::Room::most_people).
    fn most(&self) -> f64 {
        self.area.ceil()
    }
}

/// The rooms with these fields. One without hours of use never has anybody in it.
fn rooms_of(changes: &[Field], contents: &mut Contents) -> Result<Vec<Workplace>, String> {
    let mut rooms = Vec::new();
    for Field { file, field } in changes {
        for at in places(file, field, contents)? {
            let json = contents.get(file).map_err(|it| it.to_string())?;
            let is_right = file == ROOMS && at.ends_with("/settings/area-per-person/value");
            // `/rooms/1/settings/…`
            let room = at.match_indices('/').nth(2).map(|(end, _)| &at[..end]);
            let room = room.and_then(|it| json.pointer(it));
            let room = room
                .filter(|_| is_right)
                .ok_or_else(|| format!("{field} in {file} is not the area-per-person of a room"))?;
            if room.get("in_use").is_none() {
                continue;
            }
            let number = |path: &str| room.pointer(path).and_then(Json::as_f64);
            let area = number("/size/width_m").zip(number("/size/depth_m"));
            let area_per_person = number("/settings/area-per-person/value");
            let (Some((width, depth)), Some(area_per_person)) = (area, area_per_person) else {
                return Err(format!("{at} in {file} is in a room without a size"));
            };
            let id = room.get("id").and_then(Json::as_str).unwrap_or_default();
            rooms.push(Workplace {
                id: id.to_owned(),
                at,
                area: width * depth,
                area_per_person,
            });
        }
    }
    Ok(rooms)
}

/// Which of the rooms this is.
fn place_of(room: &Id, rooms: &[Workplace]) -> Result<usize, String> {
    let place = rooms.iter().position(|it| it.id == room.as_str());
    place
        .ok_or_else(|| format!("{room} is not one of the rooms that the people are shared between"))
}

/// Shares `people` between the rooms, in proportion to how many there are now. Each room
/// gets a whole number, and at least one.
fn share(people: f64, rooms: &[Workplace]) -> Result<Vec<f64>, String> {
    let mut shares = vec![1.0; rooms.len()];
    let mut left = people - rooms.len() as f64;
    if left < 0.0 {
        return Err(format!(
            "{people} people are too few for {} rooms",
            rooms.len()
        ));
    }
    while left > 0.0 {
        // The method of Sainte-Laguë: the next one goes where there are fewest for its size.
        let claim = |i: usize| rooms[i].planned() / (shares[i] + 0.5);
        let free = (0..rooms.len()).filter(|&i| shares[i] < rooms[i].most());
        let next = free.reduce(|best, i| if claim(i) > claim(best) { i } else { best });
        let next = next.ok_or_else(|| format!("{people} people are too many for the rooms"))?;
        shares[next] += 1.0;
        left -= 1.0;
    }
    Ok(shares)
}

/// The area for each person that gives this many, with as few decimals as that needs.
fn area_per_person(area: f64, people: f64) -> f64 {
    let exact = area / people;
    let rounded = (1..=6).map(|decimals| {
        let scale = 10_f64.powi(decimals);
        (exact * scale).round() / scale
    });
    let mut right = rounded.filter(|it| (area / it).round() == people);
    right.next().unwrap_or(exact)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rooms(rooms: &[(f64, f64)]) -> Vec<Workplace> {
        let rooms = rooms.iter().map(|&(area, area_per_person)| Workplace {
            id: String::new(),
            at: String::new(),
            area,
            area_per_person,
        });
        rooms.collect()
    }

    #[test]
    fn every_person_gets_a_room_and_every_room_a_person() {
        let rooms = rooms(&[(168.0, 20.0), (72.0, 20.0), (60.0, 20.0)]);
        for total in 3..=300 {
            let shares = share(total.into(), &rooms).expect("there is room");
            assert_eq!(shares.iter().sum::<f64>(), f64::from(total));
            for (room, people) in rooms.iter().zip(shares) {
                assert!((1.0..=room.most()).contains(&people));
                let area = area_per_person(room.area, people);
                assert_eq!((room.area / area).round(), people, "{area} m²");
            }
        }
        assert_eq!(share(15.0, &rooms), Ok(vec![8.0, 4.0, 3.0]));
        assert!(share(2.0, &rooms).is_err());
        assert!(share(301.0, &rooms).is_err());
    }

    /// There may be only one place to choose from, so this is about another one.
    #[test]
    fn the_weather_of_another_place_keeps_the_day() {
        let text = include_str!("../../../../assets/weather/stockholm-2019.csv");
        let text = text
            .replace("2019-", "2018-")
            .replace("Stockholm\n", "Kiruna\n");
        let text = text.replace("latitude: 59.3417", "latitude: 67.827");
        let year = WeatherYear::read(&text).expect("a year");
        let day = Some(json!("2019-07-15"));
        for (part, expected) in [
            (WeatherPart::Year, json!("kiruna-2018")),
            (WeatherPart::Place, json!("Kiruna")),
            (WeatherPart::Latitude, json!(67.827)),
            (WeatherPart::Day, json!("2018-07-15")),
        ] {
            assert_eq!(
                part.of("kiruna-2018", &year, &day),
                Ok(expected),
                "{part:?}"
            );
        }
        assert!(WeatherPart::Day.of("kiruna-2018", &year, &None).is_err());
    }
}
