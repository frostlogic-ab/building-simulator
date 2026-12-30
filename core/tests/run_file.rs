//! Recordings of a run: what is in the file, reading it from any time, and files that
//! were cut off.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use bsim_core::api::protocol::Json;
use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::commands::Edit;
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{AddressBook, Device, Protocol};
use bsim_core::recorder::run_file::{CannotOpen, RunFile, RunWriter, summary};
use bsim_core::recorder::{Interval, Progress, Recording};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Map, Value as JsonValue, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const TEMPERATURE: &str = "room-unit-1/room-temperature";
const VALVE: &str = "shut-off-valve-1/open";

fn building(name: &str) -> Building {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name);
    file::load(&folder, &library()).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn every(seconds: f64) -> Interval {
    Interval::from_seconds(seconds).expect("a multiple of a step")
}

fn addresses(clock: &Clock<Simulation>) -> AddressBook {
    let devices = Device::all(clock.simulated());
    Modbus::default().address_lists(&devices).into()
}

fn change(clock: &Clock<Simulation>, command: Command) {
    let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
    clock.control().send(Request::Change(command, answer));
}

/// Closes the hand valve of the heating.
fn close_valve() -> Command {
    Command::ChangePhysically {
        point: VALVE.parse().expect("a point"),
        value: Value::Switch(false),
    }
}

/// Another size for the fans, which changes the model.
fn resize_fan(flow: f64) -> Command {
    let id = |text: &str| Id::try_from(text.to_owned()).expect("a valid id");
    Command::Edit(Edit::Resize {
        equipment: id("ahu-1"),
        sizes: BTreeMap::from([(id("air-flow"), Value::Number(flow))]),
    })
}

/// What a reader knows of the building at one time.
#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    seconds: f64,
    points: Map<String, JsonValue>,
    flows: Map<String, JsonValue>,
}

impl Now {
    fn take_in(&mut self, run: &RunFile, sample: &Json) {
        let sample = parse(sample);
        self.seconds = sample["seconds"].as_f64().expect("a number");
        if run.changes().iter().any(|it| it.seconds == self.seconds) {
            // As the app does: what is gone from the model is forgotten.
            let left = points_at(run, self.seconds);
            self.points.retain(|id, _| left.contains(id));
            self.flows.clear();
        }
        for (all, name) in [(&mut self.points, "points"), (&mut self.flows, "flows")] {
            let new = sample.get(name).and_then(JsonValue::as_object);
            all.extend(new.cloned().unwrap_or_default());
        }
        self.points.sort_keys();
        self.flows.sort_keys();
    }

    fn number(&self, point: &str, version: &str) -> f64 {
        let value = &self.points[point][version];
        value.as_f64().unwrap_or_else(|| panic!("{point}: {value}"))
    }
}

fn parse(json: &Json) -> JsonValue {
    serde_json::from_str(json.text()).expect("JSON")
}

/// The ids of the points that the model has at this time.
fn points_at(run: &RunFile, seconds: f64) -> BTreeSet<String> {
    let changes = run.changes().iter().rev();
    let changes = changes.filter(|it| it.seconds <= seconds);
    let newest = changes
        .map(|it| parse(&it.model))
        .find_map(|it| it.get("points").cloned());
    let points = newest.unwrap_or_else(|| parse(run.model())["points"].clone());
    let points = points.as_array().expect("a list").iter();
    let ids = points.map(|it| it["id"].as_str().expect("an id").to_owned());
    ids.collect()
}

/// Everything from the first sample on, as someone who plays the recording sees it.
fn play(run: &RunFile) -> Vec<Now> {
    let mut now = Now::default();
    let mut all = Vec::new();
    for part in 0..run.parts().count() {
        for sample in run.read(part).expect("it can be read").expect("a part") {
            now.take_in(run, &sample);
            all.push(now.clone());
        }
    }
    all
}

/// Only what is needed for this time, as after a jump.
fn jump(run: &RunFile, seconds: f64) -> Now {
    let part = run.part_at(seconds);
    let mut now = Now::default();
    for sample in run.read(part).expect("it can be read").expect("a part") {
        let mut next = now.clone();
        next.take_in(run, &sample);
        if next.seconds > seconds {
            break;
        }
        now = next;
    }
    now
}

