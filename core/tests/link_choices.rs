//! What a person can choose for a program while the building runs, and what they see of it.

mod own_heater;

use bsim_core::clock::Mode;
use bsim_core::model::values::Value as PointValue;
use bsim_core::points::Values;
use serde_json::{Value, json};

use own_heater::{App, Core, Folders, HEATER, Played, wait_for};

fn command(name: &str) -> Value {
    json!({ "type": name, "equipment": "heater-1" })
}

fn timing(timing: &str) -> Value {
    json!({ "type": "set-program-timing", "equipment": "heater-1", "timing": timing })
}

fn port(program: &Value) -> u16 {
    let port = program["port"].as_u64().expect("a port");
    port.try_into().expect("a port")
}

/// Takes the place of the program that the simulator starts, as a debugger does.
fn connect(app: &mut App) -> Played {
    let awaited = app.wait_for_state("waiting-to-connect");
    assert_eq!(awaited["is_yours"], true, "{awaited}");
    let mut program = Played::connect(port(&awaited));
    assert_eq!(program.hear().expect("a message")["type"], "hello");
    program.say(&json!({ "type": "ready", "version": 1 }));
    program
}

#[test]
fn a_person_can_take_the_place_of_the_program_and_give_it_back() {
    let folders = Folders::with_program(&[]);
    let core = Core::start_in(&folders, Mode::Batch);
    let mut app = App::connect(core.api);
    let started = app.wait_for_state("in-step");
    assert_eq!(started["is_yours"], false);
    let file = started["file"].as_str().expect("a file");
    assert!(file.starts_with("controller"), "{file}");
    let folder = started["folder"].as_str().expect("a folder");
    assert!(folder.ends_with("own-heater"), "{folder}");

    assert_eq!(app.ask(&command("wait-for-program")), Ok(()));
    app.wait_for_state("waiting-to-connect");
    // It stands still, as for one that has never been there.
    wait_for("the building to stand still", || core.is_held());
    let step = core.step();
    let mut program = connect(&mut app);
    program.hear_step();
    assert_eq!(core.step(), step.next_multiple_of(own_heater::ROUND));
    program.ask_heater(12.0);
    program.hear_step();
    let is_12 = |it: Values| it.commanded == Some(PointValue::Number(12.0));
    wait_for("its answer", || is_12(core.values(HEATER)));
    // It is there already.
    assert_eq!(app.ask(&command("wait-for-program")), Ok(()));
    program.ask_heater(13.0);
    program.hear_step();

    // When it ends, the building goes on, and the next one can come or be waited for.
    drop(program);
    app.wait_for_state("gone");
    core.assert_runs_on();
    assert_eq!(app.ask(&command("wait-for-program")), Ok(()));
    let mut program = connect(&mut app);
    program.hear_step();

    // The simulator starts it again, and tells this one to stop.
    let start = std::thread::spawn(move || {
        assert_eq!(app.ask(&command("start-program")), Ok(()));
        let again = app.wait_for_state("in-step");
        assert_eq!(again["is_yours"], false);
        app
    });
    assert_eq!(program.hear().expect("a message")["type"], "stop");
    program.say(&json!({ "type": "done" }));
    let mut app = start.join().expect("it should start");
    core.assert_runs_on();

    // Also before it runs, and after it was stopped.
    assert_eq!(app.ask(&command("stop-program")), Ok(()));
    app.wait_for_state("gone");
    assert_eq!(app.ask(&command("wait-for-program")), Ok(()));
    app.wait_for_state("waiting-to-connect");
    assert_eq!(app.ask(&command("stop-program")), Ok(()));
    assert_eq!(app.wait_for_state("gone")["ended"], "you stopped it");
    core.assert_runs_on();
}

#[test]
fn a_program_that_nobody_has_allowed_can_be_started_by_a_person() {
    let folders = Folders::with_program(&[]);
    let core = Core::start_with_permissions(&folders, Mode::Batch);
    let mut app = App::connect(core.api);
    app.wait_for_state("needs-permission");
    assert_eq!(app.ask(&command("wait-for-program")), Ok(()));
    connect(&mut app).hear_step();
}

#[test]
fn the_timing_can_change_at_a_breakpoint() {
    let core = Core::start(Mode::Live);
    let mut app = App::connect(core.api);
    let mut program = core.program();
    program.hear_step();
    app.wait_for_state("waiting-for-answer");
    assert!(core.is_held());

    // The building goes on at once, and a late answer is still one.
    assert_eq!(app.ask(&timing("free-running")), Ok(()));
    let free = app.wait_for_state("free-running");
    assert_eq!(free["timing"], "free-running");
    core.assert_runs_on_live();
    program.ask_heater(20.0);
    for _ in 0..3 {
        program.hear_step();
    }
    assert!(!core.is_held());

    // In step again, it is told nothing more until it has answered all three.
    assert_eq!(app.ask(&timing("in-step")), Ok(()));
    app.wait_for_state("waiting-for-answer");
    assert!(core.is_held());
    // One round may have begun just before.
    let step = core.step();
    let mut answered = 0;
    while core.values(HEATER).commanded != Some(PointValue::Number(33.0)) {
        program.ask_heater(33.0);
        answered += 1;
        assert!(answered <= 5, "it was asked too much");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    app.wait_for_state("in-step");
    program.hear_step();
    assert!(core.step() >= step);
    let wrong = json!({ "type": "set-program-timing", "equipment": "ahu-1", "timing": "in-step" });
    assert_eq!(app.ask(&wrong), Err("ahu-1 has no program".to_owned()));
}

#[test]
fn the_app_sees_what_is_said_both_ways() {
    let core = Core::start(Mode::Paused);
    let mut app = App::connect(core.api);
    let mut program = core.program();
    program.hear_step();
    program.say_line("{\"type\":\"commands\",\"actuators\":{\"heater\":7}}");
    // Everything that is kept, for a client that has just come.
    let seen = || App::connect(core.api).program_where(|it| it["message_count"] == 4);
    let messages = seen()["new_messages"].take();
    let messages = messages.as_array().expect("messages");
    let from: Vec<_> = messages.iter().map(|it| it["from"].clone()).collect();
    assert_eq!(from, ["simulator", "program", "simulator", "program"]);
    let text = |index: usize| messages[index]["text"].as_str().expect("a text");
    assert!(text(0).starts_with("{\"type\":\"hello\""), "{}", text(0));
    assert_eq!(
        text(3),
        "{\"type\":\"commands\",\"actuators\":{\"heater\":7}}"
    );

    // Each is told once.
    app.program_where(|it| it["message_count"] == 4);
    let quiet = app.program_where(|_| true);
    assert_eq!(quiet.get("new_messages"), None, "{quiet}");

    // Thousands are only counted.
    core.control.set_mode(Mode::Batch);
    for _ in 0..500 {
        program.hear_step();
        program.ask_heater(1.0);
    }
    let many = App::connect(core.api).program_where(|it| it["message_count"].as_u64() > Some(1000));
    assert_eq!(many["new_messages"].as_array().map(Vec::len), Some(20));
}
