//! Templates: a copy is a building of its own, with what was chosen for it. Also buildings
//! from older versions, which are converted.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::film::ShotAction;
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::template::{Chosen, Copied, Template, all_in, save_as_template};
use bsim_core::model::tour::names_in;
use bsim_core::model::upgrade::Upgrade;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::points::Sender;
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Map, Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn templates() -> PathBuf {
    repository().join("templates")
}

fn office() -> Template {
    load(&templates().join("office"))
}

fn load(folder: &Path) -> Template {
    Template::load(folder).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn building_in(folder: &Path) -> Building {
    file::load(folder, &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

/// For example `{ "season": "summer", "people": 30 }`.
fn choose(options: Json) -> BTreeMap<Id, Chosen> {
    serde_json::from_value(options).expect("options")
}

fn copy(template: &Template, to: &Path, options: Json) -> Copied {
    let copied = template.copy(to, &choose(options), &library());
    copied.unwrap_or_else(|wrong| panic!("{wrong}"))
}

/// Every file in a folder and the folders in it, with `/` in the names.
fn files_in(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    fn add(root: &Path, folder: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                add(root, &path, files);
            } else {
                let name = path.strip_prefix(root).expect("it is in it");
                let name = name.to_string_lossy().replace('\\', "/");
                files.insert(name, fs::read(&path).expect("a file"));
            }
        }
    }
    let mut files = BTreeMap::new();
    add(folder, folder, &mut files);
    files
}

fn json_in(folder: &Path, file: &str) -> Json {
    let text = fs::read_to_string(folder.join(file)).expect("a file");
    serde_json::from_str(&text).expect("JSON")
}

fn change(folder: &Path, file: &str, change: impl FnOnce(&mut Json)) {
    let mut json = json_in(folder, file);
    change(&mut json);
    fs::write(folder.join(file), format!("{json:#}\n")).expect("a file");
}

/// A copy of a folder that a test may change.
fn copy_files(from: &Path, to: &Path) {
    for (name, content) in files_in(from) {
        let file = to.join(name);
        fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        fs::write(file, content).expect("a file");
    }
}

/// The fields of a building that differ, as `rooms.json/rooms/1/name`. They are of the
/// building and of its BMS, but not of the template or of saved moments.
fn differences(a: &Path, b: &Path) -> BTreeSet<String> {
    fn compare(at: &str, a: &Json, b: &Json, found: &mut BTreeSet<String>) {
        match (a, b) {
            (Json::Object(a), Json::Object(b)) => {
                let names: BTreeSet<_> = a.keys().chain(b.keys()).collect();
                for name in names {
                    let of = |it: &Map<String, Json>| it.get(name).cloned().unwrap_or(json!(null));
                    compare(&format!("{at}/{name}"), &of(a), &of(b), found);
                }
            }
            (Json::Array(a), Json::Array(b)) if a.len() == b.len() => {
                for (index, (a, b)) in a.iter().zip(b).enumerate() {
                    compare(&format!("{at}/{index}"), a, b, found);
                }
            }
            _ if a == b => {}
            _ => {
                found.insert(at.to_owned());
            }
        }
    }
    let content = |folder| {
        let mut files = files_in(folder);
        files.retain(|name, _| {
            let is_of_template = name == "template.json" || name.starts_with("picture.");
            // Git ignores the tables beside the address lists, and README.md is for people.
            let is_data = name.ends_with(".json") && !name.starts_with("moments/");
            !is_of_template && is_data
        });
        files
    };
    let (a, b) = (content(a), content(b));
    let names = |it: &BTreeMap<String, _>| it.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&a), names(&b));
    let mut found = BTreeSet::new();
    for (name, a) in &a {
        let read = |it: &[u8]| serde_json::from_slice::<Json>(it).expect("JSON");
        compare(name, &read(a), &read(&b[name]), &mut found);
    }
    found
}

/// Where the record of the template is.
const RECORD: &str = "building.json/template";

fn start(copied: &Copied) -> Clock<Simulation> {
    let moment = copied.moment.as_ref().expect("a moment");
    let moment = SavedMoment::load(moment).expect("a saved moment");
    let clock = Simulation::start_from(building_in(&copied.folder), &moment);
    clock.unwrap_or_else(|wrong| panic!("{wrong}"))
}

/// What is true at a point.
fn number(clock: &Clock<Simulation>, point: &str) -> f64 {
    let values = clock.simulated().points();
    let values = values.values(&point.parse().expect("a point"));
    match values.and_then(|it| it.true_value) {
        Some(Value::Number(number)) => number,
        other => panic!("{point} is {other:?}"),
    }
}