/// Two hours of one room, a sample a minute. The fans get another size after 30 minutes
/// and 20 seconds, and the heating is closed half a minute before
/// an hour has passed.
fn record_two_hours(folder: &TempDir) -> PathBuf {
    let changes = [
        (30 * MINUTE + MINUTE / 3, resize_fan(200.0)),
        (HOUR - MINUTE / 2, close_valve()),
    ];
    record(folder, 2 * HOUR, changes)
}

/// Records one room for `length`, a sample a minute. Each change comes at its time, which
/// is not that of a sample.
fn record<const N: usize>(
    folder: &TempDir,
    length: Duration,
    changes: [(Duration, Command); N],
) -> PathBuf {
    let path = folder.path().join("one-room.bsimrun");
    let mut clock = Simulation::start(building("buildings/one-room"));
    let network = addresses(&clock);
    let control = clock.control();
    control.set_mode(Mode::Batch);
    let mut writer = RunWriter::new(File::create_new(&path).expect("a file"), every(60.0));
    writer.name_bms(["127.0.0.1:50000".to_owned()]);
    let end = steps_in(length);
    let mut changes = changes.into_iter().peekable();
    let mut next = 0;
    while next <= end {
        while let Some((at, command)) = changes.next_if(|(at, _)| steps_in(*at) < next) {
            clock.run_until(steps_in(at));
            change(&clock, command);
        }
        clock.run_until(next);
        let sample = writer.record(control.status().now, clock.simulated(), &network);
        sample.expect("it should be written");
        next = writer.next_after(next);
    }
    writer.finish().expect("it should be completed");
    path
}

#[test]
fn a_jump_to_any_time_gives_the_same_as_playing_up_to_it() {
    let folder = TempDir::new().expect("a temporary folder");
    let run = RunFile::open(&record_two_hours(&folder)).expect("a recording");
    assert!(run.is_complete());
    assert_eq!((run.first(), run.last()), (0.0, 7200.0));
    assert_eq!(run.interval(), 60.0);
    assert!(run.parts().count() > 1, "there is nothing to jump over");

    let played = play(&run);
    assert_eq!(played.len(), 121);
    for (minute, now) in played.iter().enumerate() {
        assert_eq!(now.seconds, minute as f64 * 60.0);
        assert_eq!(jump(&run, now.seconds), *now, "minute {minute}");
        // Between two samples, it is as at the first of them.
        assert_eq!(jump(&run, now.seconds + 59.0), *now, "minute {minute}");
    }
}

#[test]
fn the_values_are_those_of_the_run() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("run.bsimrun");
    let mut clock = Simulation::start(building("buildings/one-room"));
    let network = addresses(&clock);
    let control = clock.control();
    control.set_mode(Mode::Batch);
    let mut writer = RunWriter::new(File::create_new(&path).expect("a file"), every(10.0));
    let temperature = TEMPERATURE.parse().expect("a point");
    let mut expected = Vec::new();
    for sample in 0..100 {
        clock.run_until(sample * 20);
        let now = control.status().now;
        let written = writer.record(now, clock.simulated(), &network);
        written.expect("it should be written");
        let values = clock.simulated().points().values(&temperature);
        expected.push(values.expect("the point"));
    }
    // It was not finished, and is complete all the same but for its end.
    drop(writer);
    let run = RunFile::open(&path).expect("a recording");
    assert!(!run.is_complete());
    let played = play(&run);
    assert_eq!(played.len(), expected.len());
    for (now, values) in played.iter().zip(expected) {
        for (version, value) in [
            ("true_value", values.true_value),
            ("measured", values.measured),
        ] {
            let Some(Value::Number(value)) = value else {
                panic!("{TEMPERATURE} has no {version}");
            };
            let recorded = now.number(TEMPERATURE, version);
            assert!((recorded - value).abs() < 1e-5, "{recorded} for {value}");
        }
    }
}

