//! Templates: complete, ready-made buildings that people copy.
//!
//! A template is the folder of a building with a `template.json` beside its files. That
//! says what someone can choose for a copy, and which fields of the building or of the
//! setup of its BMS each [`TemplateOption`] changes. The program knows only the kinds of options, and
//! nothing about any one template.
//!
//! A copy is a building of its own. It has no link to the template, and only remembers
//! which [`TemplateVersion`] it came from. Nothing here writes in a template, except
//! [`Template::make_moments`], which is for those who make one.

mod fields;
mod limits;
mod options;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use garde::Validate;
use schemars::{JsonSchema, Schema, schema_for};
use serde::{Deserialize, Serialize};

use super::file::{self, EQUIPMENT, FILES, check_version, parse_and_validate, read_text, to_text};
use super::moment::SavedMoment;
use super::upgrade::UPGRADES;
use super::{Building, Id, OUTDOOR, Problem};
use crate::clock::{Mode, steps_in};
use crate::equipment::Library;
use crate::link::user_folder;
use crate::points::{Kind, PointId, Values};
use crate::simulation::Simulation;
use fields::Contents;
pub use limits::{Limits, NormalTemperatures};
pub use options::{
    Add, Choice, Chosen, HoursPart, OptionKind, PartOfHours, PartOfWeather, Set, TemplateOption,
    WeatherPart,
};

/// The version of the format of `template.json` that this program reads and writes.
pub const FORMAT_VERSION: u32 = 1;

pub(super) const FILE: &str = "template.json";

const BMS_PROJECT: &str = "bms/project.json";
/// What a BMS stores while it runs. It is about one run, and not part of its setup.
const BMS_DATA: &str = "bms/data";
/// The folder for saved moments, in a building and in a template.
const MOMENTS: &str = "moments";
/// The moment that a copy starts from.
const START: &str = "moments/start.json";

/// Which template a building was copied from.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateVersion {
    /// The name of its folder.
    pub id: Id,
    pub version: u32,
}

/// What a template is, and what can be chosen for a copy of it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, Validate)]
#[garde(allow_unvalidated)]
#[serde(deny_unknown_fields)]
struct TemplateFile {
    /// The version of the format of this file.
    format_version: u32,
    /// What people see in the list of templates.
    #[garde(length(min = 1))]
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    /// The version of the template. Raise it with every change that people should know of.
    version: u32,
    /// A picture of the building, as a file in the folder of the template.
    #[serde(skip_serializing_if = "Option::is_none")]
    picture: Option<String>,
    /// The saved moment that a copy starts from, as a file in the folder of the template.
    /// A choice of an option can have another one. Without any, a copy begins at its start.
    #[serde(skip_serializing_if = "Option::is_none")]
    moment: Option<String>,
    /// What can be chosen for a copy, in the order in which people are asked.
    options: Vec<TemplateOption>,
    /// How cold and how warm each room may get, for the test of the template. Give it for
    /// every saved moment.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    normal_temperatures: Vec<NormalTemperatures>,
}

/// The JSON Schema of `template.json`.
pub(super) fn schema() -> Schema {
    schema_for!(TemplateFile)
}

/// A template that has no mistakes in its `template.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    id: Id,
    folder: PathBuf,
    file: TemplateFile,
}

/// The templates in a folder.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// Those without mistakes, in the order of their ids.
    pub templates: Vec<Template>,
    /// What is wrong with the others. Each file is named with the folder of its template.
    pub problems: Vec<Problem>,
}

/// A building that was just made from a template.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Copied {
    pub folder: PathBuf,
    /// The saved moment to run it from.
    pub moment: Option<PathBuf>,
    /// The equipment that an option added, which the setup of the BMS does not know yet.
    pub added: Vec<Id>,
}

/// Where the user of this computer keeps own templates. It may not be there yet.
pub fn folder_of_user() -> Option<PathBuf> {
    Some(user_folder()?.join("templates"))
}