fn run(clock: &mut Clock<Simulation>, time: Duration) {
    let control = clock.control();
    control.set_mode(Mode::Batch);
    clock.run_until(control.status().now.step() + steps_in(time));
}

// Copies.

#[test]
fn every_template_of_the_program_is_found() {
    let found = all_in(&templates());
    assert_eq!(found.problems, []);
    let folders = fs::read_dir(templates()).expect("a folder");
    let folders = folders.filter(|it| it.as_ref().expect("an entry").path().is_dir());
    assert_eq!(found.templates.len(), folders.count());

    let office = office();
    assert!(found.templates.contains(&office));
    let options: Vec<_> = office.options().iter().map(|it| it.id.as_str()).collect();
    let expected = [
        "name",
        "weather",
        "season",
        "insulation",
        "opening-hours",
        "people",
    ];
    assert_eq!(options, expected);
    for template in &found.templates {
        let picture = template.picture().expect("a picture");
        assert!(picture.is_file(), "{}", picture.display());
    }
}

#[test]
fn a_copy_without_choices_is_the_template() {
    let folder = TempDir::new().expect("a temporary folder");
    let before = files_in(&templates().join("office"));
    let to = folder.path().join("new/My office");
    let copied = copy(&office(), &to, json!({}));
    assert_eq!(copied.folder, to);

    let office = office();
    let record = json!({ "id": "office", "version": office.version() });
    assert_eq!(json_in(&to, "building.json")["template"], record);
    assert_eq!(
        differences(office.folder(), &to),
        [RECORD.to_owned()].into()
    );
    // Its moment too, to the last digit.
    let moment = |path: &Path| fs::read_to_string(path).expect("a file");
    assert_eq!(
        moment(&copied.moment.expect("a moment")),
        moment(&office.folder().join("moments/winter.json"))
    );
    // The program writes the same files, so Git shows only what people change.
    let files = files_in(&to);
    file::save(&building_in(&to), &to).expect("it can be saved");
    assert!(files == files_in(&to));
    // Nothing is left beside it, and the template is as it was.
    let beside = fs::read_dir(folder.path().join("new")).expect("a folder");
    assert_eq!(beside.count(), 1);
    assert!(before == files_in(office.folder()));
}

#[test]
fn a_copy_differs_only_in_the_fields_of_what_was_chosen() {
    let folder = TempDir::new().expect("a temporary folder");
    let to = folder.path().join("copy");
    let hours = json!({ "start": "06:00", "end": "20:30" });
    let options = json!({ "opening-hours": hours, "insulation": "better" });
    copy(&office(), &to, options);

    let mut expected = BTreeSet::from([RECORD.to_owned()]);
    let construction = |index| format!("constructions.json/constructions/{index}");
    let constructions = json_in(&to, "constructions.json");
    for (index, wanted) in [
        (0, "outside-wall"),
        (4, "basement-wall"),
        (5, "basement-floor"),
        (14, "roof"),
        (15, "fan-room-wall"),
    ] {
        assert_eq!(constructions["constructions"][index]["id"], wanted);
        expected.insert(construction(index) + "/layers/1/thickness_m");
    }
    // The rooms where people work. The servers run all the time.
    for day in ["monday", "tuesday", "wednesday", "thursday", "friday"] {
        for part in ["start", "end"] {
            for room in [1, 2, 3, 12, 13, 14, 15] {
                expected.insert(format!("rooms.json/rooms/{room}/in_use/{day}/{part}"));
            }
        }
        for part in ["unit_start", "start", "end"] {
            expected.insert(format!("bms/control.json/schedule/{day}/{part}"));
        }
    }
    assert_eq!(differences(office().folder(), &to), expected);

    let rooms = json_in(&to, "rooms.json");
    assert_eq!(rooms["rooms"][2]["in_use"]["friday"], hours);
    let schedule = &json_in(&to, "bms/control.json")["schedule"];
    let expected = json!({ "unit_start": "06:00", "start": "06:00", "end": "20:30" });
    assert_eq!(schedule["monday"], expected);
    assert_eq!(schedule["saturday"], json!(null));
    let wall = &json_in(&to, "constructions.json")["constructions"][0];
    assert_eq!(wall["layers"][1]["thickness_m"], 0.3);
}