#[test]
fn a_recording_that_goes_on_from_a_moment_has_the_start_of_that_run() {
    let mut clock = Simulation::start(building("buildings/one-room"));
    clock.control().set_mode(Mode::Batch);
    clock.run_until(steps_in(HOUR));
    let now = clock.control().status().now;
    let moment = clock.simulated().save_moment(now);

    // The start in the files has changed since. The run still began when it did.
    let folder = TempDir::new().expect("a temporary folder");
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    for entry in fs::read_dir(original).expect("a folder") {
        let entry = entry.expect("a file").path();
        if entry.is_file() {
            let copy = folder.path().join(entry.file_name().expect("a name"));
            fs::copy(&entry, copy).expect("a copy");
        }
    }
    let main_file = folder.path().join("building.json");
    let text = fs::read_to_string(&main_file).expect("the file");
    let later = text.replace("2026-01-12T00:00:00", "2026-03-01T00:00:00");
    assert_ne!(later, text);
    fs::write(&main_file, later).expect("the file");
    let changed = file::load(folder.path(), &library()).expect("a valid building");

    let mut clock = Simulation::start_from(changed, &moment).expect("its own moment");
    let network = addresses(&clock);
    let path = folder.path().join("run.bsimrun");
    let mut writer = RunWriter::new(File::create_new(&path).expect("a file"), every(60.0));
    clock.control().set_mode(Mode::Batch);
    clock.run_until(steps_in(HOUR + MINUTE));
    let now = clock.control().status().now;
    let written = writer.record(now, clock.simulated(), &network);
    written.expect("it should be written");
    writer.finish().expect("it should be completed");

    let run = RunFile::open(&path).expect("a recording");
    let model = parse(run.model());
    assert_eq!(model["start"], "2026-01-12T00:00:00");
    let first = &run.read(0).expect("it can be read").expect("a part")[0];
    assert_eq!(parse(first)["time"], time_at(&model, 3660));
}

#[test]
fn every_sample_has_the_temperature_of_every_room() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("four rooms.bsimrun");
    let four_rooms = building("buildings/four-rooms");
    let rooms: BTreeSet<_> = four_rooms.rooms().iter().map(|it| it.id.clone()).collect();
    let mut clock = Simulation::start(four_rooms);
    let network = addresses(&clock);
    let control = clock.control();
    control.set_mode(Mode::Batch);
    let file = File::create_new(&path).expect("a file");
    let mut writer = RunWriter::new(file, every(10.0));
    let mut truth = Vec::new();
    for sample in 0..5 {
        clock.run_until(sample * 20);
        let simulation = clock.simulated();
        let written = writer.record(control.status().now, simulation, &network);
        written.expect("it should be written");
        let now = simulation.rooms().map(|it| (it.id.clone(), it.temperature));
        truth.push(now.collect::<BTreeMap<_, _>>());
    }
    writer.finish().expect("it should be completed");

    let run = RunFile::open(&path).expect("it can be opened");
    let samples = run.read(0).expect("it can be read").expect("a part");
    assert_eq!(samples.len(), truth.len());
    for (sample, truth) in samples.iter().zip(truth) {
        let told = parse(sample)["room_temperatures"].clone();
        let told = told.as_object().expect("the temperatures").clone();
        assert_eq!(told.len(), rooms.len());
        for (room, celsius) in truth {
            let told = told[room.as_str()].as_f64().expect("a number");
            assert!(
                (told - celsius).abs() < 0.006,
                "{room}: {told} °C, not {celsius}"
            );
        }
    }
}

#[test]
fn it_has_the_electricity_of_the_run() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("office.bsimrun");
    let mut clock = Simulation::start(building("templates/office"));
    let network = addresses(&clock);
    let control = clock.control();
    control.set_mode(Mode::Batch);
    let mut writer = RunWriter::new(File::create_new(&path).expect("a file"), every(1.0));
    for step in [20, 22, 24] {
        if step == 24 {
            let off = Command::ChangePhysically {
                point: "main-board-1/breaker-6".parse().expect("a point"),
                value: Value::Switch(false),
            };
            change(&clock, off);
        }
        clock.run_until(step);
        let written = writer.record(control.status().now, clock.simulated(), &network);
        written.expect("it should be written");
    }
    writer.finish().expect("it should be completed");

    let run = RunFile::open(&path).expect("it can be opened");
    let samples = run.read(0).expect("it can be read").expect("a part");
    let samples: Vec<_> = samples.iter().map(parse).collect();
    let power =
        |sample: usize| samples[sample]["electricity"]["floor-board-2-cable"]["power"].as_f64();
    assert!(power(0).expect("a number") > 0.0);
    assert_eq!(power(2), Some(0.0));
    assert!(samples[0].get("without_power").is_none());
    let dead = samples[2]["without_power"].as_array().expect("a list");
    assert!(dead.contains(&json!("lighting-1")));
}