/// Finds the templates in `folder`: each folder in it that has a `template.json`.
pub fn all_in(folder: &Path) -> Found {
    let mut found = Found::default();
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut folders: Vec<_> = entries.map(|it| it.path()).collect();
    folders.retain(|it| it.join(FILE).is_file() && !is_unfinished(it));
    folders.sort();
    for folder in folders {
        match Template::load(&folder) {
            Ok(template) => found.templates.push(template),
            Err(problems) => {
                let name = name_of(&folder);
                found
                    .problems
                    .extend(problems.into_iter().map(|it| Problem {
                        file: format!("{name}/{}", it.file),
                        ..it
                    }));
            }
        }
    }
    found
}

impl Template {
    /// Reads the template in `folder`. Its building is checked when it is copied.
    ///
    /// # Errors
    /// All problems found in its `template.json`.
    pub fn load(folder: &Path) -> Result<Self, Vec<Problem>> {
        let id = Id::try_from(name_of(folder));
        let id = id.map_err(|why| vec![Problem::new(FILE, "", format!("its folder: {why}"))])?;
        Self::read(folder, id)
    }

    fn read(folder: &Path, id: Id) -> Result<Self, Vec<Problem>> {
        let text = read_text(folder, FILE).and_then(|text| {
            check_version(FILE, &text, FORMAT_VERSION)?;
            Ok(text)
        });
        let text = text.map_err(|problem| vec![problem])?;
        let mut problems = Vec::new();
        let Some(file) = parse_and_validate::<TemplateFile>(FILE, &text, &mut problems) else {
            return Err(problems);
        };
        for (field, path) in [("picture", &file.picture), ("moment", &file.moment)] {
            if path.as_ref().is_some_and(|it| !is_inside(it)) {
                problems.push(Problem::new(FILE, field, OUTSIDE));
            }
        }
        let mut contents = Contents::of(folder);
        options::check(&file.options, &mut contents, &mut problems);
        let of_options = file.options.iter().flat_map(|it| it.moments());
        let moments = of_options.map(|(_, moment)| moment);
        let moments: Vec<_> = moments.chain(file.moment.as_deref()).collect();
        let normal = &file.normal_temperatures;
        limits::check(normal, &moments, &mut contents, &mut problems);
        if problems.is_empty() {
            Ok(Self {
                id,
                folder: folder.to_owned(),
                file,
            })
        } else {
            Err(problems)
        }
    }

