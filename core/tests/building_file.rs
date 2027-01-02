//! Loading, saving and checking a building folder.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bsim_core::equipment::library;
use bsim_core::model::file::{load, save, schemas};
use bsim_core::model::values::{Value as Setting, Values};
use bsim_core::model::{Building, Problem};
use serde_json::{Value, json};
use tempfile::TempDir;

fn buildings() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings")
}

fn one_room() -> Building {
    load(&buildings().join("one-room"), &library()).expect("one-room should be valid")
}

/// The files in a folder by name, with their text. The project of the BMS, which
/// is a folder inside the building, is not part of it.
fn files_in(folder: &Path) -> BTreeMap<String, String> {
    fs::read_dir(folder)
        .expect("the folder should be readable")
        .map(|entry| entry.expect("a folder entry").path())
        .filter(|path| path.is_file())
        .map(|path| {
            let name = path.file_name().expect("a file name").to_string_lossy();
            let text = fs::read_to_string(&path).expect("the file should be readable");
            (name.into_owned(), text)
        })
        .collect()
}

/// A copy of one-room in which `change` has been made to one file.
fn changed(file: &str, change: impl FnOnce(&mut Value)) -> TempDir {
    let folder = TempDir::new().expect("a temporary folder");
    for (name, text) in files_in(&buildings().join("one-room")) {
        fs::write(folder.path().join(name), text).expect("the copy should be writable");
    }
    let path = folder.path().join(file);
    let text = fs::read_to_string(&path).expect("the file should be in one-room");
    let mut json = serde_json::from_str(&text).expect("one-room should be JSON");
    change(&mut json);
    fs::write(&path, json.to_string()).expect("the copy should be writable");
    folder
}

/// Checks that the change gives exactly one problem, in the given file and
/// field, with a message that contains `message`.
#[track_caller]
fn assert_problem(file: &str, change: impl FnOnce(&mut Value), field: &str, message: &str) {
    let folder = changed(file, change);
    let problems = load(folder.path(), &library()).expect_err("the building is broken");
    let [problem] = &problems[..] else {
        panic!("expected one problem, got {problems:#?}");
    };
    assert_eq!(
        (&*problem.file, &*problem.field),
        (file, field),
        "{problem}"
    );
    assert!(problem.message.contains(message), "{problem}");
    // What `bsim-core check` prints names both as well.
    assert!(
        problem
            .to_string()
            .starts_with(&format!("{file}: {field}: "))
    );
}

#[test]
fn load_save_load_gives_an_equal_building() {
    let folder = TempDir::new().expect("a temporary folder");
    let building = one_room();
    save(&building, folder.path()).expect("the building should be saved");
    assert_eq!(load(folder.path(), &library()), Ok(building));
}

#[test]
fn numbers_with_many_digits_stay_the_same() {
    // Without exact reading, the last digit of numbers like this one can change.
    let width = 12.500_000_000_000_037;
    let folder = changed("rooms.json", |json| {
        json["rooms"][0]["size"]["width_m"] = json!(width);
    });
    let building = load(folder.path(), &library()).expect("the building is valid");
    assert_eq!(building.rooms()[0].size.width_m, width);

    let saved = TempDir::new().expect("a temporary folder");
    save(&building, saved.path()).expect("the building should be saved");
    assert_eq!(load(saved.path(), &library()), Ok(building));
}

#[test]
fn saving_an_unchanged_building_gives_no_git_diff() {
    let folder = TempDir::new().expect("a temporary folder");
    save(&one_room(), folder.path()).expect("the building should be saved");
    assert_eq!(
        files_in(folder.path()),
        files_in(&buildings().join("one-room"))
    );
}

