//! Saved moments: a run goes on from one as if it had never stopped, also in a building that
//! has changed since.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{Library, OwnEquipment, library, load};
use bsim_core::model::commands::Edit;
use bsim_core::model::film::Film;
use bsim_core::model::moment::{Difference, FORMAT_VERSION, SavedMoment, What, Why};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::points::{PointId, Sender};
use bsim_core::recorder::{Channel, Interval, Recorder};
use bsim_core::simulation::{Command, Done, Request, Simulation};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

fn folder_of(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../buildings")
        .join(name)
}

fn building(name: &str) -> Building {
    file::load(&folder_of(name), &library()).expect("the building is valid")
}

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

/// The building `name` with changes to its files.
fn changed(name: &str, library: &Library, change: impl FnOnce(&mut Files)) -> Building {
    let mut files = Files {
        folder: TempDir::new().expect("a temporary folder"),
    };
    for file in fs::read_dir(folder_of(name)).expect("a folder") {
        let file = file.expect("a file").path();
        if file.is_file() {
            let copy = files.folder.path().join(file.file_name().expect("a name"));
            fs::copy(&file, copy).expect("a copy");
        }
    }
    change(&mut files);
    let building = file::load(files.folder.path(), library);
    building.unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

struct Files {
    folder: TempDir,
}

impl Files {
    fn change(&mut self, file: &str, change: impl FnOnce(&mut Json)) {
        let path = self.folder.path().join(file);
        let text = fs::read_to_string(&path).expect("a file");
        let mut json = serde_json::from_str(&text).expect("JSON");
        change(&mut json);
        fs::write(path, json.to_string()).expect("a file");
    }

    fn add_equipment(&mut self, equipment: Json) {
        self.change("equipment.json", |json| {
            json["equipment"]
                .as_array_mut()
                .expect("a list")
                .push(equipment);
        });
    }
}

/// The built-in types, and some of those for tests.
fn types_with(names: &[&str]) -> Library {
    let mut types = library();
    for name in names {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let (id, equipment) = load(&folder.join(name)).expect("a valid type");
        types.insert(id, equipment);
    }
    types
}

/// A condensing unit outside and a cooler in the room of `one-room`, with refrigerant.
fn cooled_room() -> Building {
    cooled_room_with(15.0)
}

/// The same with pipes of another length.
fn cooled_room_with(pipe_length: f64) -> Building {
    let types = types_with(&["condensing-unit", "cooler"]);
    changed("one-room", &types, |files| {
        files.change("equipment.json", |json| {
            let position = json!({ "x_m": 1, "y_m": 1, "z_m": 1 });
            json["equipment"].as_array_mut().expect("a list").extend([
                json!({ "id": "outside-1", "name": "Outside", "type": "condensing-unit",
                        "position": position }),
                json!({ "id": "cooler-1", "name": "Cooler", "type": "cooler", "room": "room-1",
                        "position": position }),
            ]);
        });
        files.change("connections.json", |json| {
            let connections = json["connections"].as_array_mut().expect("a list");
            let air = |id, from, to| connection(id, "air", from, to, 1.0, 500.0);
            let pipe = |id, from, to, diameter| {
                connection(id, "refrigerant", from, to, pipe_length, diameter)
            };
            connections.extend([
                air("condenser-in", "outdoor/air", "outside-1/outdoor-air"),
                air("condenser-out", "outside-1/exhaust-air", "outdoor/air"),
                air("cooler-in", "room-1/air", "cooler-1/room-air"),
                air("cooler-out", "cooler-1/cold-air", "room-1/air"),
                pipe("liquid-pipe", "outside-1/liquid", "cooler-1/liquid", 10.0),
                pipe("gas-pipe", "cooler-1/gas", "outside-1/gas", 22.0),
            ]);
        });
    })
}

fn connection(id: &str, medium: &str, from: &str, to: &str, length: f64, diameter: f64) -> Json {
    let end = |it: &str| {
        let (id, port) = it.split_once('/').expect("an end");
        json!({ "id": id, "port": port })
    };
    json!({
        "id": id,
        "medium": medium,
        "from": end(from),
        "to": end(to),
        "sizes": {
            "length": { "value": length, "unit": "m" },
            "diameter": { "value": diameter, "unit": "mm" },
        },
    })
}

/// A building at work, with everything that it did.
struct Run {
    clock: Clock<Simulation>,
    recorder: Recorder,
}

impl Run {
    fn new(building: Building) -> Self {
        Self::on(Simulation::start(building))
    }

    /// Goes on from the text of a saved moment, as from a file.
    fn from(building: Building, moment: &str) -> Self {
        let moment = SavedMoment::read("noon.json", moment).expect("a moment");
        let clock = Simulation::start_from(building, &moment);
        Self::on(clock.unwrap_or_else(|wrong| panic!("{wrong}")))
    }

    fn on(clock: Clock<Simulation>) -> Self {
        clock.control().set_mode(Mode::Batch);
        let points = clock.simulated().points();
        let every = points
            .iter()
            .map(|(device, spec, _)| PointId::new(device.clone(), spec.value.id.clone()));
        let channels: Vec<_> = every.map(Channel::from).collect();
        let minute = Interval::from_seconds(60.0).expect("whole steps");
        let recorder = Recorder::new(points, channels, minute).expect("every point has a value");
        Self { clock, recorder }
    }

    fn run(&mut self, time: Duration) {
        let end = self.now() + steps_in(time);
        while self.now() < end {
            self.clock.run_until(self.now() + steps_in(MINUTE));
            let now = self.clock.control().status().now;
            self.recorder.record(now, self.clock.simulated().points());
        }
    }

    fn now(&self) -> u64 {
        self.clock.control().status().now.step()
    }

    /// Runs `hours`, with the changes that people make in these hours of a run.
    fn work(&mut self, hours: std::ops::Range<u64>, changes: impl Fn(u64) -> Vec<Command>) {
        for hour in hours {
            for command in changes(hour) {
                self.send(command);
            }
            self.run(HOUR);
        }
    }

    fn send(&self, command: Command) {
        let answer = Box::new(|outcome: Result<(), _>| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
    }

    fn save(&self) -> String {
        let now = self.clock.control().status().now;
        self.clock.simulated().save_moment(now).to_text()
    }

    fn differences(&self) -> Vec<Difference> {
        let differences = self.clock.simulated().differences();
        differences.expect("it started from a moment").to_vec()
    }

    fn data(&self) -> String {
        let mut csv = Vec::new();
        self.recorder.write_csv(&mut csv).expect("it fits");
        String::from_utf8(csv).expect("text")
    }

    fn value(&self, point: &str) -> f64 {
        let values = self.clock.simulated().points();
        let values = values.values(&point.parse().expect("a point"));
        match values.and_then(|it| it.true_value.or(it.commanded)) {
            Some(Value::Number(number)) => number,
            other => panic!("{point} is {other:?}"),
        }
    }
}

fn write(point: &str, value: impl Into<Written>) -> Command {
    Command::Write {
        who: Sender::You,
        point: point.parse().expect("a point"),
        value: value.into().0,
    }
}

fn set_hand(point: &str, percent: f64) -> Command {
    Command::SetHand {
        point: point.parse().expect("a point"),
        value: Value::Number(percent),
    }
}

fn set_outdoors(temperature: f64) -> Command {
    Command::ChangePhysically {
        point: "outdoor/temperature".parse().expect("a point"),
        value: Value::Number(temperature),
    }
}

fn set_people(room: &str, people: f64) -> Command {
    Command::ChangePhysically {
        point: format!("{room}/people").parse().expect("a point"),
        value: Value::Number(people),
    }
}

struct Written(Value);

impl From<f64> for Written {
    fn from(number: f64) -> Self {
        Self(Value::Number(number))
    }
}

impl From<bool> for Written {
    fn from(switch: bool) -> Self {
        Self(Value::Switch(switch))
    }
}

/// Runs `hours` in one go, and again with a save and a load at half of them. Both must give
/// the same data, and be in the same state in the end. Returns the one that ran in one go.
#[track_caller]
fn assert_goes_on(building: &Building, hours: u64, changes: impl Fn(u64) -> Vec<Command>) -> Run {
    let half = hours / 2;
    let mut whole = Run::new(building.clone());
    whole.work(0..hours, &changes);

    let mut first = Run::new(building.clone());
    first.work(0..half, &changes);
    let mut second = Run::from(building.clone(), &first.save());
    assert_eq!(second.differences(), []);
    assert_eq!(second.now(), first.now());
    second.work(half..hours, &changes);

    let (header, later) = {
        let data = second.data();
        let (header, later) = data.split_once('\n').expect("a header");
        (header.to_owned(), later.to_owned())
    };
    assert!(later.lines().count() as u64 == (hours - half) * 60);
    let data = first.data() + &later;
    assert!(data.starts_with(&header));
    for (parts, whole) in data.lines().zip(whole.data().lines()) {
        assert_eq!(parts, whole, "\n{header}");
    }
    assert_eq!(data, whole.data());
    // Also what no point shows, such as the water in the pipes and the random numbers.
    for (parts, whole) in second.save().lines().zip(whole.save().lines()) {
        assert_eq!(parts, whole);
    }
    assert_eq!(second.save(), whole.save());
    whole
}

// Back to a kept moment, in the same run.

/// Gives a request an answer that must be good.
fn granted() -> Done {
    Box::new(|outcome| assert_eq!(outcome, Ok(())))
}

/// It gets colder and the building loses equipment. After that the run goes back, twice, and is
/// each time as if nothing had happened.
#[test]
fn a_run_goes_back_to_a_kept_moment_as_if_it_had_never_gone_on() {
    let before = |hour| match hour {
        1 => vec![write("room-unit-1/setpoint", 23.0), set_outdoors(-9.0)],
        _ => vec![],
    };
    let mut whole = Run::new(building("radiator-room"));
    whole.work(0..2, before);
    let mut run = Run::new(building("radiator-room"));
    run.work(0..2, before);
    let control = run.clock.control();
    control.send(Request::Keep(granted()));
    let flows = |it: &Simulation| {
        let all = it.air_passing().chain(it.water_passing());
        all.map(|(id, passing)| (id.to_string(), format!("{passing:?}")))
            .collect::<Vec<_>>()
    };
    let passed = flows(whole.clock.simulated());
    assert!(!passed.is_empty());

    let remove = || {
        let equipment = id("room-unit-1");
        Command::Edit(Edit::Remove { equipment })
    };
    for (hours, keep) in [(4, true), (6, false)] {
        run.send(set_outdoors(-20.0));
        run.send(remove());
        // The last two are of changes from before the moment.
        for _ in 0..4 {
            run.send(Command::Undo);
        }
        run.send(remove());
        let end = steps_in(hours * HOUR);
        run.clock.run_until(end - 1);
        assert_ne!(run.save(), whole.save());

        let answer = granted();
        control.send(Request::Return { keep, answer });
        let passed = passed.clone();
        control.send(Request::Look(Box::new(move |now, simulation| {
            assert_eq!(now.step(), steps_in(2 * HOUR));
            assert_eq!(flows(simulation), passed, "also before the next step");
        })));
        // It is done before the last step, and all of them are then taken anew.
        run.clock.run_until(end);
        whole.clock.run_until(end);
        let (simulation, expected) = (run.clock.simulated(), whole.clock.simulated());
        assert_eq!(simulation.building(), expected.building());
        assert_eq!(simulation.points().activity(), expected.points().activity());
        let logged = |it: &Simulation| {
            let point = "room-unit-1/room-temperature".parse().expect("a point");
            let log = it.trend_logs().get(&point).expect("a log");
            log.since(0).copied().collect::<Vec<_>>()
        };
        assert_eq!(logged(simulation), logged(expected));
        assert!(simulation.can_undo());
        assert!(!simulation.has_unsaved_changes());
        assert_eq!(run.save(), whole.save());
    }
    assert_eq!(run.clock.simulated().returns(), 2);
}

#[test]
fn a_run_goes_back_only_to_a_moment_that_is_kept() {
    let mut run = Run::new(building("one-room"));
    let control = run.clock.control();
    let refuse = |keep| Request::Return {
        keep,
        answer: Box::new(|outcome| assert_eq!(outcome, Err("no moment is kept".to_owned()))),
    };
    control.send(refuse(true));
    run.run(MINUTE);
    control.send(Request::Keep(granted()));
    control.send(Request::Return {
        keep: false,
        answer: granted(),
    });
    control.send(refuse(false));
    run.run(MINUTE);
    assert_eq!(run.now(), steps_in(2 * MINUTE));
}

#[test]
fn refrigerant_passes_as_before_when_the_run_goes_back() {
    let mut run = Run::new(building("cabinets"));
    run.run(10 * MINUTE);
    let flows = |it: &Simulation| {
        let circuits = it.refrigerant_circuits().iter();
        let all = circuits.flat_map(|it| it.branches().iter().map(|branch| it.flow(&branch.id)));
        all.collect::<Vec<_>>()
    };
    let before = flows(run.clock.simulated());
    assert!(before.iter().flatten().any(|flow| *flow != 0.0));

    let control = run.clock.control();
    control.send(Request::Keep(granted()));
    run.run(MINUTE);
    assert_ne!(flows(run.clock.simulated()), before);
    control.send(Request::Return {
        keep: false,
        answer: granted(),
    });
    control.send(Request::Look(Box::new(move |_, simulation| {
        assert_eq!(flows(simulation), before, "also before the next step");
    })));
    run.run(MINUTE);
}

/// The shots of the film view are made while a moment is kept. They stay, and are saved
/// without what the shots do to the building.
#[test]
fn shots_stay_when_the_run_goes_back() {
    let film: Film = serde_json::from_value(json!({ "shots": [{
        "name": "Opening",
        "speed": 60,
        "camera": [{
            "position": { "x_m": 0, "y_m": -20, "z_m": 5 },
            "target": { "x_m": 0, "y_m": 0, "z_m": 2 },
            "duration_s": 4
        }]
    }] }))
    .expect("a film");
    let mut run = Run::new(building("one-room"));
    let control = run.clock.control();
    let valve = |value| Command::ChangePhysically {
        point: "shut-off-valve-1/open".parse().expect("a point"),
        value: Value::Switch(value),
    };
    run.send(Command::Edit(Edit::Resize {
        equipment: id("ahu-1"),
        sizes: [(id("air-flow"), Value::Number(200.0))].into(),
    }));
    control.send(Request::Keep(granted()));
    run.send(valve(false));
    control.send(Request::SetFilm {
        film: film.clone(),
        answer: granted(),
    });
    // It is of a building without shots, and keeps those that there are now.
    run.send(Command::Undo);
    run.send(valve(false));
    run.run(MINUTE);
    let simulation = run.clock.simulated();
    assert_eq!(simulation.building().film(), Some(&film));
    assert!(simulation.has_unsaved_changes());

    control.send(Request::Return {
        keep: false,
        answer: granted(),
    });
    run.clock.run_until(steps_in(MINUTE) + 1);
    let simulation = run.clock.simulated();
    assert_eq!(simulation.building().film(), Some(&film));
    let open = simulation
        .points()
        .values(&"shut-off-valve-1/open".parse().expect("a point"));
    assert_eq!(open.and_then(|it| it.true_value), Some(Value::Switch(true)));
    run.send(Command::Undo);
    run.run(MINUTE);
    assert_eq!(run.clock.simulated().building().film(), Some(&film));
}

// The same as one run.

/// The weather changes, the unit stops and starts, and someone puts the valve in Hand and
/// forgets it. The frost protection then trips.
#[test]
fn five_hours_twice_give_the_same_as_ten_in_one_go() {
    let whole = assert_goes_on(&building("one-room"), 10, |hour| match hour {
        1 => vec![write("ahu-1/supply-air-setpoint", 21.0)],
        2 => vec![write("ahu-1/auto", false)],
        3 => vec![write("ahu-1/auto", true), set_outdoors(-17.3)],
        4 => vec![set_hand("ahu-1/heating-valve", 0.0)],
        6 => vec![write("ahu-1/alarm-acknowledge", true)],
        7 => vec![set_outdoors(3.1)],
        _ => vec![],
    });
    let changes = whole.clock.simulated().points().activity().iter();
    let mut protected = changes.filter(|it| it.who == Sender::Device);
    assert!(protected.next().is_some(), "nothing has tripped");
}

#[test]
fn radiators_go_on_from_a_saved_moment() {
    assert_goes_on(&building("radiator-room"), 4, |hour| match hour {
        1 => vec![write("room-unit-1/setpoint", 23.0)],
        3 => vec![write("room-unit-1/setpoint", 19.0)],
        _ => vec![],
    });
}

#[test]
fn a_substation_goes_on_from_a_saved_moment() {
    assert_goes_on(&building("district-heating"), 4, |hour| match hour {
        1 => vec![set_outdoors(-20.0)],
        3 => vec![set_outdoors(5.0)],
        _ => vec![],
    });
}

#[test]
fn refrigerant_goes_on_from_a_saved_moment() {
    assert_goes_on(&cooled_room(), 4, cooling);
}

fn cooling(hour: u64) -> Vec<Command> {
    match hour {
        0 => vec![
            set_outdoors(25.0),
            write("outside-1/fan", 100.0),
            write("cooler-1/fan", 100.0),
            write("cooler-1/expansion-valve", 50.0),
        ],
        1 => vec![write("outside-1/speed", 100.0)],
        3 => vec![write("outside-1/speed", 40.0)],
        _ => vec![],
    }
}

/// Four rooms on a Monday morning, when the people come and the sun rises. Heat goes through
/// the walls between them, and their air mixes on its way out.
#[test]
fn several_rooms_go_on_from_a_saved_moment() {
    let building = changed("four-rooms", &library(), |files| {
        files.change("building.json", |json| {
            json["start"] = json!("2026-01-12T06:00:00");
        });
    });
    let whole = assert_goes_on(&building, 6, |hour| match hour {
        2 => vec![set_people("meeting-room", 6.0)],
        4 => vec![set_people("meeting-room", 1.0)],
        _ => vec![],
    });
    let rooms: Vec<_> = whole.clock.simulated().rooms().collect();
    assert!(rooms.iter().any(|it| it.heat_from_sun > 0.0), "no sun");
    assert!(rooms.iter().all(|it| it.co2 > 430.0), "nobody was there");
}

/// The bench has a tank with two circuits, which one-room has not.
#[test]
fn a_tank_goes_on_from_a_saved_moment() {
    let building = changed("one-room", &types_with(&["heat-bench"]), |files| {
        files.add_equipment(json!({
            "id": "bench-1", "name": "Bench", "type": "heat-bench", "room": "room-1",
            "position": { "x_m": 1, "y_m": 1, "z_m": 1 },
        }));
        files.change("connections.json", |json| {
            let connections = json["connections"].as_array_mut().expect("a list");
            connections.extend([
                connection(
                    "bench-in",
                    "air",
                    "room-1/air",
                    "bench-1/air-in",
                    2.0,
                    200.0,
                ),
                connection(
                    "bench-out",
                    "air",
                    "bench-1/air-out",
                    "room-1/air",
                    2.0,
                    200.0,
                ),
            ]);
        });
    });
    let motors = ["fan", "charge-pump", "load-pump", "valve"];
    let whole = assert_goes_on(&building, 2, |hour| match hour {
        0 => motors
            .map(|it| set_hand(&format!("bench-1/{it}"), 100.0))
            .into(),
        _ => vec![set_hand("bench-1/charge-pump", 0.0)],
    });
    assert!(whole.value("bench-1/tank-temperature") > 25.0);
}

/// `one-room` with the real weather from this day on.
fn with_weather_from(day: &str) -> Building {
    changed("one-room", &library(), |files| {
        files.change("building.json", |json| {
            json["weather"] = json!({ "year": "stockholm-2019", "from": day });
        });
    })
}

#[test]
fn real_weather_goes_on_from_a_saved_moment() {
    assert_goes_on(&with_weather_from("2019-04-14"), 4, |hour| match hour {
        1 => vec![set_outdoors(-5.0)],
        3 => vec![Command::FollowWeather],
        _ => vec![],
    });
}

/// The weather takes ten minutes from one to the other.
#[test]
fn a_moment_can_be_saved_while_the_weather_changes() {
    let building = with_weather_from("2019-04-14");
    let mut whole = Run::new(building.clone());
    whole.run(MINUTE);
    whole.send(set_outdoors(-5.0));
    whole.run(4 * MINUTE);
    let temperature = whole.value("outdoor/temperature");
    let mut again = Run::from(building, &whole.save());
    assert_eq!(again.differences(), []);
    assert_eq!(again.value("outdoor/temperature"), temperature);
    whole.run(4 * MINUTE);
    again.run(4 * MINUTE);
    assert!(whole.value("outdoor/temperature") < temperature);
    assert!(whole.value("outdoor/temperature") > -5.0);
    assert_eq!(again.save(), whole.save());
}

/// In the middle of a change, and before the first step.
#[test]
fn a_moment_can_be_saved_at_any_step() {
    for steps in [0, 1, 777] {
        let mut whole = Run::new(building("one-room"));
        whole.send(set_outdoors(-3.0));
        whole.clock.run_until(steps);
        let mut again = Run::from(building("one-room"), &whole.save());
        assert_eq!(again.save(), whole.save(), "after {steps} steps");
        // The command had to wait for a step.
        if steps == 0 {
            again.send(set_outdoors(-3.0));
        }
        whole.clock.run_until(2000);
        again.clock.run_until(2000);
        assert_eq!(again.save(), whole.save(), "after {steps} steps");
    }
}

#[test]
fn saving_a_moment_does_not_change_the_run() {
    let mut watched = Run::new(building("one-room"));
    let mut alone = Run::new(building("one-room"));
    for _ in 0..5 {
        watched.run(MINUTE);
        assert_eq!(watched.save(), watched.save());
    }
    alone.run(5 * MINUTE);
    assert_eq!(watched.save(), alone.save());
}

#[test]
fn a_moment_is_the_same_after_it_was_in_a_file() {
    let mut run = Run::new(building("one-room"));
    run.run(MINUTE);
    let folder = TempDir::new().expect("a temporary folder");
    let file = folder.path().join("morning.json");
    fs::write(&file, "an old one").expect("a file");
    let now = run.clock.control().status().now;
    let moment = run.clock.simulated().save_moment(now);
    moment.save(&file).expect("it can be written");
    assert_eq!(SavedMoment::load(&file), Ok(moment));
    // Nothing is left of how it was written.
    let files = fs::read_dir(folder.path()).expect("a folder");
    assert_eq!(files.count(), 1);
}

// Another building than the one that was saved.

#[test]
fn what_did_not_change_goes_on_and_the_rest_is_listed() {
    let mut run = Run::new(building("one-room"));
    run.send(write("room-unit-1/setpoint", 22.5));
    run.send(set_hand("ahu-1/supply-fan", 55.0));
    run.run(HOUR);
    let moment = run.save();

    // Someone renames the shut-off valve in the files, and lengthens a pipe.
    let other = changed("one-room", &library(), |files| {
        for file in ["equipment.json", "connections.json"] {
            let path = files.folder.path().join(file);
            let text = fs::read_to_string(&path).expect("a file");
            let text = text.replace("\"shut-off-valve-1\"", "\"hand-valve-1\"");
            fs::write(path, text).expect("a file");
        }
        files.change("connections.json", |json| {
            let connections = json["connections"].as_array_mut().expect("a list");
            let water = connections.iter_mut().find(|it| it["medium"] == "water");
            water.expect("a pipe")["sizes"]["length"]["value"] = json!(40);
        });
    });
    let mut again = Run::from(other, &moment);
    let listed = again.differences();
    let expected = [("hand-valve-1", Why::New), ("shut-off-valve-1", Why::Gone)];
    let expected = expected.map(|(it, why)| Difference {
        what: What::Equipment,
        id: id(it),
        why,
    });
    assert_eq!(listed, expected);
    let texts: Vec<_> = listed.iter().map(ToString::to_string).collect();
    assert_eq!(
        texts,
        [
            "The equipment \"hand-valve-1\" is new, and starts from normal values",
            "The equipment \"shut-off-valve-1\" is no longer in the building",
        ]
    );

    for point in [
        "room-unit-1/room-temperature",
        "room-unit-1/setpoint",
        "ahu-1/supply-fan",
        "ahu-1/supply-air",
        "ahu-1/coil-return-water",
    ] {
        assert_eq!(again.value(point), run.value(point), "{point}");
    }
    assert_balance(&mut again.clock, HOUR);
    assert!((again.value("ahu-1/supply-fan") - 55.0).abs() < 1e-9);
}

/// It moves there as after a change in a run, so that nothing outdoors jumps.
#[test]
fn a_moment_goes_over_to_the_weather_that_the_building_has_now() {
    let by_hand = || building("one-room");
    let april = || with_weather_from("2019-04-14");
    let july = || with_weather_from("2019-07-14");
    // Before, what someone set then, now, and what it comes to. `None` is the real weather.
    for (before, set, now, expected) in [
        (by_hand(), Some(-3.0), july(), None),
        (april(), None, july(), None),
        (april(), Some(-3.0), july(), Some(-3.0)),
        (july(), Some(20.0), by_hand(), Some(-10.0)),
    ] {
        let mut run = Run::new(before);
        run.run(MINUTE);
        if let Some(temperature) = set {
            run.send(set_outdoors(temperature));
        }
        run.run(HOUR);
        let mut again = Run::from(now.clone(), &run.save());
        let [difference] = &again.differences()[..] else {
            panic!("{:?}", again.differences());
        };
        assert_eq!(difference.what, What::Weather);
        assert_eq!(
            difference.to_string(),
            "The weather outdoors is another one now, and changes to that"
        );
        let outdoors = "outdoor/temperature";
        assert_eq!(again.value(outdoors), run.value(outdoors));
        again.run(MINUTE);
        assert!((again.value(outdoors) - run.value(outdoors)).abs() < 1.5);
        again.run(10 * MINUTE);
        let expected = expected.unwrap_or_else(|| {
            let mut other = Run::new(now);
            other.run(HOUR + 12 * MINUTE);
            other.value(outdoors)
        });
        assert!((again.value(outdoors) - expected).abs() < 1e-9);
    }
}

/// Someone may have changed the file.
#[test]
fn weather_that_cannot_be_is_not_taken_from_a_moment() {
    let mut run = Run::new(building("one-room"));
    run.run(MINUTE);
    for (field, value) in [
        ("by_hand", json!(null)),
        ("by_hand", json!(1e9)),
        ("now", json!(1)),
    ] {
        let mut moment: Json = serde_json::from_str(&run.save()).expect("JSON");
        moment["outdoors"]["weather"][field] = value;
        let mut again = Run::from(building("one-room"), &moment.to_string());
        assert_eq!(again.differences().len(), 1);
        again.run(MINUTE);
        assert!((again.value("outdoor/temperature") - -10.0).abs() < 1e-9);
    }
}

#[test]
fn equipment_of_another_type_starts_from_normal_values() {
    let mut run = Run::new(building("one-room"));
    run.run(MINUTE);
    let mut moment: Json = serde_json::from_str(&run.save()).expect("JSON");
    moment["equipment"]["room-unit-1"]["type"] = json!("radiator");
    let again = Run::from(building("one-room"), &moment.to_string());
    let expected = Difference {
        what: What::Equipment,
        id: id("room-unit-1"),
        why: Why::Other,
    };
    assert_eq!(again.differences(), [expected]);
}

/// The type of the equipment got another sensor since, or a wall another layer.
#[test]
fn parts_that_do_not_fit_start_from_normal_values() {
    let mut run = Run::new(building("one-room"));
    run.run(HOUR);
    let mut moment: Json = serde_json::from_str(&run.save()).expect("JSON");
    let unit = &mut moment["equipment"]["ahu-1"]["state"];
    let removed = unit.as_object_mut().expect("parts");
    assert!(removed.remove("point supply-air").is_some());
    let wall = &mut moment["rooms"]["room-1"]["state"]["room"]["surfaces"]["south wall"]["nodes"];
    assert!(wall.as_array_mut().expect("a list").pop().is_some());

    let mut again = Run::from(building("one-room"), &moment.to_string());
    let expected = [(What::Room, "room-1"), (What::Equipment, "ahu-1")];
    let expected = expected.map(|(what, it)| Difference {
        what,
        id: id(it),
        why: Why::Changed,
    });
    assert_eq!(again.differences(), expected);
    let valve = "ahu-1/heating-valve";
    assert_eq!(again.value(valve), run.value(valve));
    assert_balance(&mut again.clock, HOUR);
}

/// Nobody but the program itself knows what it remembers.
#[test]
fn a_program_of_your_own_is_listed_because_it_starts_anew() {
    let building = changed("one-room", &types_with(&["own-heater"]), |files| {
        files.add_equipment(own_heater());
    });
    let run = Run::new(building.clone());
    let again = Run::from(building, &run.save());
    let expected = Difference {
        what: What::Equipment,
        id: id("heater-1"),
        why: Why::Program,
    };
    assert_eq!(again.differences(), [expected]);
}

fn own_heater() -> Json {
    json!({
        "id": "heater-1", "name": "Heater", "type": "own-heater", "room": "room-1",
        "position": { "x_m": 1, "y_m": 1, "z_m": 1 },
        "sizes": { "power": { "value": 2, "unit": "kW" } },
    })
}

/// A folder with the type of the own heater, after a change to its file.
fn own_type(change: impl FnOnce(&mut Json)) -> Files {
    let mut files = Files {
        folder: TempDir::new().expect("a temporary folder"),
    };
    let folder = files.folder.path().join("own-heater");
    fs::create_dir(&folder).expect("a folder");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/own-heater");
    let file = "equipment.json";
    fs::copy(fixture.join(file), folder.join(file)).expect("a copy");
    files.change("own-heater/equipment.json", change);
    files
}

/// `one-room` with an own heater whose program calculates it, and that can hold so many kWh.
fn heat_store(storage: f64) -> Building {
    let files = own_type(|json| {
        json["body"] = json!([{
            "id": "core", "type": "custom", "paths": {},
            "sizes": {
                "power": { "size": "power" },
                "heat": { "value": 5, "unit": "kW" },
                "coldest": { "value": 0, "unit": "°C" },
                "warmest": { "value": 60, "unit": "°C" },
                "storage": { "value": storage, "unit": "kWh" },
                "stored": { "value": 0, "unit": "kWh" },
            },
        }]);
        json["sensors"][0]["measures"]["power"]["part"] = json!("core");
        json["actuators"] = json!([]);
        json["points"] = json!([{ "sensor": { "id": "power" } }]);
    });
    let own = load(&files.folder.path().join("own-heater"));
    let (type_id, own) = own.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    let mut types = library();
    types.insert(type_id, own);
    changed("one-room", &types, |files| {
        files.add_equipment(own_heater())
    })
}

/// The program starts anew, but the simulator keeps count of the heat. A smaller store holds
/// what it can.
#[test]
fn a_part_that_a_program_calculates_keeps_the_heat_that_it_holds() {
    let stored_in = |text: &str| {
        let json: Json = serde_json::from_str(text).expect("JSON");
        json["equipment"]["heater-1"]["state"]["core"]["stored"].as_f64()
    };
    let run = Run::new(heat_store(1.0));
    let mut moment: Json = serde_json::from_str(&run.save()).expect("JSON");
    moment["equipment"]["heater-1"]["state"]["core"]["stored"] = json!(1.8e6);
    let moment = moment.to_string();

    let again = Run::from(heat_store(1.0), &moment);
    assert_eq!(stored_in(&again.save()), Some(1.8e6));
    let mut smaller = Run::from(heat_store(0.25), &moment);
    assert_eq!(stored_in(&smaller.save()), Some(0.9e6));
    assert_balance(&mut smaller.clock, MINUTE);
}

/// The files of the building do not say what the type is like.
#[test]
fn another_version_of_your_own_equipment_is_no_change_of_the_building() {
    let building = changed("one-room", &types_with(&["own-heater"]), |files| {
        files.add_equipment(own_heater());
    });
    let mut run = Run::new(building);
    let before = run.clock.simulated().building().clone();
    let files = own_type(|json| json["name"] = json!("Better heater"));
    let own = OwnEquipment {
        types: vec![files.folder.path().join("own-heater")],
        all: None,
    };
    let control = run.clock.control();
    control.send(Request::UseEquipment(own.read()));
    run.clock.run_until(1);
    let simulation = run.clock.simulated();
    assert_eq!(simulation.equipment_problems(), []);
    assert_ne!(*simulation.building(), before, "the type is another one");
    assert!(!simulation.has_unsaved_changes());
}

/// Longer pipes hold more. Someone has opened the circuit, and filled it again.
#[test]
fn a_changed_refrigerant_circuit_is_filled_again() {
    let mut run = Run::new(cooled_room());
    run.work(0..2, cooling);
    let other = cooled_room_with(30.0);
    let new = Run::new(other.clone());
    let mut again = Run::from(other, &run.save());
    assert_eq!(again.differences(), []);

    let mass = |run: &Run| run.clock.simulated().refrigerant_circuits()[0].mass();
    assert!((mass(&again) / mass(&new) - 1.0).abs() < 0.05);
    let pressure = "outside-1/high-pressure";
    assert_eq!(again.value(pressure), run.value(pressure));
    assert_balance(&mut again.clock, HOUR);
    let circuit = &again.clock.simulated().refrigerant_circuits()[0];
    assert!(circuit.is_in_table());
}

#[test]
fn changes_can_be_made_and_undone_after_a_moment_is_opened() {
    let mut run = Run::new(building("one-room"));
    run.run(MINUTE);
    let mut again = Run::from(building("one-room"), &run.save());
    assert!(!again.clock.simulated().can_undo());
    assert!(!again.clock.simulated().has_unsaved_changes());

    again.send(Command::Edit(Edit::Resize {
        equipment: id("ahu-1"),
        sizes: [(id("supply-fan-pressure"), Value::Number(400.0))].into(),
    }));
    again.run(MINUTE);
    assert!(again.clock.simulated().has_unsaved_changes());
    again.send(Command::Undo);
    again.run(MINUTE);
    assert!(!again.clock.simulated().has_unsaved_changes());
}

// Files that cannot be opened.

#[test]
fn a_moment_from_a_newer_version_is_refused_with_a_clear_message() {
    // Everything else in it may have changed too.
    let newer = json!({ "format_version": FORMAT_VERSION + 1, "content": "something new" });
    let problem = SavedMoment::read("noon.json", &newer.to_string()).expect_err("it is newer");
    assert_eq!(
        problem.to_string(),
        "noon.json: format_version: this moment was saved with a newer version of Building \
         Simulator, in format 2. This version reads format 1. Install the newest version to open \
         it"
    );
    let older = json!({ "format_version": 0 });
    let problem = SavedMoment::read("noon.json", &older.to_string()).expect_err("it is old");
    assert!(problem.message.contains("an old version"), "{problem}");
}

#[test]
fn a_moment_of_another_building_is_refused() {
    let run = Run::new(building("radiator-room"));
    let moment = SavedMoment::read("noon.json", &run.save()).expect("a moment");
    let refused = Simulation::start_from(building("one-room"), &moment);
    let reason = refused.err().expect("it is of another building");
    assert_eq!(
        reason,
        "this moment belongs to the building \"room-with-a-radiator\", and not to \"one-room\""
    );

    // The files can say which building it is. A copy with another name is then still it.
    let copy = changed("one-room", &library(), |files| {
        files.change("building.json", |json| {
            json["id"] = json!("room-with-a-radiator");
            json["name"] = json!("A copy");
        });
    });
    assert_eq!(copy.id(), id("room-with-a-radiator"));
    assert!(moment.check_is_of(&copy).is_ok());
}

#[test]
fn a_damaged_file_says_where_it_is_wrong() {
    let run = Run::new(building("one-room"));
    let text = run.save();
    let (half, _) = text.split_once("\"networks\"").expect("the last part");
    for (damaged, expected) in [
        ("not JSON".to_owned(), "expected ident"),
        (half.to_owned(), "EOF"),
        (text.replace("\"step\": 0", "\"step\": -1"), "step: "),
        (
            text.replace("\"step\": 0", "\"step\": 99999999999999"),
            "step: no run is that long",
        ),
        ("{}".to_owned(), "missing field `format_version`"),
    ] {
        let problem = SavedMoment::read("noon.json", &damaged).expect_err(expected);
        assert!(problem.to_string().contains(expected), "{problem}");
    }
    let nowhere = SavedMoment::load(Path::new("nowhere/noon.json")).expect_err("no file");
    assert!(nowhere.message.starts_with("cannot read "), "{nowhere}");
}

// The building itself.

#[test]
fn saving_an_unchanged_building_leaves_its_folder_as_it_was() {
    for name in ["one-room", "radiator-room", "district-heating"] {
        let folder = TempDir::new().expect("a temporary folder");
        let files = || -> Vec<_> {
            let files = fs::read_dir(folder.path()).expect("a folder");
            let mut files: Vec<_> = files
                .map(|it| it.expect("a file").path())
                .map(|it| (it.clone(), fs::read(&it).expect("a file")))
                .collect();
            files.sort();
            files
        };
        for file in fs::read_dir(folder_of(name)).expect("a folder") {
            let file = file.expect("a file").path();
            if file.is_file() {
                let copy = folder.path().join(file.file_name().expect("a name"));
                fs::copy(&file, copy).expect("a copy");
            }
        }
        let before = files();
        let mut run = Run::new(file::load(folder.path(), &library()).expect("a building"));
        run.run(MINUTE);
        file::save(run.clock.simulated().building(), folder.path()).expect("it can be saved");
        assert_eq!(files(), before, "{name}");
    }
}
