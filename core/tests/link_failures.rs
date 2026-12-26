//! Programs on the equipment link that run freely, fail, or that nobody has allowed.

mod own_heater;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::process::{Command as Program, Stdio};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Mode, Speed, steps_in};
use bsim_core::link::{FOLDER_VARIABLE, not_allowed};
use bsim_core::model::Building;
use bsim_core::model::values::Value as PointValue;
use bsim_core::simulation::Command;
use serde_json::{Value, json};
use tokio_modbus::client::sync::{Reader, tcp};

use own_heater::{
    App, Core, Folders, HEATER, KEY, MINUTE, Played, ROUND, point, real_time, record, wait_for,
};

const NOT_ALLOWED: &str = "nobody has allowed this program to start yet";

fn start_program() -> Value {
    json!({ "type": "start-program", "equipment": "heater-1" })
}

fn stop_program() -> Value {
    json!({ "type": "stop-program", "equipment": "heater-1" })
}

/// Changes how the program and the building go together.
fn timed(timing: &str, limit_s: Option<f64>) -> Folders {
    Folders::with(|equipment| {
        let program = &mut equipment["controller"]["program"];
        program["timing"] = json!(timing);
        if let Some(limit_s) = limit_s {
            program["time_limit_s"] = json!(limit_s);
        }
    })
}

fn position(core: &Core) -> f64 {
    match core.values(HEATER).true_value {
        Some(PointValue::Number(position)) => position,
        other => panic!("not a position: {other:?}"),
    }
}

fn answers(address: SocketAddr) -> bool {
    let time = Some(Duration::from_secs(10));
    let client = tcp::connect_with_timeout(address, time);
    let mut client = client.expect("someone listens there");
    let begun = real_time();
    let answers = client.read_input_registers(0, 1).is_ok_and(|it| it.is_ok());
    // A BMS that the building waits for must not wait for the silent device.
    assert!(begun.elapsed() < Duration::from_secs(5), "it took too long");
    answers
}

fn address(core: &Core, device: &str) -> SocketAddr {
    let mut addresses = core.addresses.iter();
    let address = addresses.find(|it| it.0.as_str() == device);
    address.expect("a device with an address").1
}

// A program that ends.

/// What happens in the building when the program answers with full heat, and then ends
/// (or asks for no heat, which is what the safe position gives).
fn run_with_end(ends: bool) -> String {
    const STEPS: u64 = 200;
    let folders = Folders::new();
    record(&folders, Mode::Batch, 10 * MINUTE, |_, port| {
        let mut program = Played::connect(port);
        program.hear();
        program.say(&json!({ "type": "ready", "version": 1 }));
        for _ in 0..STEPS {
            program.hear_step();
            program.ask_heater(100.0);
        }
        program.hear_step();
        if ends {
            return;
        }
        loop {
            program.ask_heater(0.0);
            let message = program.hear().expect("a message");
            if message["type"] == "stop" {
                program.say(&json!({ "type": "done" }));
                return;
            }
        }
    })
}

#[test]
fn the_heater_goes_to_its_safe_position_and_nothing_else_jumps() {
    let (ended, asked_for_nothing) = (run_with_end(true), run_with_end(false));
    let rows = |data: &str| -> Vec<Vec<String>> {
        let rows = data.lines();
        let rows = rows.map(|it| it.split(',').map(str::to_owned).collect());
        rows.collect()
    };
    let (ended, asked_for_nothing) = (rows(&ended), rows(&asked_for_nothing));
    let names = &ended[0];
    let column = |name: &str| {
        let mut names = names.iter();
        let column = names.position(|it| it.contains(name));
        column.unwrap_or_else(|| panic!("no {name} in {names:?}"))
    };
    let commanded = column("heater-1/heater:commanded");
    let position = column("heater-1/heater:true");
    assert!(names.len() > 30 && ended.len() == asked_for_nothing.len());

    // The whole building, for the whole time: just as if the heater had been turned off.
    // Only what was last asked for is still there to see.
    for (row, (ended, turned_off)) in ended.iter().zip(&asked_for_nothing).enumerate() {
        for (column, name) in names.iter().enumerate() {
            if column != commanded {
                assert_eq!(ended[column], turned_off[column], "{name} in row {row}");
            }
        }
    }

    // It moves as fast as its motor can, and not at once.
    let positions = ended[1..].iter().map(|it| it[position].parse::<f64>());
    let positions: Vec<_> = positions.map(|it| it.expect("a number")).collect();
    assert!(positions.contains(&100.0), "it never heated");
    assert_eq!(positions.last(), Some(&0.0));
    let steps = positions.windows(2).map(|it| (it[1] - it[0]).abs());
    let largest = steps.fold(0.0, f64::max);
    // 100% in 60 s, in steps of 0.5 s.
    assert!(largest < 0.84, "{largest}");
}