/// Its shots, and what is wrong with others.
#[test]
fn a_building_has_its_shots_in_a_file_of_their_own() {
    let shot = json!({
        "name": "Heating off",
        "speed": 600,
        "view": { "system": "temp", "top_floor": 2 },
        "caption": { "title": "Wait", "text": "**{rooms}**" },
        "camera": [{
            "position": { "x_m": -18, "y_m": -30, "z_m": 8 },
            "target": { "x_m": 5, "y_m": 5, "z_m": 1 },
            "duration_s": 10
        }],
        "events": [{
            "at_s": 1.5,
            "action": {
                "type": "change-physically", "point": "shut-off-valve-1/open", "value": false
            }
        }]
    });
    let folder = TempDir::new().expect("a temporary folder");
    save(&one_room(), folder.path()).expect("the building should be saved");
    let file = folder.path().join("film.json");
    assert!(!file.exists(), "nobody has made a shot");

    let write = |shot: &Value| {
        let text = json!({ "shots": [shot] }).to_string();
        fs::write(&file, text).expect("a file");
    };
    write(&shot);
    let building = load(folder.path(), &library()).expect("the building is valid");
    let film = building.film().expect("it has shots");
    assert_eq!(film.shots.len(), 1);
    save(&building, folder.path()).expect("the building should be saved");
    assert_eq!(load(folder.path(), &library()), Ok(building));

    for (field, value, at) in [
        ("speed", json!(0.5), "shots[0].speed"),
        ("camera", json!([]), "shots[0].camera"),
        ("name", json!(""), "shots[0].name"),
    ] {
        let mut wrong = shot.clone();
        wrong[field] = value;
        write(&wrong);
        let problems = load(folder.path(), &library()).expect_err("it is wrong");
        assert!(
            problems
                .iter()
                .any(|it| it.file == "film.json" && it.field == at),
            "{problems:?}"
        );
    }
}

/// Its tours, and what is wrong with others.
#[test]
fn a_building_has_its_tours_in_a_file_of_their_own() {
    let tours = json!({
        "building": {
            "name": "The building",
            "stops": [{
                "title": "Heat",
                "text": "It is {outdoor/temperature} outside.",
                "duration_s": 8,
                "speed": 600,
                "view": { "system": "heat", "inside": "radiator-1" },
                "events": [{
                    "at_s": 1,
                    "action": {
                        "type": "change-physically",
                        "point": "shut-off-valve-1/open",
                        "value": false
                    }
                }]
            }]
        }
    });
    let folder = TempDir::new().expect("a temporary folder");
    save(&one_room(), folder.path()).expect("the building should be saved");
    let file = folder.path().join("tours.json");
    assert!(!file.exists(), "nobody has made a tour");

    let write = |tours: &Value| fs::write(&file, tours.to_string()).expect("a file");
    write(&tours);
    let building = load(folder.path(), &library()).expect("the building is valid");
    let found = building.tours().expect("it has tours");
    assert_eq!(found.building.as_ref().map(|it| it.stops.len()), Some(1));
    assert_eq!(found.bms, None);
    save(&building, folder.path()).expect("the building should be saved");
    assert_eq!(load(folder.path(), &library()), Ok(building));

    for (field, value) in [
        ("title", json!("")),
        ("duration_s", json!(0)),
        ("speed", json!(601)),
    ] {
        let mut wrong = tours.clone();
        wrong["building"]["stops"][0][field] = value;
        write(&wrong);
        let problems = load(folder.path(), &library()).expect_err("it is wrong");
        let at = format!("building.stops[0].{field}");
        assert!(
            problems
                .iter()
                .any(|it| it.file == "tours.json" && it.field == at),
            "{problems:?}"
        );
    }
}

/// So that a new shot is the only change that Git shows.
#[test]
fn saving_the_shots_and_the_tours_of_the_office_gives_no_git_diff() {
    let office = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/office");
    let building = load(&office, &library()).expect("the office is valid");
    let folder = TempDir::new().expect("a temporary folder");
    save(&building, folder.path()).expect("the building should be saved");
    for file in ["film.json", "tours.json"] {
        let read = |folder: &Path| {
            let text = fs::read_to_string(folder.join(file)).expect("a file");
            text.replace("\r\n", "\n")
        };
        assert_eq!(read(folder.path()), read(&office), "{file}");
    }
}

#[test]
fn schemas_match_the_rust_types() {
    let expected: BTreeMap<_, _> = schemas().into_iter().collect();
    assert!(
        files_in(&buildings().join("schema")) == expected,
        "buildings/schema/ is out of date. Run: cargo run -p bsim-core --example write_schemas"
    );
}

