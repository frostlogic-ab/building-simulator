//! What clients can do with templates: list them, copy one, and save the building as one.
//!
//! A client says which template it means by its id, but never where it is. So it can only
//! copy what is in the two folders with templates.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::task::spawn_blocking;

use super::files::{absolute, look};
use super::protocol::TemplateInfo;
use crate::clock::Control;
use crate::equipment::Library;
use crate::model::Id;
use crate::model::template::{Chosen, Copied, Template, all_in, save_as_template};
use crate::simulation::Request;

/// Where the templates are.
pub struct Templates {
    /// Those that come with the program.
    built_in: Option<PathBuf>,
    /// Those of the user.
    own: Option<PathBuf>,
}

struct Listed {
    template: Template,
    is_own: bool,
}

impl Templates {
    pub fn new(built_in: Option<PathBuf>, own: Option<PathBuf>) -> Self {
        Self { built_in, own }
    }

    /// All templates, and what is wrong with the others.
    pub async fn list(self: &Arc<Self>) -> Result<(Vec<TemplateInfo>, Vec<String>), String> {
        let this = Arc::clone(self);
        blocking(move || Ok(this.list_now())).await
    }

    /// The same, for a program that may wait for the files.
    pub fn list_now(&self) -> (Vec<TemplateInfo>, Vec<String>) {
        let (templates, problems) = self.find();
        let templates = templates.iter();
        let templates = templates.map(|it| TemplateInfo::new(&it.template, it.is_own));
        (templates.collect(), problems)
    }

    /// Makes a building in `folder` from the template `id`.
    pub async fn copy(
        self: &Arc<Self>,
        id: Id,
        folder: &str,
        options: BTreeMap<Id, Chosen>,
        control: &Control<Request>,
    ) -> Result<Copied, String> {
        let folder = absolute(folder)?;
        // It can have the same equipment as this building.
        let library = look(control, |_, it| it.building().types().clone()).await?;
        let this = Arc::clone(self);
        blocking(move || this.copy_now(&id, &folder, &options, &library)).await
    }

    /// The same, for a program that may wait for the files. The building can have the
    /// equipment in `library`.
    ///
    /// # Errors
    /// Why there can be no such copy.
    pub fn copy_now(
        &self,
        id: &Id,
        folder: &Path,
        options: &BTreeMap<Id, Chosen>,
        library: &Library,
    ) -> Result<Copied, String> {
        let (templates, problems) = self.find();
        let listed = templates.iter().find(|it| it.template.id() == id);
        let listed = listed.ok_or_else(|| {
            let of_this = problems
                .iter()
                .filter(|it| it.starts_with(&format!("{id}/")));
            let of_this: Vec<_> = of_this.map(String::as_str).collect();
            match of_this.as_slice() {
                [] => format!("there is no template \"{id}\""),
                _ => of_this.join("\n"),
            }
        })?;
        listed.template.copy(folder, options, library)
    }

    /// Saves the building as a template of the user. `folder` is where the building is
    /// stored, with the setup of its BMS.
    pub async fn save_as(
        self: &Arc<Self>,
        name: String,
        folder: Option<PathBuf>,
        control: &Control<Request>,
    ) -> Result<(), String> {
        let own = self.own.clone();
        let own = own.ok_or("you have no folder of your own for templates")?;
        let (building, moment) = look(control, |now, simulation| {
            (
                Arc::clone(simulation.building()),
                simulation.save_moment(now),
            )
        })
        .await?;
        let this = Arc::clone(self);
        blocking(move || {
            // Two with one id could not be told apart in a building that was copied.
            let (templates, _) = this.find();
            let id = Id::from_name(&name);
            if let Some(it) = templates.iter().find(|it| *it.template.id() == id) {
                let taken = it.template.name();
                return Err(format!(
                    "there is already a template \"{taken}\". Choose another name"
                ));
            }
            let bms = folder.map(|it| it.join("bms"));
            save_as_template(&building, &moment, bms.as_deref(), &name, &own).map(drop)
        })
        .await
    }

    fn find(&self) -> (Vec<Listed>, Vec<String>) {
        let mut templates: Vec<Listed> = Vec::new();
        let mut problems = Vec::new();
        for (folder, is_own) in [(&self.built_in, false), (&self.own, true)] {
            let Some(folder) = folder else { continue };
            let found = all_in(folder);
            problems.extend(found.problems.iter().map(ToString::to_string));
            for template in found.templates {
                let id = template.id();
                if templates.iter().any(|it| it.template.id() == id) {
                    problems.push(format!(
                        "{id}: there is already a template with this id. Give the folder {} \
                         another name",
                        template.folder().display()
                    ));
                } else {
                    templates.push(Listed { template, is_own });
                }
            }
        }
        (templates, problems)
    }
}

/// Files can be slow, and other clients must not wait for them.
async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    spawn_blocking(task)
        .await
        .map_err(|error| error.to_string())?
}