/// Undo asks the same of the equipment as before. Its values are then as they were, and
/// have to be in the file all the same, because a reader forgot them.
#[test]
fn equipment_that_comes_back_has_all_its_values_at_once() {
    const ON: &str = "electric-heater-1/on";
    const SETPOINT: &str = "electric-heater-1/setpoint";

    let id = |text: &str| Id::try_from(text.to_owned()).expect("a valid id");
    let heater = json!({
        "id": "electric-heater-1",
        "name": "Heater",
        "type": "electric-heater",
        "room": "room-1",
        "position": { "x_m": 6, "y_m": 1, "z_m": 0 },
    });
    let add = Command::Edit(Edit::Add {
        equipment: serde_json::from_value(heater).expect("equipment"),
        connections: vec![],
    });
    let remove = Command::Edit(Edit::Remove {
        equipment: id("electric-heater-1"),
    });
    let half = MINUTE / 2;
    let changes = [
        (5 * MINUTE + half, add),
        (10 * MINUTE + half, remove),
        (15 * MINUTE + half, Command::Undo),
    ];
    let folder = TempDir::new().expect("a temporary folder");
    let run = RunFile::open(&record(&folder, 20 * MINUTE, changes)).expect("a recording");
    // The first sample of the next part has every value anyway.
    assert_eq!(run.parts().count(), 1);

    let played = play(&run);
    for now in &played {
        let has: BTreeSet<_> = now.points.keys().cloned().collect();
        assert_eq!(has, points_at(&run, now.seconds), "at {} s", now.seconds);
        assert_eq!(jump(&run, now.seconds), *now);
    }
    let asked = |minute: usize| {
        let asked = |point: &str| Some(played[minute].points.get(point)?["commanded"].clone());
        [asked(ON), asked(SETPOINT)]
    };
    assert_eq!(asked(10)[0], Some(json!(true)));
    assert_eq!(asked(11), [None, None]);
    assert_eq!(asked(16), asked(10));
}

#[test]
fn it_has_the_model_its_changes_and_the_activity_list() {
    let folder = TempDir::new().expect("a temporary folder");
    let run = RunFile::open(&record_two_hours(&folder)).expect("a recording");
    let air_flow = |model: &JsonValue| {
        let equipment = model["equipment"].as_array().expect("a list").iter();
        let unit = equipment.clone().find(|it| it["id"] == "ahu-1");
        unit.expect("the unit")["sizes"]["air-flow"]["value"].clone()
    };

    let model = parse(run.model());
    assert_eq!(model["name"], building("buildings/one-room").name());
    assert_ne!(air_flow(&model), 200.0);
    // The first sample after 30 minutes and 20 seconds.
    let resized = run.changes().first().expect("a change");
    assert_eq!(resized.seconds, 31.0 * 60.0);
    assert_eq!(air_flow(&parse(&resized.model)), 200.0);

    let entries = run.activity().iter().flat_map(|it| {
        let JsonValue::Array(entries) = parse(&it.entries) else {
            panic!("not a list: {it:?}");
        };
        entries.into_iter().map(move |entry| (it.seconds, entry))
    });
    let yours: Vec<_> = entries.filter(|(_, it)| it["who"] == "You").collect();
    let [(resized, size), (closed, valve)] = &yours[..] else {
        panic!("{yours:#?}");
    };
    // The list has the exact time, and the seconds say with which sample it came.
    assert_eq!((*resized, &size["time"]), (1860.0, &time_at(&model, 1820)));
    assert_eq!((*closed, &valve["time"]), (3600.0, &time_at(&model, 3570)));
    assert_eq!(valve["equipment"], "shut-off-valve-1");
    assert_eq!(run.bms(), ["127.0.0.1:50000"]);

    let is_open = |seconds| jump(&run, seconds).points[VALVE]["true_value"].clone();
    assert_eq!(
        (is_open(3599.0), is_open(3600.0)),
        (json!(true), json!(false))
    );
}