    /// The name of its folder.
    pub fn id(&self) -> &Id {
        &self.id
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn name(&self) -> &str {
        &self.file.name
    }

    pub fn description(&self) -> Option<&str> {
        self.file.description.as_deref()
    }

    pub fn version(&self) -> u32 {
        self.file.version
    }

    pub fn picture(&self) -> Option<PathBuf> {
        Some(self.folder.join(self.file.picture.as_ref()?))
    }

    pub fn options(&self) -> &[TemplateOption] {
        &self.file.options
    }

    /// What its test compares the rooms with.
    pub fn normal_temperatures(&self) -> &[NormalTemperatures] {
        &self.file.normal_temperatures
    }

    /// Makes a building of its own in the folder `to`, which must be new or empty. An option
    /// that is not in `chosen` keeps its default, and then changes nothing.
    ///
    /// # Errors
    /// Why there can be no such copy. There is then nothing in `to`.
    pub fn copy(
        &self,
        to: &Path,
        chosen: &BTreeMap<Id, Chosen>,
        library: &Library,
    ) -> Result<Copied, String> {
        let to = std::path::absolute(to).map_err(|error| cannot_make(to, &error))?;
        let own = std::path::absolute(&self.folder);
        if own.is_ok_and(|own| to.starts_with(own)) {
            return Err("a copy cannot be inside its template. Choose another folder".to_owned());
        }
        let (contents, mut building) = self.with(chosen, library)?;
        let added = self.added_to(&building);
        building.template = Some(TemplateVersion {
            id: self.id.clone(),
            version: self.file.version,
        });
        let moment = self.moment_for(&building, chosen, library)?;

        let start = moment.as_ref().map(|_| to.join(START));
        make_folder(&to, |new| {
            self.copy_other_files(new)?;
            file::save(&building, new).map_err(|it| it.to_string())?;
            contents.save_others(new).map_err(|it| it.to_string())?;
            match moment {
                Some(moment) => save_start(&moment, new),
                None => Ok(()),
            }
        })?;
        Ok(Copied {
            folder: to,
            moment: start,
            added,
        })
    }

    /// The equipment of `building` that the template does not have.
    fn added_to(&self, building: &Building) -> Vec<Id> {
        let mut contents = Contents::of(&self.folder);
        let own = contents.get(EQUIPMENT).ok();
        let own = own.and_then(|it| it["equipment"].as_array());
        let is_own = |id: &Id| own.is_some_and(|all| all.iter().any(|it| it["id"] == id.as_str()));
        let ids = building.equipment().iter().map(|it| it.id.clone());
        ids.filter(|id| !is_own(id)).collect()
    }

    /// The files and the building, with these options.
    fn with(
        &self,
        chosen: &BTreeMap<Id, Chosen>,
        library: &Library,
    ) -> Result<(Contents, Building), String> {
        let mut contents = Contents::of(&self.folder);
        options::apply(&self.file.options, chosen, &mut contents)?;
        let building = file::build(contents.texts(), library, UPGRADES).map_err(in_lines)?;
        Ok((contents, building))
    }

    /// The moment that `building` starts from, which is a copy with these options.
    ///
    /// The moment in the template was saved without most of them. What the copy starts
    /// with otherwise, such as another number of people, must win over what was saved.
    fn moment_for(
        &self,
        building: &Building,
        chosen: &BTreeMap<Id, Chosen>,
        library: &Library,
    ) -> Result<Option<SavedMoment>, String> {
        let choosing = options::with_moment(&self.file.options);
        let of_choice = choosing.and_then(|it| it.moment(chosen.get(&it.id)));
        let Some(file) = of_choice.or(self.file.moment.as_deref()) else {
            return Ok(None);
        };
        let mut moment = SavedMoment::load(&self.folder.join(file)).map_err(|it| it.to_string())?;
        let only = choosing.and_then(|it| Some((it.id.clone(), chosen.get(&it.id)?.clone())));
        let (_, saved) = self.with(&only.into_iter().collect(), library)?;
        moment.check_is_of(&saved)?;

        moment.give_to(building);
        let before = first_values(&saved);
        for (point, values) in first_values(building) {
            if before.get(&point) != Some(&values) {
                moment.forget_point(&point);
            }
        }
        // It goes on from there, and is saved again as a moment that fits the copy.
        let clock = Simulation::start_from(building.clone(), &moment)?;
        let now = clock.control().status().now;
        Ok(Some(clock.simulated().save_moment(now)))
    }

    /// Everything in the folder that is not about the template itself, for example the setup
    /// of the BMS.
    fn copy_other_files(&self, new: &Path) -> Result<(), String> {
        let picture = self.file.picture.as_ref();
        copy_all(&self.folder, new, &|path| {
            let is_ours = path == Path::new(FILE) || path == Path::new(MOMENTS);
            let is_picture = picture.is_some_and(|it| path == Path::new(it));
            // The building writes its own.
            let is_building = FILES.iter().any(|it| path == Path::new(it));
            !(is_ours || is_picture || is_building || is_of_a_run(path))
        })
    }

    /// Makes the saved moments again: each is the building after it has run for `time` from
    /// its start, without a BMS. Without that, everything keeps the setpoints that it
    /// starts with. Returns the files.
    ///
    /// # Errors
    /// What is wrong in the template, or which file cannot be written.
    pub fn make_moments(&self, time: Duration, library: &Library) -> Result<Vec<PathBuf>, String> {
        let mut moments = Vec::new();
        if let Some(moment) = &self.file.moment {
            moments.push((moment.as_str(), BTreeMap::new()));
        }
        if let Some(option) = options::with_moment(&self.file.options) {
            for (choice, moment) in option.moments() {
                let chosen = Chosen::Text(choice.to_string());
                moments.push((moment, BTreeMap::from([(option.id.clone(), chosen)])));
            }
        }
        let make = |file: &str, chosen: &BTreeMap<Id, Chosen>| {
            let (_, building) = self.with(chosen, library)?;
            let mut clock = Simulation::start(building);
            clock.control().set_mode(Mode::Batch);
            clock.run_until(steps_in(time));
            let now = clock.control().status().now;
            let file = self.folder.join(file);
            save_moment(&clock.simulated().save_moment(now), &file)?;
            Ok(file)
        };
        // Each is a run of its own, so they can go on at the same time.
        thread::scope(|scope| {
            let make = &make;
            let started = moments.iter();
            let started = started.map(|(file, chosen)| scope.spawn(move || make(file, chosen)));
            let started: Vec<_> = started.collect();
            let ended = started
                .into_iter()
                .map(|it| it.join().expect("no run panics"));
            ended.collect()
        })
    }
}

/// Saves `building` as a template that is called `name`, in a new folder in `parent`. A copy
/// goes on from `moment`. `bms` is the folder with the setup of its BMS, if it has one.
///
/// The template asks only for the name of a copy. Which fields other options change depends
/// on the building, so they can be added by hand in its `template.json`.
///
/// # Errors
/// Why there can be no such template. Nothing that is there already is changed.
pub fn save_as_template(
    building: &Building,
    moment: &SavedMoment,
    bms: Option<&Path>,
    name: &str,
    parent: &Path,
) -> Result<Template, String> {
    let name = name.trim();
    options::check_text(name)?;
    let id = Id::from_name(name);
    let folder = parent.join(id.as_str());
    if folder.exists() {
        return Err(format!(
            "there is already a template in {}. Choose another name, or remove it first",
            folder.display()
        ));
    }
    let bms = bms.filter(|it| it.is_dir());
    make_folder(&folder, |new| {
        file::save(building, new).map_err(|it| it.to_string())?;
        if let Some(bms) = bms {
            let to = new.join("bms");
            fs::create_dir(&to).map_err(|error| cannot_make(&to, &error))?;
            copy_all(bms, &to, &|path| !is_of_a_run(&Path::new("bms").join(path)))?;
        }
        save_start(moment, new)?;

        let mut changes = vec![(file::BUILDING, "name")];
        let project = Contents::of(new).get(BMS_PROJECT).ok().cloned();
        if project.is_some_and(|it| it["name"] == building.name()) {
            changes.push((BMS_PROJECT, "name"));
        }
        let content = TemplateFile {
            format_version: FORMAT_VERSION,
            name: name.to_owned(),
            description: building.description().map(ToOwned::to_owned),
            version: 1,
            picture: None,
            moment: Some(START.to_owned()),
            options: vec![TemplateOption::name(building.name(), &changes)],
            normal_temperatures: Vec::new(),
        };
        file::write_text(&new.join(FILE), &to_text(&content)).map_err(|it| it.to_string())?;
        // Nobody should find out later that it cannot be used.
        Template::read(new, id.clone()).map(drop).map_err(in_lines)
    })?;
    Template::load(&folder).map_err(in_lines)
}

/// What everything that someone sets begins with. The outdoor temperature is not among it: it
/// goes with the weather.
fn first_values(building: &Building) -> BTreeMap<PointId, Values> {
    let clock = Simulation::start(building.clone());
    let points = clock.simulated().points();
    let set = points.iter().filter(|(device, spec, _)| {
        matches!(spec.kind, Kind::Setpoint | Kind::Physical) && device.as_str() != OUTDOOR
    });
    set.map(|(device, spec, values)| (PointId::new(device.clone(), spec.value.id.clone()), values))
        .collect()
}

fn save_start(moment: &SavedMoment, folder: &Path) -> Result<(), String> {
    save_moment(moment, &folder.join(START))
}

fn save_moment(moment: &SavedMoment, file: &Path) -> Result<(), String> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(|error| cannot_make(folder, &error))?;
    }
    moment.save(file).map_err(|problem| problem.to_string())
}

