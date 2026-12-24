//! The BMS project of the office template, `templates/office/bms`.

use std::collections::BTreeSet;
use std::path::Path;

use bsim_bms::config::{Condition, ControlFile, Project};

#[test]
fn the_project_of_the_office_is_valid_and_uses_every_device() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office/bms");
    let project = Project::load(&folder).expect("a project");
    let control = ControlFile::new(&folder).changed(&project);
    control.expect("new settings").expect("good settings");

    let devices: BTreeSet<_> = project.devices.iter().map(|it| it.id.as_str()).collect();
    let trends = project.trends.as_ref().expect("trends");
    let stored: BTreeSet<_> = trends.points.iter().map(|it| it.device.as_str()).collect();
    assert_eq!(stored, devices);
    let watched = project.alarms.iter().map(|it| match &it.condition {
        Condition::Limits { point, .. } | Condition::Device { point, .. } => point.device.as_str(),
    });
    // Nothing that the weather does is an alarm.
    let mut watched: BTreeSet<_> = watched.collect();
    watched.insert("weather-station-1");
    assert_eq!(watched, devices);
}