#[test]
fn a_copy_starts_from_the_moment_of_its_season_and_runs() {
    let folder = TempDir::new().expect("a temporary folder");
    for (season, date, outdoors) in [
        ("winter", "2026-01-19T00:00:00", -20.0..5.0),
        ("summer", "2026-07-20T00:00:00", 8.0..30.0),
    ] {
        let to = folder.path().join(season);
        // With a name of its own, and other walls. The moment must fit those too.
        let options = json!({ "season": season, "name": "Vår butik", "insulation": "less" });
        let copied = copy(&office(), &to, options);
        assert_eq!(building_in(&to).name(), "Vår butik");
        assert_eq!(json_in(&to, "bms/project.json")["name"], "Vår butik");

        let mut clock = start(&copied);
        assert_eq!(
            clock.simulated().differences().map(|it| it.to_vec()),
            Some(vec![])
        );
        let now = clock.control().status().now.date_time();
        assert_eq!(now, date.parse().expect("a date"));
        run(&mut clock, 10 * MINUTE);
        assert!(clock.control().status().now.date_time() > now);
        let outdoor = number(&clock, "outdoor/temperature");
        assert!(
            outdoors.contains(&outdoor),
            "{season}: {outdoor} °C outdoors"
        );
        let building = building_in(&to);
        for (room, now) in building.rooms().iter().zip(clock.simulated().rooms()) {
            println!("{season}: {} {:.1} °C", room.id, now.temperature);
            // The room with the servers gets as warm as it likes until it has cooling.
            let is_cooled = room.goods.is_some();
            let is_for_people = room.planned_people() > 0.0;
            let normal = match (is_cooled, is_for_people) {
                (true, _) => -25.0..5.0,
                // The kitchen is heated to 20 °C, and the others to 21 °C.
                (false, true) => 19.5..25.0,
                (false, false) => 14.0..100.0,
            };
            let is_normal = normal.contains(&now.temperature);
            assert!(is_normal, "{season}: {} °C in {}", now.temperature, room.id);
        }
    }
}

/// What is not there is left out without a word in the app, so nobody would notice it.
#[test]
fn shots_and_tours_name_only_what_is_in_their_template() {
    for template in all_in(&templates()).templates {
        let building = building_in(template.folder());
        let mut clock = Simulation::start(building.clone());
        let points: BTreeSet<String> = clock
            .simulated()
            .points()
            .iter()
            .map(|(device, spec, _)| format!("{device}/{}", spec.value.id))
            .collect();
        let shots = building.film().map_or(&[][..], |it| &it.shots);
        let tours = building.tours().cloned().unwrap_or_default();
        let stops = tours.building.iter().chain(&tours.bms);
        let stops: Vec<_> = stops.flat_map(|it| &it.stops).collect();

        let captions = shots.iter().filter_map(|it| it.caption.as_ref());
        let texts = captions.flat_map(|it| [&it.title, &it.text]);
        for text in texts.chain(stops.iter().flat_map(|it| [&it.title, &it.text])) {
            for name in names_in(text).expect("braces in pairs") {
                let is_there = ["time", "rooms"].contains(&name) || points.contains(name);
                assert!(is_there, "{}: {name} in \"{text}\"", template.id());
            }
        }

        let views = shots.iter().map(|it| &it.view);
        let mut views: Vec<_> = views.chain(stops.iter().map(|it| &it.view)).collect();
        let events = shots.iter().flat_map(|it| &it.events);
        for event in events.chain(stops.iter().flat_map(|it| &it.events)) {
            let command = match event.action.clone() {
                ShotAction::Show { .. } => None,
                ShotAction::ChangePhysically { point, value } => {
                    Some(Command::ChangePhysically { point, value })
                }
                ShotAction::SetHand { point, value } => Some(Command::SetHand { point, value }),
                ShotAction::SetAuto { point } => Some(Command::SetAuto { point }),
                ShotAction::Write { point, value } => Some(Command::Write {
                    who: Sender::You,
                    point,
                    value,
                }),
            };
            if let ShotAction::Show { view } = &event.action {
                views.push(view);
            }
            let Some(command) = command else { continue };
            let action = event.action.clone();
            let answer = Box::new(move |it: Result<(), _>| assert_eq!(it, Ok(()), "{action:?}"));
            clock.control().send(Request::Change(command, answer));
            run(&mut clock, STEP);
        }
        for inside in views.iter().filter_map(|it| it.inside.as_ref()) {
            let mut equipment = building.equipment().iter().map(|it| &it.id);
            let mut rooms = building.rooms().iter().map(|it| &it.id);
            let is_there = equipment.any(|it| it == inside) || rooms.any(|it| it == inside);
            assert!(is_there, "{}: there is no {inside}", template.id());
        }
    }
}