#[test]
fn an_actuator_that_stays_where_it_is_does_so_when_the_program_ends() {
    let folders = Folders::with(|equipment| {
        equipment["actuators"][0]["by"]["motor"]["safe_position"] = json!("stay");
    });
    let core = Core::start_in(&folders, Mode::Batch);
    let mut program = core.program();
    for _ in 0..200 {
        program.hear_step();
        program.ask_heater(35.0);
    }
    program.hear_step();
    drop(program);
    App::connect(core.api).wait_for_state("gone");
    core.assert_runs_on();
    assert!((position(&core) - 35.0).abs() < 1e-9, "{}", position(&core));
}

#[test]
fn a_dead_controller_is_silent_on_the_network_and_works_when_it_starts_again() {
    // It fails early, so that the test need not wait for it.
    let folders = Folders::with_program(&["--print", "here I am", "--crash", "5"]);
    let core = Core::start_in(&folders, Mode::Live);
    let mut app = App::connect(core.api);
    let (heater, unit) = (address(&core, "heater-1"), address(&core, "ahu-1"));
    app.wait_for_state("in-step");
    assert!(answers(heater) && answers(unit));

    let gone = app.wait_for_state("gone");
    let ended = gone["ended"].as_str().expect("a reason");
    assert!(
        ended.contains("ended") || ended.contains("closed"),
        "{ended}"
    );
    let ended = app.program_where(|it| it["ended"].as_str().is_some_and(|it| it.contains("101")));
    assert_eq!(ended["state"], "gone");
    assert!(!answers(heater), "nothing can answer for a dead controller");
    assert!(answers(unit), "all others carry on");
    core.assert_runs_on_live();

    // Not even a mistake is answered, and a write is refused.
    let mut client = tcp::connect(heater).expect("someone listens there");
    assert!(client.read_input_registers(500, 1).is_err());
    // The app says so too.
    assert_eq!(app.silent(), json!(["heater-1"]));
    let program = App::connect(core.api).program_where(|it| it["state"] == "gone");
    let output = program["new_output"].as_array().expect("lines");
    assert_eq!(output[0], "here I am");
    let last = output.last().and_then(Value::as_str).unwrap_or_default();
    let all = Value::from(output.clone()).to_string();
    assert!(
        all.contains("it crashes, as it was asked to"),
        "{all} {last}"
    );

    assert_eq!(app.ask(&start_program()), Ok(()));
    let again = app.wait_for_state("in-step");
    assert_eq!(again.get("ended"), None);
    assert!(answers(heater));
    assert_eq!(app.silent(), json!([]));

    // It can be stopped too, and a wrong name is refused.
    assert_eq!(app.ask(&stop_program()), Ok(()));
    let stopped = app.wait_for_state("gone");
    assert_eq!(stopped["ended"], "you stopped it");
    assert!(!answers(heater));
    let wrong = json!({ "type": "start-program", "equipment": "ahu-1" });
    assert_eq!(app.ask(&wrong), Err("ahu-1 has no program".to_owned()));
}

#[test]
fn a_program_that_you_start_yourself_can_come_back_but_not_be_started() {
    let core = Core::start(Mode::Batch);
    let mut app = App::connect(core.api);
    let mut program = core.program();
    program.hear_step();
    let refused = app.ask(&start_program());
    assert!(refused.is_err_and(|it| it.contains("yourself")));
    program.ask_heater(100.0);
    for _ in 0..100 {
        program.hear_step();
        program.ask_heater(100.0);
    }
    program.hear_step();
    drop(program);
    // In Hand too: nothing is left that could carry it out.
    core.change(Command::SetHand {
        point: point(HEATER),
        value: PointValue::Number(80.0),
    });
    wait_for("the safe position", || position(&core) == 0.0);

    let mut program = core.program();
    program.hear_step();
    program.ask_heater(20.0);
    for _ in 0..200 {
        program.hear_step();
        program.ask_heater(20.0);
    }
    assert_eq!(position(&core), 80.0, "Hand is carried out again");
}