/// Makes `folder` with what `fill` puts into it. It must be new or empty. When something goes
/// wrong, it is as it was.
fn make_folder(
    folder: &Path,
    fill: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if !is_free(folder) {
        return Err(format!(
            "there are files in {} already. Choose a new folder",
            folder.display()
        ));
    }
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return Err(format!(
            "{} cannot be the folder of a building",
            folder.display()
        ));
    };
    let fails = |error: io::Error| cannot_make(folder, &error);
    fs::create_dir_all(parent).map_err(fails)?;
    // First beside it, so that nobody ever sees half a building.
    let new = parent.join(format!(".{}{UNFINISHED}", name.to_string_lossy()));
    if new.exists() {
        // From one that was interrupted.
        fs::remove_dir_all(&new).map_err(fails)?;
    }
    fs::create_dir(&new).map_err(fails)?;
    let made = fill(&new).and_then(|()| {
        if folder.exists() {
            fs::remove_dir(folder).map_err(fails)?;
        }
        fs::rename(&new, folder).map_err(fails)
    });
    if made.is_err() {
        // Why it failed says more than why this does.
        let _ = fs::remove_dir_all(&new);
    }
    made
}

const UNFINISHED: &str = ".new";

fn is_unfinished(folder: &Path) -> bool {
    let name = name_of(folder);
    name.starts_with('.') && name.ends_with(UNFINISHED)
}