/// When this fails, make the moments again as `templates/README.md` says.
#[test]
fn the_saved_moments_fit_their_templates() {
    let folder = TempDir::new().expect("a temporary folder");
    for template in all_in(&templates()).templates {
        for season in ["winter", "summer"] {
            let to = folder.path().join(season).join(template.id().as_str());
            copy(&template, &to, json!({ "season": season }));
            let moment = template.folder().join(format!("moments/{season}.json"));
            let moment = SavedMoment::load(&moment).expect("a saved moment");
            let clock = Simulation::start_from(building_in(&to), &moment).expect("of its own");
            let differences = clock.simulated().differences().expect("from a moment");
            let normal = template.normal_temperatures().iter();
            let has_limits = normal
                .map(|it| it.moment.as_str())
                .any(|it| it == format!("moments/{season}.json"));
            assert!(has_limits, "{} in {season}", template.id());
            assert!(
                differences.is_empty(),
                "the {season} of the template {} is out of date. Run: cargo run --release -p \
                 bsim-core -- make-moments templates/{0}\n{differences:#?}",
                template.id()
            );
        }
    }
}

/// The guests of the restaurant and the cooks. The option is about those who work in the
/// offices.
const IN_THE_RESTAURANT: f64 = 12.0 + 2.0;

#[test]
fn as_many_people_work_there_as_were_chosen() {
    let folder = TempDir::new().expect("a temporary folder");
    for people in [7, 30, 55] {
        let to = folder.path().join(people.to_string());
        let copied = copy(&office(), &to, json!({ "people": people }));
        let building = building_in(&to);
        let planned: f64 = building.rooms().iter().map(|it| it.planned_people()).sum();
        assert_eq!(planned, f64::from(people) + IN_THE_RESTAURANT);
        // They also come when it goes on from the moment, which was saved with others.
        let clock = start(&copied);
        let rooms = building.rooms().iter();
        let there = rooms.map(|room| number(&clock, &format!("{}/people", room.id)));
        assert_eq!(there.sum::<f64>(), f64::from(people) + IN_THE_RESTAURANT);
        // Sveby has another number, so it is not the source any more.
        let settings = &json_in(&to, "rooms.json")["rooms"][1]["settings"];
        let source = settings["area-per-person"]["source"].as_str();
        assert!(!source.expect("a source").contains("Sveby"));
        // The dampers are made for them, so that each of them gets the air of one.
        let mut dampers = 0;
        for damper in building.equipment() {
            let Some(Value::Number(people)) = damper.sizes.get(&id("people")).map(|it| it.value)
            else {
                continue;
            };
            let room = building
                .rooms()
                .iter()
                .find(|it| Some(&it.id) == damper.room.as_ref());
            let planned = room.expect("its room").planned_people();
            assert!((people - planned).abs() < 0.5, "{}: {people}", damper.id);
            dampers += 1;
        }
        assert_eq!(dampers, 10);
    }
}

/// The supermarket has a switch for boreholes, which adds equipment with its connections.
#[test]
fn a_switch_adds_things_to_a_copy_and_then_changes_fields() {
    let folder = TempDir::new().expect("a temporary folder");
    let store = load(&templates().join("supermarket"));
    let make = |name: &str, options: Json| {
        let to = folder.path().join(name);
        (copy(&store, &to, options), to)
    };
    let (off, without) = make("off", json!({ "borehole-cooling": false }));
    let (on, with) = make("on", json!({ "borehole-cooling": true }));
    assert_eq!(off.added, []);
    assert_eq!(on.added, [id("bf-1")]);
    let options = json!({ "borehole-cooling": "yes" });
    let refused = store.copy(&folder.path().join("other"), &choose(options), &library());
    let problem = refused.expect_err("a text is no switch");
    assert!(problem.contains("must be true or false"), "{problem}");

    let found = differences(&without, &with);
    let lists = ["connections.json/connections", "equipment.json/equipment"];
    assert_eq!(found, lists.map(str::to_owned).into());
    let list = |folder: &Path, file: &str, list: &str| {
        let json = json_in(folder, file);
        json[list].as_array().expect("a list").clone()
    };
    let before = list(&without, "connections.json", "connections");
    let after = list(&with, "connections.json", "connections");
    assert_eq!(after[..before.len()], before);
    let added: Vec<_> = after[before.len()..].iter().map(|it| &it["id"]).collect();
    let expected = [
        "extra-cooling-supply-pipe",
        "extra-cooling-return-pipe",
        "bf-1-cable",
    ];
    assert_eq!(added, expected);

    // What was there stays as it was, except for two valves of the plant.
    let before = list(&without, "equipment.json", "equipment");
    let after = list(&with, "equipment.json", "equipment");
    assert_eq!(after.len(), before.len() + 1);
    for (before, after) in before.iter().zip(&after) {
        if before["id"] != "cr-1" {
            assert_eq!(before, after);
            continue;
        }
        let mut expected = before.clone();
        expected["settings"]["extra-cooling-open"]["value"] = json!(true);
        expected["settings"]["extra-cooling-bypass-open"]["value"] = json!(false);
        assert_eq!(after, &expected);
    }
}