// A program that is late.

#[test]
fn with_a_time_limit_the_building_goes_on_without_a_program_that_hangs() {
    let core = Core::start_in(&timed("in-step", Some(1.0)), Mode::Batch);
    let mut app = App::connect(core.api);
    let mut program = core.program();
    for _ in 0..100 {
        program.hear_step();
        program.ask_heater(50.0);
    }
    let asked_at = program.hear_step();
    let late = app.wait_for_state("not-answering");
    assert_eq!(late["ended"], "it did not answer within 1 s");
    assert!(!answers(address(&core, "heater-1")));
    wait_for("the safe position", || position(&core) == 0.0);
    assert!(!core.is_held());

    // The late answer is not used, but it shows that the program is back.
    program.ask_heater(90.0);
    // From 50% to 0 takes 30 s, and the building did not wait for that.
    assert!(program.hear_step() >= asked_at + 30_000);
    let back = app.wait_for_state("in-step");
    assert_eq!(back.get("ended"), None);
    assert_eq!(
        core.values(HEATER).commanded,
        Some(PointValue::Number(50.0))
    );
    program.ask_heater(10.0);
    program.hear_step();
    assert_eq!(
        core.values(HEATER).commanded,
        Some(PointValue::Number(10.0))
    );
}

#[test]
fn a_time_limit_must_make_sense() {
    for limit in [0.0, -1.0, 4000.0] {
        let problems = timed("in-step", Some(limit)).load().expect_err("a mistake");
        assert_eq!(problems[0].field, "controller.program.time_limit_s");
    }
}

// Free running.

#[test]
fn a_program_that_runs_freely_is_never_waited_for_and_its_newest_answer_counts() {
    let folders = timed("free-running", Some(20.0));
    let fast = Mode::Fast(Speed::new(10.0).expect("a speed"));
    let core = Core::start_in(&folders, fast);
    let mut app = App::connect(core.api);
    // Also not until it is there.
    wait_for("the building to run", || core.step() > 20);
    assert_eq!(
        app.wait_for_state("waiting-to-connect")["timing"],
        "free-running"
    );

    let mut program = core.program();
    let mut times = vec![program.hear_step()];
    app.wait_for_state("free-running");
    // It answers nothing for a while, and is told the values all the same.
    for _ in 0..10 {
        assert!(!core.is_held());
        times.push(program.hear_step());
    }
    // Each round once, at 1 s from each other, but not at exact times.
    let time = times[10] - times[0];
    assert!((9_000..=20_000).contains(&time), "{times:?}");
    assert!(times.windows(2).all(|it| it[1] > it[0]), "{times:?}");
    assert_eq!(core.values(HEATER).commanded, Some(PointValue::Number(0.0)));
    for answer in 1..=11 {
        program.ask_heater(f64::from(answer));
    }
    wait_for("the newest answer", || {
        core.values(HEATER).commanded == Some(PointValue::Number(11.0))
    });
    // The building did not wait for any of that.
    assert!(core.step() >= 10 * ROUND);
}

#[test]
fn a_program_that_runs_freely_and_stops_answering_is_dead_until_it_answers() {
    let fast = Mode::Fast(Speed::new(10.0).expect("a speed"));
    let core = Core::start_in(&timed("free-running", Some(2.0)), fast);
    let mut app = App::connect(core.api);
    let mut program = core.program();
    for _ in 0..20 {
        program.hear_step();
        program.ask_heater(100.0);
    }
    app.wait_for_state("free-running");
    let heater = address(&core, "heater-1");
    assert!(answers(heater));

    program.hear_step();
    let late = app.wait_for_state("not-answering");
    assert_eq!(late["ended"], "it did not answer within 2 s");
    assert!(!answers(heater));
    core.assert_runs_on_live();
    let before = position(&core);
    assert!(before > 0.0);
    wait_for("it to move back", || position(&core) < before);

    // It takes up its work with the answers that are still wanted.
    let mut is_back = false;
    let begun = real_time();
    while !is_back {
        assert!(begun.elapsed() < Duration::from_secs(20), "never came back");
        program.ask_heater(100.0);
        program.hear_step();
        is_back = answers(heater);
    }
    app.wait_for_state("free-running");
}

// Permission.

/// What a person sees in the question.
fn question(app: &mut App) -> Value {
    let program = app.wait_for_state("needs-permission");
    program["launch"].clone()
}

