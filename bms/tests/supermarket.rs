//! The BMS project of the supermarket template, `templates/supermarket/bms`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use bsim_bms::config::{Condition, ControlFile, Project};
use serde_json::Value as Json;

#[test]
fn the_project_of_the_supermarket_is_valid_and_uses_every_device() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/supermarket/bms");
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

/// Without its BMS, the supermarket must be as warm as with it.
#[test]
fn the_rooms_have_the_setpoints_that_their_room_units_start_with() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/supermarket");
    let text = fs::read_to_string(folder.join("equipment.json")).expect("a file");
    let building: Json = serde_json::from_str(&text).expect("JSON");
    let equipment = building["equipment"].as_array().expect("a list").iter();
    let units = equipment.filter(|it| it["type"] == "room-unit").map(|it| {
        let id = it["id"].as_str().expect("an id");
        let setpoint = it["settings"]["setpoint"]["value"].as_f64();
        (format!("{id}/setpoint"), setpoint.expect("a setpoint"))
    });

    let folder = folder.join("bms");
    let project = Project::load(&folder).expect("a project");
    let control = ControlFile::new(&folder).changed(&project);
    let control = control.expect("new settings").expect("good settings");
    let rooms = control.rooms.expect("rooms").rooms;
    let rooms = rooms.iter().map(|it| (it.setpoint.to_string(), it.warm));
    assert_eq!(
        rooms.collect::<BTreeMap<_, _>>(),
        units.collect::<BTreeMap<_, _>>()
    );
}