#[test]
fn mistakes_in_a_switch_are_found() {
    let folder = TempDir::new().expect("a temporary folder");
    let shop = folder.path().join("shop");
    copy_files(&templates().join("office"), &shop);
    let radiator = &json_in(&shop, "equipment.json")["equipment"][0];
    let add = |list: &str, items: Json| json!({ "adds": [{ "file": "equipment.json", "list": list, "items": items }] });
    let nowhere = json!({ "changes": [{ "file": "equipment.json", "field": "equipment[bf-9].name", "value": "A" }] });
    let right = fs::read(shop.join("template.json")).expect("a file");
    for (switch, expected) in [
        (json!({}), "it does nothing when it is on"),
        (add("equipment", json!([radiator])), "already"),
        (add("machines", json!([{}])), "has no field machines"),
        (add("equipment[0].name", json!([{}])), "is not one list"),
        (nowhere, "bf-9"),
    ] {
        change(&shop, "template.json", |it| {
            let options = it["options"].as_array_mut().expect("a list");
            let kind = json!({ "switch": switch });
            options.push(json!({ "id": "more", "name": "More", "kind": kind }));
        });
        let found = all_in(folder.path());
        let [problem] = found.problems.as_slice() else {
            panic!("{expected}: {:#?}", found.problems);
        };
        let problem = problem.to_string();
        assert!(problem.contains(expected), "{problem}");
        fs::write(shop.join("template.json"), &right).expect("a file");
    }
}

#[test]
fn a_later_change_of_the_template_leaves_the_copy_as_it_is() {
    let folder = TempDir::new().expect("a temporary folder");
    let source = folder.path().join("shop");
    copy_files(&templates().join("office"), &source);
    let to = folder.path().join("copy");
    copy(&load(&source), &to, json!({}));
    let (files, building) = (files_in(&to), building_in(&to));

    let version = |folder| building_in(folder).template().map(|it| it.version);
    let first = version(&to).expect("a version");
    change(&source, "template.json", |it| {
        it["version"] = json!(first + 1);
    });
    change(&source, "building.json", |it| it["random_seed"] = json!(7));
    change(&source, "rooms.json", |it| {
        it["rooms"][1]["settings"]["heat-to"]["value"] = json!(19);
    });
    change(&source, "bms/control.json", |it| {
        it["rooms"]["night_setback_k"] = json!(5);
    });
    let second = folder.path().join("second");
    copy(&load(&source), &second, json!({}));
    assert!(files_in(&to) == files);
    assert_eq!(building_in(&to), building);
    assert_eq!(version(&to), Some(first));
    assert_eq!(version(&second), Some(first + 1));
    assert_ne!(building_in(&second).rooms(), building.rooms());

    // And the other way round.
    let template = files_in(&source);
    change(&to, "building.json", |it| it["random_seed"] = json!(9));
    assert!(files_in(&source) == template);
}

#[test]
fn what_cannot_be_chosen_is_refused_and_leaves_nothing() {
    let folder = TempDir::new().expect("a temporary folder");
    let to = folder.path().join("copy");
    let refused = |to: &Path, options: Json| {
        let copied = office().copy(to, &choose(options), &library());
        copied.expect_err("it should be refused")
    };
    let hours = |start: &str, end: &str| json!({ "opening-hours": { "start": start, "end": end } });
    for (options, reason) in [
        (json!({ "colour": "red" }), "no option \"colour\""),
        (json!({ "name": "  " }), "Name: must not be empty"),
        (json!({ "name": 5 }), "Name: must be a text"),
        (json!({ "season": "spring" }), "Known: winter, summer"),
        (json!({ "weather": "lund-1850" }), "Known: stockholm-2019"),
        (json!({ "people": 6 }), "a whole number from 7 to 55"),
        (json!({ "people": 20.5 }), "a whole number from 7 to 55"),
        (hours("04:30", "12:00"), "must be from 05:00 to 23:00"),
    ] {
        let problem = refused(&to, options);
        assert!(problem.contains(reason), "{problem}");
    }
    assert_eq!(files_in(folder.path()), BTreeMap::new());

    fs::write(folder.path().join("letter.txt"), "Hello").expect("a file");
    let problem = refused(folder.path(), json!({}));
    assert!(problem.contains("Choose a new folder"), "{problem}");
    assert_eq!(files_in(folder.path()).len(), 1);
    let problem = refused(&office().folder().join("copy"), json!({}));
    assert!(problem.contains("inside its template"), "{problem}");
}