fn count_files(folders: &Folders) -> usize {
    let count = |folder| fs::read_dir(folder).expect("a folder").count();
    count(folders.equipment()) + count(folders.data()) + count(folders.building())
}

#[test]
fn no_program_starts_without_permission_and_it_is_remembered() {
    let folders = Folders::with_program(&["--log", "log"]);
    let files = count_files(&folders);
    let core = Core::start_with_permissions(&folders, Mode::Batch);
    let mut app = App::connect(core.api);
    let launch = question(&mut app);
    let path = launch["path"].as_str().expect("a path");
    let started = folders.equipment().join("controller");
    assert!(
        path.starts_with(&started.display().to_string()),
        "{path} is not the program"
    );
    assert_eq!(launch["arguments"], json!(["--log", "log"]));
    assert_eq!(launch["has_changed"], false);

    // Nothing that a client of the local API can say starts it.
    let fingerprint = launch["fingerprint"].as_str().expect("a fingerprint");
    assert_eq!(app.ask(&start_program()), Err(NOT_ALLOWED.to_owned()));
    let allow = json!({
        "type": "allow-program", "equipment": "heater-1", "fingerprint": fingerprint,
    });
    let refused = app.ask(&allow).expect_err("there is no such command");
    assert!(refused.contains("unknown variant"), "{refused}");
    // Nor does a permission for another program.
    let heater = own_heater::id("heater-1");
    core.allower.allow(&heater, "0000");
    thread::sleep(Duration::from_millis(300));
    assert_eq!(core.step(), 0, "the building waits for the person");
    assert!(core.is_held());
    question(&mut app);
    assert_eq!(count_files(&folders), files, "it was started");

    core.allower.allow(&heater, fingerprint);
    app.wait_for_state("in-step");
    wait_for("a few rounds", || core.step() > 100);
    drop(core);
    assert!(folders.log().len() > 10);
    // Kept with the user, and not with what may come from someone else.
    assert_eq!(count_files(&folders), files + 1, "only the log is new");
    let stored = folders.user().join("allowed-programs.json");
    assert!(
        own_heater::read_json(&stored)
            .to_string()
            .contains(fingerprint)
    );

    let core = Core::start_with_permissions(&folders, Mode::Batch);
    wait_for("a start without a question", || core.step() > 100);
}

#[test]
fn a_changed_command_or_file_asks_again() {
    let folders = Folders::with_program(&["--log", "log"]);
    let write = |name: &str, text: &str| {
        fs::write(folders.equipment().join(name), text).expect("a file");
    };
    write("settings.txt", "one");
    let is_allowed = || {
        let building: Building = folders.load().expect("no mistakes");
        let programs = not_allowed(&building, &folders.permissions()).expect("a program");
        programs.is_empty()
    };
    assert!(!is_allowed());
    folders.allow();
    assert!(is_allowed());

    // What the program writes for itself is not a part of it.
    fs::write(folders.data().join("log"), "something").expect("a file");
    assert!(is_allowed());

    write("settings.txt", "two");
    assert!(!is_allowed(), "a file has changed");
    folders.allow();
    write("added.txt", "");
    assert!(!is_allowed(), "a file was added");
    folders.allow();
    fs::remove_file(folders.equipment().join("added.txt")).expect("it is there");
    assert!(!is_allowed(), "a file was removed");
    folders.allow();

    let name = format!("controller{}", std::env::consts::EXE_SUFFIX);
    let program = folders.equipment().join(name);
    let mut content = fs::read(&program).expect("a program");
    content.push(0);
    fs::write(&program, content).expect("a file");
    assert!(!is_allowed(), "the program has changed");
    folders.allow();
    assert!(is_allowed());

    let description = folders.equipment().join("equipment.json");
    let mut equipment = own_heater::read_json(&description);
    equipment["controller"]["program"]["command"] = json!(["controller", "--log", "other"]);
    fs::write(&description, equipment.to_string()).expect("a file");
    assert!(!is_allowed(), "the command has changed");

    let core = Core::start_with_permissions(&folders, Mode::Batch);
    let launch = question(&mut App::connect(core.api));
    assert_eq!(
        launch["has_changed"], true,
        "a person is told that it changed"
    );
}