/// Whether nothing is there that could be overwritten.
pub(crate) fn is_free(folder: &Path) -> bool {
    match folder.read_dir() {
        Ok(mut files) => files.next().is_none(),
        Err(_) => !folder.exists(),
    }
}

/// Copies what is in `from` to `to`, if `is_wanted` for its path in `from`. Links are left
/// out, because a copy must not depend on another folder.
fn copy_all(from: &Path, to: &Path, is_wanted: &dyn Fn(&Path) -> bool) -> Result<(), String> {
    fn copy(
        from: &Path,
        to: &Path,
        at: &Path,
        is_wanted: &dyn Fn(&Path) -> bool,
    ) -> io::Result<()> {
        for entry in fs::read_dir(from.join(at))? {
            let entry = entry?;
            let path = at.join(entry.file_name());
            if !is_wanted(&path) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                fs::create_dir_all(to.join(&path))?;
                copy(from, to, &path, is_wanted)?;
            } else if kind.is_file() {
                fs::copy(entry.path(), to.join(&path))?;
            }
        }
        Ok(())
    }
    copy(from, to, Path::new(""), is_wanted)
        .map_err(|error| format!("cannot copy {}: {error}", from.display()))
}

/// Whether a BMS or `bsim-core addresses` wrote this file beside the setup of the BMS.
fn is_of_a_run(path: &Path) -> bool {
    let is_table =
        path.starts_with("bms/devices") && path.extension().is_some_and(|it| it == "csv");
    is_table || path == Path::new(BMS_DATA) || path == Path::new("bms/control.json.new")
}

const OUTSIDE: &str = "must be a file in the folder of the template, for example \"picture.jpg\"";

/// Whether this path stays in the folder that it starts from.
fn is_inside(path: &str) -> bool {
    use std::path::Component;

    let mut parts = Path::new(path).components();
    // A path with \ would work only on Windows.
    !path.is_empty() && !path.contains('\\') && parts.all(|it| matches!(it, Component::Normal(_)))
}

fn name_of(folder: &Path) -> String {
    let name = folder.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn cannot_make(folder: &Path, error: &io::Error) -> String {
    format!("cannot make {}: {error}", folder.display())
}

fn in_lines(problems: Vec<Problem>) -> String {
    let texts: Vec<_> = problems.iter().map(ToString::to_string).collect();
    texts.join("\n")
}