#[test]
fn mistakes_in_a_template_are_found() {
    let folder = TempDir::new().expect("a temporary folder");
    let shop = folder.path().join("shop");
    copy_files(&templates().join("office"), &shop);
    let kind = |json: &mut Json, option: usize, kind: &str, field: &str, value: Json| {
        json["options"][option]["kind"][kind][field] = value;
    };
    type Change<'a> = Box<dyn Fn(&mut Json) + 'a>;
    let made_for = |room: &str, damper: &str| {
        let field = format!("equipment[{damper}].sizes.people.value");
        json!([{ "file": "equipment.json", "field": field, "room": room }])
    };
    let changes: [(Change, &str); 13] = [
        (
            Box::new(|it| it["format_version"] = json!(9)),
            "reads version 1, not 9",
        ),
        (
            Box::new(|it| it["picture"] = json!("../a.jpg")),
            "must be a file in the folder",
        ),
        (
            Box::new(|it| kind(it, 0, "text", "default", json!("Shop"))),
            "but building.json has",
        ),
        (
            Box::new(|it| kind(it, 5, "people", "default", json!(47))),
            "the rooms have 48",
        ),
        (
            Box::new(|it| kind(it, 5, "people", "max", json!(9000))),
            "too many for the rooms",
        ),
        (
            Box::new(|it| {
                let other = made_for("quiet-room", "supply-damper-1");
                kind(it, 5, "people", "made_for", other);
            }),
            "quiet-room has 3 people, but equipment.json has 8.4",
        ),
        (
            Box::new(|it| {
                let other = made_for("restaurant", "supply-damper-5");
                kind(it, 5, "people", "made_for", other);
            }),
            "restaurant is not one of the rooms",
        ),
        (
            Box::new(|it| {
                let changes = json!([{ "file": "../secret.json", "field": "name" }]);
                kind(it, 0, "text", "changes", changes);
            }),
            "is not a file of the building",
        ),
        (
            Box::new(|it| {
                let changes = json!([{ "file": "building.json", "field": "nam" }]);
                kind(it, 0, "text", "changes", changes);
            }),
            "building.json has no field nam",
        ),
        (
            Box::new(|it| it["normal_temperatures"][0]["moment"] = json!("moments/spring.json")),
            "no saved moment \"moments/spring.json\"",
        ),
        (
            Box::new(|it| {
                let limits = json!({ "min_c": 18, "max_c": 25, "reason": "Assumption" });
                it["normal_temperatures"][0]["rooms"]["sauna"] = limits;
            }),
            "there is no room \"sauna\"",
        ),
        (
            Box::new(|it| {
                let rooms = it["normal_temperatures"][0]["rooms"].as_object_mut();
                rooms.expect("rooms").remove("quiet-room");
            }),
            "the room \"quiet-room\" has no limits",
        ),
        (
            Box::new(|it| {
                it["normal_temperatures"][0]["rooms"]["quiet-room"]["min_c"] = json!(90);
            }),
            "min_c must be below max_c",
        ),
    ];
    let right = fs::read(shop.join("template.json")).expect("a file");
    for (wrong, expected) in &changes {
        change(&shop, "template.json", wrong);
        let found = all_in(folder.path());
        assert_eq!(found.templates, []);
        let [problem] = found.problems.as_slice() else {
            panic!("{expected}: {:#?}", found.problems);
        };
        let problem = problem.to_string();
        let is_told = problem.starts_with("shop/template.json: ") && problem.contains(expected);
        assert!(is_told, "{problem}");
        fs::write(shop.join("template.json"), &right).expect("a file");
    }
    assert_eq!(all_in(folder.path()).templates.len(), 1);
}

// Own templates.