#[test]
fn one_room_is_the_building_of_the_first_slice() {
    let building = one_room();
    let [room] = building.rooms() else {
        panic!("there should be one room");
    };
    assert_eq!(room.size.width_m * room.size.depth_m, 100.0);
    let types: Vec<_> = building
        .equipment()
        .iter()
        .map(|it| it.type_id.as_str())
        .collect();
    let expected = [
        "ahu",
        "room-unit",
        "heat-source",
        "shut-off-valve",
        "electricity-supply",
    ];
    assert_eq!(types, expected);
}

#[test]
fn every_design_value_in_one_room_has_a_source() {
    fn assert_sources(owner: &str, values: &Values) {
        for (id, quantity) in values {
            let is_number = matches!(quantity.value, Setting::Number(_));
            assert!(
                !is_number || quantity.source.is_some(),
                "{owner}: {id} has no source"
            );
        }
    }

    let building = one_room();
    assert_sources("building", building.settings());
    for room in building.rooms() {
        assert_sources(room.id.as_str(), &room.settings);
    }
    for equipment in building.equipment() {
        assert_sources(equipment.id.as_str(), &equipment.sizes);
        assert_sources(equipment.id.as_str(), &equipment.settings);
    }
    for connection in building.connections() {
        assert_sources(connection.id.as_str(), &connection.sizes);
    }
    for construction in building.constructions() {
        assert!(construction.layers.iter().all(|it| it.source.is_some()));
    }
    for window in building.window_types() {
        assert!(window.panes.iter().all(|it| it.source.is_some()));
        assert!(window.gaps.iter().all(|it| it.source.is_some()));
        assert!(window.frame.source.is_some());
    }
}

// Broken buildings: ids.

#[test]
fn unknown_equipment_in_a_connection() {
    assert_problem(
        "connections.json",
        |json| {
            let mut extra = json["connections"][1].clone();
            extra["id"] = json!("extra-duct");
            extra["from"]["id"] = json!("ahu-2");
            json["connections"].as_array_mut().unwrap().push(extra);
        },
        "connections[9].from.id",
        "no room or equipment with the id \"ahu-2\"",
    );
}

#[test]
fn unknown_construction() {
    assert_problem(
        "rooms.json",
        |json| json["rooms"][0]["sides"]["south"]["construction"] = json!("brick-wall"),
        "rooms[0].sides.south.construction",
        "no construction with the id \"brick-wall\"",
    );
}

#[test]
fn unknown_room_behind_a_wall() {
    assert_problem(
        "rooms.json",
        |json| json["rooms"][0]["sides"]["east"]["faces"] = json!({ "room": "room-2" }),
        "rooms[0].sides.east.faces.room",
        "no room with the id \"room-2\"",
    );
}

#[test]
fn unknown_equipment_type_is_reported_once() {
    assert_problem(
        "equipment.json",
        |json| json["equipment"][0]["type"] = json!("ahu-x"),
        "equipment[0].type",
        "no equipment type with the id \"ahu-x\"",
    );
}

#[test]
fn id_used_twice() {
    assert_problem(
        "equipment.json",
        |json| {
            let same = json["equipment"][1].clone();
            json["equipment"].as_array_mut().unwrap().push(same);
        },
        "equipment[5].id",
        "already used",
    );
}

#[test]
fn id_with_a_space() {
    assert_problem(
        "rooms.json",
        |json| json["rooms"][0]["id"] = json!("Room 1"),
        "rooms[0].id",
        "\"Room 1\" is not an id",
    );
}

// Broken buildings: ports and connections.

#[test]
fn connection_between_unlike_ports() {
    assert_problem(
        "connections.json",
        |json| {
            let mut extra = json["connections"][1].clone();
            extra["id"] = json!("extra-duct");
            extra["to"] = json!({ "id": "ahu-1", "port": "heating-supply" });
            json["connections"].as_array_mut().unwrap().push(extra);
        },
        "connections[9].to.port",
        "is for water, but the connection is for air",
    );
}