fn time_at(model: &JsonValue, seconds: i64) -> JsonValue {
    let start: chrono::NaiveDateTime =
        serde_json::from_value(model["start"].clone()).expect("a time");
    json!(start + chrono::TimeDelta::seconds(seconds))
}

/// The disk is full, or the computer was switched off.
#[test]
fn a_file_that_was_cut_off_opens_up_to_its_last_full_sample() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = record_two_hours(&folder);
    let whole = play(&RunFile::open(&path).expect("a recording"));
    let bytes = fs::read(&path).expect("the file");
    let cut = folder.path().join("cut.bsimrun");

    let (mut lengths, mut refused) = (Vec::new(), 0);
    // A prime number, so that it is cut everywhere in the frames.
    for size in (0..bytes.len()).step_by(997) {
        fs::write(&cut, &bytes[..size]).expect("a file");
        let run = match RunFile::open(&cut) {
            Ok(run) => run,
            Err(CannotOpen::Empty | CannotOpen::NotARecording) if lengths.is_empty() => {
                refused += 1;
                continue;
            }
            Err(problem) => panic!("{size} bytes: {problem}"),
        };
        assert!(!run.is_complete(), "{size} bytes");
        let played = play(&run);
        assert_eq!(played, whole[..played.len()], "{size} bytes");
        assert_eq!(run.last(), played.last().expect("a sample").seconds);
        // Nothing that came with a sample that is not there.
        assert!(run.changes().iter().all(|it| it.seconds <= run.last()));
        assert!(run.activity().iter().all(|it| it.seconds <= run.last()));
        lengths.push(played.len());
    }
    assert!(refused > 0, "it was never cut in the first sample");
    assert!(lengths.is_sorted());
    // In the middle, and close to the end.
    assert!(
        lengths.contains(&60) && lengths.last() > Some(&115),
        "{lengths:?}"
    );

    // One byte before the end of the last sample loses that one only.
    let end = 17;
    fs::write(&cut, &bytes[..bytes.len() - end - 1]).expect("a file");
    let run = RunFile::open(&cut).expect("a recording");
    assert_eq!(run.last(), 7140.0);
    assert_eq!(summary(&cut).expect("a recording").length, None);
    // With all of it but the end, nothing is lost.
    fs::write(&cut, &bytes[..bytes.len() - end]).expect("a file");
    assert_eq!(play(&RunFile::open(&cut).expect("a recording")), whole);
}

#[test]
fn a_damaged_file_opens_up_to_the_damage_and_another_file_does_not() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = record_two_hours(&folder);
    let bytes = fs::read(&path).expect("the file");
    let open = |bytes: &[u8]| {
        let path = folder.path().join("changed.bsimrun");
        fs::write(&path, bytes).expect("a file");
        RunFile::open(&path)
    };

    let mut damaged = bytes.clone();
    damaged[bytes.len() / 2] ^= 1;
    let run = open(&damaged).expect("a recording");
    assert!(run.last() > 0.0 && run.last() < 7200.0, "{}", run.last());
    play(&run);

    assert!(matches!(open(b"{}"), Err(CannotOpen::NotARecording)));
    let mut newer = bytes;
    newer[8] = 200;
    assert!(matches!(open(&newer), Err(CannotOpen::TooNew)));
}

#[test]
fn a_running_building_is_recorded_at_exact_times_until_it_is_stopped() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("live.bsimrun");
    let mut clock = Simulation::start(building("buildings/one-room"));
    let network = addresses(&clock);
    let control = clock.control();
    let thread = thread::spawn(move || clock.run());

    let recording = Recording::start(&path, every(5.0), control.clone(), network.clone());
    let recording = recording.expect("a recording");
    let wait_until = |is_so: &dyn Fn(&Progress) -> bool| {
        let mut looks = (0..1_000).map(|_| {
            thread::sleep(Duration::from_millis(10));
            recording.progress()
        });
        assert!(looks.any(|it| is_so(&it)), "{:?}", recording.progress());
    };
    // The first sample is taken at once, also while time stands still.
    wait_until(&|it| it.bytes > 0);
    control.set_mode(Mode::Batch);
    wait_until(&|it| it.seconds >= 300.0);
    control.set_mode(Mode::Paused);
    // While time stands still, a change comes with the last sample.
    thread::sleep(Duration::from_millis(100));
    let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
    control.send(Request::Change(close_valve(), answer));
    let progress = recording.stop();
    let stopped = control.status().now.seconds();
    control.stop();
    thread.join().expect("the clock should end");

    assert_eq!(progress.problem, None);
    assert_eq!(progress.seconds, stopped);
    assert_eq!(progress.bytes, fs::metadata(&path).expect("a file").len());
    let run = RunFile::open(&path).expect("a recording");
    assert!(run.is_complete());
    let played = play(&run);
    let (last, others) = played.split_last().expect("samples");
    for (index, now) in others.iter().enumerate() {
        assert!(now.seconds == index as f64 * 5.0 || now.seconds == stopped);
    }
    assert_eq!(last.seconds, stopped);
    assert_eq!(last.points[VALVE]["true_value"], false);
    let summary = summary(&path).expect("a recording");
    assert_eq!(summary.length, Some(stopped));

    // It never writes over another one.
    let again = Recording::start(&path, every(5.0), control, network);
    assert!(again.is_err());
}