#[test]
fn a_building_saved_as_a_template_gives_an_equal_building() {
    let folder = TempDir::new().expect("a temporary folder");
    let first = folder.path().join("first");
    let options = json!({ "name": "My shop", "people": 25, "season": "summer" });
    let mut clock = start(&copy(&office(), &first, options));
    run(&mut clock, 5 * MINUTE);
    let now = clock.control().status().now;
    let moment = clock.simulated().save_moment(now);
    // What the BMS stores is about this run, and is not for others.
    fs::create_dir_all(first.join("bms/data")).expect("a folder");
    fs::write(first.join("bms/data/trends.sqlite"), "data").expect("a file");

    let own = folder.path().join("templates");
    let building = building_in(&first);
    let save = || {
        save_as_template(
            &building,
            &moment,
            Some(&first.join("bms")),
            "Vår mall",
            &own,
        )
    };
    let template = save().unwrap_or_else(|wrong| panic!("{wrong}"));
    assert_eq!(all_in(&own).templates, std::slice::from_ref(&template));
    assert_eq!(
        (template.id(), template.name()),
        (&id("var-mall"), "Vår mall")
    );
    let again = save().expect_err("it is there already");
    assert!(again.contains("already a template"), "{again}");

    let second = folder.path().join("second");
    let copied = copy(&template, &second, json!({}));
    assert!(!second.join("bms/data").exists());
    fs::remove_dir_all(first.join("bms/data")).expect("it was made here");
    // Only where they come from differs.
    let expected = ["id", "version"].map(|it| format!("{RECORD}/{it}"));
    let differences = differences(&first, &second);
    assert!(
        differences.iter().all(|it| expected.contains(it)),
        "{differences:?}"
    );
    assert_eq!(
        json_in(&second, "building.json")["template"]["id"],
        "var-mall"
    );
    // It goes on from the same moment.
    let start = SavedMoment::load(&copied.moment.expect("a moment")).expect("a moment");
    assert!(start == moment);

    let named = folder.path().join("named");
    copy(&template, &named, json!({ "name": "Second shop" }));
    assert_eq!(building_in(&named).name(), "Second shop");
    assert_eq!(json_in(&named, "bms/project.json")["name"], "Second shop");
}

/// Also one that was never made from a template, and has no BMS.
#[test]
fn any_building_can_be_a_template() {
    let folder = TempDir::new().expect("a temporary folder");
    let from = repository().join("buildings/four-rooms");
    let building = building_in(&from);
    let clock = Simulation::start(building.clone());
    let now = clock.control().status().now;
    let moment = clock.simulated().save_moment(now);
    let template = save_as_template(&building, &moment, None, "Four", folder.path());
    let template = template.unwrap_or_else(|wrong| panic!("{wrong}"));
    let to = folder.path().join("copy");
    run(&mut start(&copy(&template, &to, json!({}))), MINUTE);
    assert_eq!(differences(&from, &to), [RECORD.to_owned()].into());
}

// Older buildings.

/// A version that never was, to test with: the start had another name, and the connections
/// were in the file of the equipment.
const FROM_0: Upgrade = Upgrade {
    from: 0,
    convert: |files| {
        let building = files.get_mut("building.json").ok_or("no building.json")?;
        let building = building.as_object_mut().ok_or("no fields")?;
        let start = building.remove("begins").ok_or("it does not begin")?;
        building.insert("start".to_owned(), start);
        let equipment = files.get_mut("equipment.json").ok_or("no equipment.json")?;
        let equipment = equipment.as_object_mut().ok_or("no fields")?;
        let connections = equipment.remove("connections").ok_or("no connections")?;
        let connections = json!({ "connections": connections });
        files.insert("connections.json".to_owned(), connections);
        Ok(())
    },
};

/// `one-room` as version 0 would have had it.
fn one_room_in_version_0(folder: &Path) {
    copy_files(&repository().join("buildings/one-room"), folder);
    change(folder, "building.json", |json| {
        json["format_version"] = json!(0);
        let fields = json.as_object_mut().expect("fields");
        let start = fields.remove("start").expect("a start");
        fields.insert("begins".to_owned(), start);
    });
    let connections = json_in(folder, "connections.json")["connections"].clone();
    change(folder, "equipment.json", |it| {
        it["connections"] = connections
    });
    fs::remove_file(folder.join("connections.json")).expect("it was copied");
}

#[test]
fn an_older_building_is_converted_and_the_original_is_kept() {
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path();
    one_room_in_version_0(folder);
    let original = files_in(folder);

    let load = || file::load_with(folder, &library(), &[FROM_0]);
    let building = load().unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    assert_eq!(
        building,
        building_in(&repository().join("buildings/one-room"))
    );
    // Someone who only looks changes nothing.
    assert!(files_in(folder) == original);

    file::save(&building, folder).expect("it can be saved");
    assert_eq!(building_in(folder), building);
    let kept = files_in(&folder.join("version-0"));
    assert_eq!(kept.len(), 4);
    for (name, content) in &kept {
        assert!(original[name] == *content, "{name}");
    }

    // The original stays also when it is saved again, or was not replaced completely.
    file::save(&building, folder).expect("it can be saved");
    assert!(files_in(&folder.join("version-0")) == kept);
    change(folder, "building.json", |it| {
        it["format_version"] = json!(0)
    });
    file::save(&building, folder).expect("it can be saved");
    assert!(files_in(&folder.join("version-0")) == kept);
}