#[test]
fn connection_from_an_inlet() {
    assert_problem(
        "connections.json",
        |json| {
            let mut extra = json["connections"][1].clone();
            extra["id"] = json!("extra-duct");
            extra["from"]["port"] = json!("extract-air");
            json["connections"].as_array_mut().unwrap().push(extra);
        },
        "connections[9].from.port",
        "is an inlet",
    );
}

#[test]
fn route_of_one_place() {
    assert_problem(
        "connections.json",
        |json| json["connections"][1]["route"] = json!([{ "x_m": 1, "y_m": 2, "z_m": 3 }]),
        "connections[1].route",
        "the place where it starts and the place where it ends",
    );
}

/// It can wait for its connections, so the building is not broken.
#[test]
fn open_connection() {
    let folder = changed("connections.json", |json| {
        // The exhaust air duct.
        json["connections"].as_array_mut().unwrap().remove(3);
    });
    let building = load(folder.path(), &library()).expect("the building is valid");
    let open = building.unconnected();
    let open: Vec<_> = open.iter().map(Problem::to_string).collect();
    assert_eq!(
        open,
        [
            "connections.json: connections: nothing is connected to the port \"exhaust-air\" of \"ahu-1\""
        ]
    );
}

// Broken buildings: sizes and settings.

#[test]
fn equipment_size_outside_its_range() {
    assert_problem(
        "equipment.json",
        |json| json["equipment"][0]["sizes"]["air-flow"]["value"] = json!(15000),
        "equipment[0].sizes.air-flow.value",
        "15000 l/s is outside the range 50 to 5000 l/s",
    );
}

#[test]
fn layer_thickness_outside_its_range() {
    assert_problem(
        "constructions.json",
        |json| json["constructions"][0]["layers"][1]["thickness_m"] = json!(150),
        "constructions[0].layers[1].thickness_m",
        "greater than 2",
    );
}

#[test]
fn window_larger_than_its_wall() {
    assert_problem(
        "rooms.json",
        |json| json["rooms"][0]["sides"]["south"]["windows"][4]["width_m"] = json!(3),
        "rooms[0].sides.south.windows[4].width_m",
        "does not fit",
    );
}

#[test]
fn wrong_unit() {
    assert_problem(
        "equipment.json",
        |json| json["equipment"][0]["sizes"]["air-flow"]["unit"] = json!("m³/h"),
        "equipment[0].sizes.air-flow.unit",
        "must be \"l/s\"",
    );
}

#[test]
fn missing_size() {
    assert_problem(
        "equipment.json",
        |json| {
            let sizes = json["equipment"][0]["sizes"].as_object_mut().unwrap();
            sizes.remove("heat-recovery");
        },
        "equipment[0].sizes.heat-recovery",
        "missing",
    );
}

#[test]
fn the_outside_is_kept_and_left_out_when_nothing_is_said() {
    let shell = json!({ "wall": "plank", "roof": { "shape": "gable", "cover": "sheet-metal" } });
    let from = changed("building.json", |json| {
        json["shell"] = shell;
        json["surroundings"] = json!({ "trees": "birch" });
    });
    let building = load(from.path(), &library()).expect("a valid building");
    let folder = TempDir::new().expect("a temporary folder");
    save(&building, folder.path()).expect("it can be written");
    let text = |folder: &Path| fs::read_to_string(folder.join("building.json")).expect("a file");
    let json: Value = serde_json::from_str(&text(folder.path())).expect("JSON");
    assert_eq!(json["shell"]["roof"]["shape"], "gable");
    assert_eq!(json["shell"]["front"], "walls");
    assert_eq!(json["surroundings"]["street_lamps"], false);
    assert_eq!(load(folder.path(), &library()), Ok(building));
    // Nothing is said in one-room.
    let plain = load(&buildings().join("one-room"), &library()).expect("a valid building");
    save(&plain, folder.path()).expect("it can be written");
    assert!(!text(folder.path()).contains("shell"));
}