#[test]
fn a_recording_that_cannot_go_on_says_why() {
    struct Full;
    impl std::io::Write for Full {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::StorageFull.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let clock = Simulation::start(building("buildings/one-room"));
    let mut writer = RunWriter::new(Full, every(1.0));
    let now = clock.control().status().now;
    let written = writer.record(now, clock.simulated(), &addresses(&clock));
    let problem = written.expect_err("the disk is full");
    assert_eq!(problem.kind(), std::io::ErrorKind::StorageFull);
}

/// A day of the office as the template starts, with people, sun and real weather.
#[test]
fn a_day_of_the_office_takes_less_than_200_mb() {
    const LIMIT: u64 = 200_000_000;

    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("office.bsimrun");
    let mut clock = Simulation::start(building("templates/office"));
    let network = addresses(&clock);
    let control = clock.control();
    control.set_mode(Mode::Batch);
    let out = OpenOptions::new().write(true).create_new(true).open(&path);
    let mut writer = RunWriter::new(out.expect("a file"), every(10.0));
    let end = steps_in(24 * HOUR);
    let mut next = 0;
    while next <= end {
        clock.run_until(next);
        let sample = writer.record(control.status().now, clock.simulated(), &network);
        sample.expect("it should be written");
        next = writer.next_after(next);
    }
    writer.finish().expect("it should be completed");

    let size = fs::metadata(&path).expect("the file").len();
    println!(
        "24 hours of the office, a sample every 10 s: {:.1} MB",
        size as f64 / 1e6
    );
    assert!(size < LIMIT, "{size} bytes");
    let run = RunFile::open(&path).expect("a recording");
    assert_eq!(run.last(), 86_400.0);
    let samples = run.parts().enumerate().map(|(part, _)| {
        let samples = run.read(part).expect("it can be read");
        samples.expect("a part").len()
    });
    assert_eq!(samples.sum::<usize>(), 8641);
}

#[test]
fn every_sample_has_the_people_in_every_room() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("one room.bsimrun");
    let mut clock = Simulation::start(building("buildings/one-room"));
    let network = addresses(&clock);
    clock.control().set_mode(Mode::Batch);
    let file = File::create_new(&path).expect("a file");
    let mut writer = RunWriter::new(file, every(10.0));
    // The room has no hours of use, so whoever is sent there is there at once.
    for (sample, people) in [0.0, 3.0, 3.0, 1.0].into_iter().enumerate() {
        change(
            &clock,
            Command::ChangePhysically {
                point: "room-1/people".parse().expect("a point"),
                value: Value::Number(people),
            },
        );
        clock.run_until(sample as u64 * 20 + 1);
        let now = clock.control().status().now;
        let written = writer.record(now, clock.simulated(), &network);
        written.expect("it should be written");
    }
    writer.finish().expect("it should be completed");

    let run = RunFile::open(&path).expect("it can be opened");
    let samples = run.read(0).expect("it can be read").expect("a part");
    let told = samples
        .iter()
        .map(|it| parse(it)["people_in_rooms"].clone());
    let told: Vec<_> = told.collect();
    let expected = [0.0, 3.0, 3.0, 1.0].map(|people| json!({ "room-1": people }));
    assert_eq!(told, expected);
}