#[test]
fn a_building_that_cannot_be_converted_says_why() {
    let folder = TempDir::new().expect("a temporary folder");
    let folder = folder.path();
    one_room_in_version_0(folder);
    let problem = |upgrades: &[Upgrade]| {
        let problems = file::load_with(folder, &library(), upgrades);
        problems.expect_err("it should be refused")[0].to_string()
    };
    assert!(problem(&[]).contains("reads version 1, not 0"));
    change(folder, "equipment.json", |it| {
        it.as_object_mut().expect("fields").remove("connections");
    });
    let why = "cannot convert it from version 0: no connections";
    assert!(problem(&[FROM_0]).contains(why));
    change(folder, "building.json", |it| {
        it["format_version"] = json!(2)
    });
    assert!(problem(&[FROM_0]).contains("reads version 1, not 2"));
}

// The program knows no template.

/// A room says what it is used for, and one of these uses is called like a template. The 3D
/// view chooses its furniture by that, whatever template the building is from.
const USES_OF_ROOMS: [(&str, &str); 4] = [
    (
        "app/src/renderer/building/plan.ts",
        "use: room.use ?? 'office',",
    ),
    (
        "app/src/renderer/building/rooms/index.ts",
        "import { office } from './office'",
    ),
    ("app/src/renderer/building/rooms/index.ts", "office,"),
    (
        "app/src/renderer/building/rooms/office.ts",
        "export const office: FurnitureSet = {",
    ),
];

/// The lines of code with one of these names as a word, also as a part of `isOffice` or
/// `OFFICE_FLOORS`. Lines that are only a comment decide nothing.
fn lines_with<'a>(names: &BTreeSet<String>, code: &'a str) -> Vec<&'a str> {
    let words = |line: &str| {
        let mut spaced = String::new();
        let mut was_small = false;
        for letter in line.chars() {
            if was_small && letter.is_uppercase() {
                spaced.push(' ');
            }
            match letter {
                '-' | '_' | ' ' => spaced.push(' '),
                _ if letter.is_alphanumeric() => spaced.extend(letter.to_lowercase()),
                // It stands between two words that are not one name.
                _ => spaced.push_str(" . "),
            }
            was_small = letter.is_lowercase();
        }
        let words: Vec<_> = spaced.split_whitespace().collect();
        format!(" {} ", words.join(" "))
    };
    let names: Vec<_> = names.iter().map(|it| words(it)).collect();
    let lines = code.lines().map(str::trim);
    let lines = lines.filter(|it| !["//", "/*", "* "].iter().any(|start| it.starts_with(start)));
    lines
        .filter(|it| names.iter().any(|name| words(it).contains(name)))
        .collect()
}

#[test]
fn no_name_of_a_template_decides_anything_in_the_program() {
    let found = all_in(&templates()).templates;
    let names = found
        .iter()
        .map(|it| [it.id().to_string(), it.name().to_owned()]);
    let names: BTreeSet<_> = names.flatten().collect();
    assert!(names.contains("office"));

    let mut wrong = Vec::new();
    for folder in ["core/src", "bms/src", "app/src"] {
        let files = files_in(&repository().join(folder));
        assert!(!files.is_empty());
        for (name, content) in files {
            let name = format!("{folder}/{name}");
            for line in lines_with(&names, &String::from_utf8_lossy(&content)) {
                if !USES_OF_ROOMS.contains(&(name.as_str(), line)) {
                    wrong.push(format!("{name}: {line}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "a template is data only, so the program must not know its name:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_name_of_a_template_would_be_found() {
    let names = BTreeSet::from(["office".to_owned(), "corner-shop".to_owned()]);
    for code in [
        "if template.id == \"office\" {",
        "const isOffice = true",
        "const OFFICE_FLOORS: u32 = 3;",
        "join(root, 'templates/office')",
        "match id { CornerShop => 1 }",
        "    let floors = 3; // as in the office",
    ] {
        assert_eq!(lines_with(&names, code), [code.trim()]);
    }
    for code in [
        "/// An office.",
        "let officer = 1;",
        "let corner = shop;",
        "",
    ] {
        assert!(lines_with(&names, code).is_empty(), "{code}");
    }
}