#[test]
fn a_shop_and_its_car_park_are_kept() {
    let sign = json!({
        "text": "BRÖD",
        "position": { "x_m": 2, "y_m": 2, "z_m": 2 },
        "faces": "south",
        "width_m": 2,
    });
    let from = changed("building.json", |json| {
        json["shell"] = json!({
            "front": "shop-window",
            "roof": { "beams": { "spacing_m": 4, "open_m": 3 } },
            "goods_door": { "side": "east", "offset_m": 1, "width_m": 3 },
            "signs": [sign],
        });
        json["surroundings"] = json!({
            "car_park": { "side": "west", "width_m": 20, "sign_pillar": { "name": "LIVS" } },
            "lorry": true,
        });
    });
    let building = load(from.path(), &library()).expect("a valid building");
    let folder = TempDir::new().expect("a temporary folder");
    save(&building, folder.path()).expect("it can be written");
    assert_eq!(load(folder.path(), &library()), Ok(building));
}

#[test]
fn more_signs_than_there_is_room_for() {
    let sign = json!({
        "text": "BRÖD",
        "position": { "x_m": 2, "y_m": 2, "z_m": 2 },
        "faces": "south",
        "width_m": 2,
    });
    let with =
        |count| move |json: &mut Value| json["shell"] = json!({ "signs": vec![sign; count] });
    let most = changed("building.json", with.clone()(60));
    assert!(load(most.path(), &library()).is_ok());
    assert_problem("building.json", with(61), "shell.signs", "60");
}

#[test]
fn a_goods_door_that_does_not_fit() {
    let door = json!({ "side": "south", "offset_m": 1, "width_m": 40 });
    assert_problem(
        "building.json",
        |json| json["shell"] = json!({ "goods_door": door }),
        "shell.goods_door",
        "must end within the side",
    );
}

#[test]
fn an_entrance_that_does_not_fit() {
    let entrance = json!({ "side": "south", "offset_m": 1, "width_m": 40 });
    assert_problem(
        "building.json",
        |json| json["shell"] = json!({ "entrance": entrance }),
        "shell.entrance",
        "must end within the side",
    );
}

#[test]
fn unknown_setting() {
    assert_problem(
        "building.json",
        |json| json["settings"]["outdoor-temprature"] = json!({ "value": 1, "unit": "°C" }),
        "settings.outdoor-temprature",
        "Known: outdoor-temperature",
    );
}

#[test]
fn start_that_is_not_a_date() {
    assert_problem(
        "building.json",
        |json| json["start"] = json!("2026-02-30T00:00:00"),
        "start",
        "out of range",
    );
}

#[test]
fn start_in_a_far_year() {
    assert_problem(
        "building.json",
        |json| json["start"] = json!("9999-01-01T00:00:00"),
        "start",
        "from 1900 to 2200",
    );
}

#[test]
fn start_within_a_second() {
    assert_problem(
        "building.json",
        |json| json["start"] = json!("2026-01-12T00:00:00.3"),
        "start",
        "whole second",
    );
}

#[test]
fn text_where_a_number_should_be() {
    assert_problem(
        "equipment.json",
        |json| json["equipment"][0]["sizes"]["air-flow"]["value"] = json!("150"),
        "equipment[0].sizes.air-flow.value",
        "expected a number, true or false",
    );
}

// Broken buildings: files.

#[test]
fn other_format_version() {
    assert_problem(
        "building.json",
        |json| *json = json!({ "format_version": 2, "something": "new" }),
        "format_version",
        "reads version 1, not 2",
    );
}

#[test]
fn missing_file() {
    let folder = changed("rooms.json", |_| ());
    fs::remove_file(folder.path().join("rooms.json")).expect("the copy should be writable");
    let problems = load(folder.path(), &library()).expect_err("a file is missing");
    let files: Vec<_> = problems.iter().map(|it: &Problem| &*it.file).collect();
    assert_eq!(files, ["rooms.json"]);
}

#[test]
fn all_problems_are_reported_together() {
    let folder = changed("equipment.json", |json| {
        json["equipment"][0]["sizes"]["air-flow"]["value"] = json!(1);
        json["equipment"][1]["settings"]["setpoint"]["value"] = json!(100);
    });
    let problems = load(folder.path(), &library()).expect_err("the building is broken");
    assert_eq!(problems.len(), 2, "{problems:#?}");
}