#[test]
fn a_program_that_changes_while_the_building_runs_is_not_started_again() {
    let folders = Folders::with_program(&["--crash", "3"]);
    let core = Core::start_in(&folders, Mode::Batch);
    let mut app = App::connect(core.api);
    app.wait_for_state("gone");
    fs::write(folders.equipment().join("new.txt"), "new").expect("a file");
    assert_eq!(app.ask(&start_program()), Err(NOT_ALLOWED.to_owned()));
    let launch = question(&mut app);
    assert_eq!(launch["has_changed"], true);
    core.assert_runs_on();

    // No is an answer too. The building does not ask again by itself.
    assert_eq!(app.ask(&stop_program()), Ok(()));
    let gone = app.wait_for_state("gone");
    assert_eq!(gone["ended"], "you did not allow it to start");
}

#[test]
fn the_building_runs_without_a_program_that_you_do_not_allow() {
    let folders = Folders::with_program(&[]);
    let core = Core::start_with_permissions(&folders, Mode::Batch);
    let mut app = App::connect(core.api);
    question(&mut app);
    assert_eq!(app.ask(&stop_program()), Ok(()));
    app.wait_for_state("gone");
    core.assert_runs_on();
    assert_eq!(position(&core), 0.0);
    assert!(!folders.user().exists(), "nothing was allowed");
}

// The program itself.

#[test]
fn run_starts_only_what_allow_has_allowed() {
    let folders = Folders::with_program(&["--log", "log"]);
    let bsim = |arguments: &[&str], answer: &str| {
        let mut program = Program::new(env!("CARGO_BIN_EXE_bsim-core"))
            .args(arguments)
            .arg(folders.building())
            .arg("--equipment")
            .arg(folders.equipment())
            .env(FOLDER_VARIABLE, folders.user())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("bsim-core should start");
        let mut stdin = program.stdin.take().expect("standard input");
        // It does not always read this.
        let _ = writeln!(stdin, "{answer}");
        drop(stdin);
        let output = program.wait_with_output().expect("an output");
        let text = [output.stdout, output.stderr].concat();
        let text = String::from_utf8(text).expect("text");
        (output.status.success(), text)
    };
    let out = folders.0.path().join("out.csv").display().to_string();
    let run = ["run", "--batch", "--days", "1", "--out", &out];

    let (is_good, text) = bsim(&run, "y");
    assert!(
        !is_good && text.contains("nobody has allowed the program of heater-1"),
        "{text}"
    );
    assert!(
        text.contains("bsim-core allow") && text.contains("controller"),
        "{text}"
    );
    let (is_good, text) = bsim(&["allow"], "");
    assert!(!is_good && text.contains("\"--log\""), "{text}");
    assert!(!bsim(&run, "").0);

    let (is_good, text) = bsim(&["allow"], "y");
    assert!(is_good && text.contains("allowed"), "{text}");
    let (is_good, text) = bsim(&run, "");
    assert!(is_good, "{text}");
    assert!(folders.log().len() as u64 > steps_in(24 * 60 * MINUTE) / ROUND);
}

#[test]
fn the_app_allows_a_program_over_standard_input() {
    let folders = Folders::with_program(&["--print", "here I am"]);
    let mut serve = Program::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("serve")
        .arg(folders.building())
        .arg("--equipment")
        .arg(folders.equipment())
        .args([
            "--modbus-port",
            "0",
            "--bacnet-port",
            "0",
            "--opcua-port",
            "0",
            "--link-port",
            "0",
        ])
        .env(FOLDER_VARIABLE, folders.user())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("bsim-core should start");
    let mut stdin = serve.stdin.take().expect("standard input");
    writeln!(stdin, "{KEY}").expect("the key should be taken");
    let mut stdout = BufReader::new(serve.stdout.take().expect("standard output"));
    let mut port = String::new();
    stdout.read_line(&mut port).expect("a line");
    let port = port.trim().parse().expect("a port");
    let mut app = App::connect(port);

    let launch = question(&mut app);
    // It does not end because of a line that it cannot understand.
    writeln!(stdin, "yes").expect("it listens");
    let allow = json!({
        "type": "allow-program", "equipment": "heater-1", "fingerprint": launch["fingerprint"],
    });
    writeln!(stdin, "{allow}").expect("it listens");
    app.wait_for_state("in-step");
    // The first state for a client has all that was printed.
    let program = App::connect(port).program_where(|it| it["state"] == "in-step");
    assert_eq!(program["new_output"], json!(["here I am"]));

    drop(stdin);
    assert!(serve.wait().expect("a status").success());
    folders.0.close().expect("nothing uses the folder any more");
}
