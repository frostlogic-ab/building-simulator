//! The equipment link: with programs that are played here, and with
//! `programs/own_heater.rs`, which runs as a program of its own.

mod own_heater;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::process::{Command as Program, Stdio};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Mode, STEP, Speed, steps_in};
use bsim_core::equipment::OwnEquipment;
use bsim_core::link::{Links, TIME_TO_END};
use bsim_core::model::commands::Edit;
use bsim_core::model::connection::End;
use bsim_core::model::values::Value as PointValue;
use bsim_core::points::Sender;
use bsim_core::simulation::{Command, Request};
use serde_json::{Value, json};
use tokio_modbus::client::sync::{Context, Reader, Writer, tcp};

use own_heater::{
    App, Core, Folders, HEATER, KEY, MINUTE, PATIENCE, Played, ROOM, ROUND, id, point, read_json,
    real_time, record, wait_for,
};

// Starting and ending.

#[test]
fn the_building_waits_for_a_program_that_is_started_by_hand() {
    let mut core = Core::start(Mode::Batch);
    let mut app = App::connect(core.api);
    let waiting = app.wait_for_state("waiting-to-connect");
    assert_eq!(waiting["equipment"], "heater-1");
    assert_eq!(waiting["port"], core.port);
    thread::sleep(Duration::from_millis(100));
    assert!(core.is_held() && core.step() == 0);

    let mut program = Played::connect(core.port);
    let hello = json!({
        "type": "hello",
        "version": 1,
        "equipment": "heater-1",
        "step_s": 1.0,
        "sensors": [
            { "id": "power", "unit": "kW", "min": 0.0, "max": 10.0 },
            { "id": "room-temperature", "unit": "°C", "min": 0.0, "max": 50.0 },
        ],
        "actuators": [{ "id": "heater", "unit": "%", "min": 0.0, "max": 100.0 }],
    });
    assert_eq!(program.hear(), Some(hello));
    program.say(&json!({ "type": "ready", "version": 1 }));
    for round in 0..100 {
        assert_eq!(program.hear_step(), core.time_ms(round * ROUND));
        assert!(core.is_held() && core.step() == round * ROUND);
        program.ask_heater(0.0);
    }
    app.wait_for_state("in-step");

    // A program at a breakpoint.
    program.hear_step();
    app.wait_for_state("waiting-for-answer");
    program.ask_heater(0.0);
    program.hear_step();
    app.wait_for_state("in-step");

    let ending = thread::spawn(move || {
        assert_eq!(program.hear(), Some(json!({ "type": "stop" })));
        program.say(&json!({ "type": "done" }));
        assert_eq!(program.hear(), None);
    });
    core.end();
    ending.join().expect("the program was told to stop");
}

#[test]
fn only_this_computer_can_reach_the_link() {
    let core = Core::start(Mode::Paused);
    // Another address of this computer, which a server for everyone would have.
    let other = (Ipv4Addr::new(127, 0, 0, 2), core.port).into();
    assert!(TcpStream::connect_timeout(&other, Duration::from_secs(1)).is_err());
    core.program();
}

#[test]
fn the_simulator_starts_the_program_in_the_equipment_folder_and_ends_it() {
    let folders = Folders::with_program(&["--log", "log"]);
    let mut core = Core::start_in(&folders, Mode::Batch);
    let end = steps_in(10 * MINUTE);
    wait_for("ten minutes", || core.step() >= end);
    core.end();
    let log = folders.log();
    assert_eq!(log[0]["type"], "hello");
    assert_eq!(log[1]["time_ms"], core.start_ms);
    assert_eq!(log.last(), Some(&json!({ "type": "stop" })));
    // A program that runs cannot be removed on Windows.
    folders.0.close().expect("nothing uses the folder any more");
}

#[test]
fn a_program_that_does_not_stop_is_ended() {
    let folders = Folders::with_program(&["--pause", "3", "60"]);
    let mut core = Core::start_in(&folders, Mode::Batch);
    App::connect(core.api).wait_for_state("waiting-for-answer");
    let begun = real_time();
    core.end();
    let time = begun.elapsed();
    assert!(time < 2 * TIME_TO_END + Duration::from_secs(5), "{time:?}");
    folders.0.close().expect("nothing uses the folder any more");
}

#[test]
fn a_program_that_is_not_there_is_named() {
    let folders = Folders::with(|equipment| {
        equipment["controller"]["program"]["command"] = json!(["no-such-program"]);
    });
    let clock = folders.start();
    let links = Links::start(
        clock.simulated(),
        clock.control(),
        0,
        &folders.permissions(),
    );
    let error = links.err().expect("it cannot start").to_string();
    let expected = "cannot start \"no-such-program\", the program of heater-1: ";
    assert!(error.starts_with(expected), "{error}");
}

#[test]
fn when_a_program_leaves_the_building_goes_on_and_another_can_come() {
    let core = Core::start(Mode::Batch);
    let mut app = App::connect(core.api);
    let mut first = core.program();
    first.hear_step();
    first.ask_heater(30.0);
    first.hear_step();
    drop(first);
    app.wait_for_state("gone");
    core.assert_runs_on();
    assert_eq!(core.control.status().held_by, [""; 0]);
    assert_eq!(
        core.values(HEATER).commanded,
        Some(PointValue::Number(30.0))
    );

    let mut second = core.program();
    let time = second.hear_step();
    assert!(core.is_held());
    assert_eq!(time, core.time_ms(core.step()));
    assert_eq!(
        core.step() % ROUND,
        0,
        "rounds are always at the same times"
    );
    app.wait_for_state("in-step");
}

#[test]
fn a_program_starts_anew_when_its_equipment_comes_back() {
    let core = Core::start(Mode::Batch);
    let mut program = core.program();
    let last = program.hear_step();
    core.change(Command::Edit(Edit::Remove {
        equipment: id("heater-1"),
    }));
    // Its answer comes too late.
    program.ask_heater(80.0);
    core.assert_runs_on();
    core.change(Command::Undo);
    assert_eq!(program.hear(), Some(json!({ "type": "reset" })));
    program.say(&json!({ "type": "done" }));
    assert!(program.hear_step() > last);
    assert_eq!(core.values(HEATER).commanded, Some(PointValue::Number(0.0)));
    App::connect(core.api).wait_for_state("in-step");
}

/// It has a place for a cable from the supply of `one-room`, and says what it needs.
#[test]
fn without_power_nobody_does_what_a_program_asks_and_after_that_it_starts_anew() {
    let folders = Folders::with(|equipment| {
        equipment["power"] = json!({
            "from": "power",
            "phases": "one",
            "standby_w": 5,
            "power_factor": 1,
            "start_time_s": 5,
        });
    });
    let core = Core::start_in(&folders, Mode::Batch);
    let mut program = core.program();
    let position = || core.values(HEATER).true_value;
    for _ in 0..20 {
        program.hear_step();
        program.ask_heater(100.0);
    }
    program.hear_step();
    assert_eq!(position(), Some(PointValue::Number(0.0)));

    let supply = End {
        id: id("electricity-supply-1"),
        port: id("out"),
    };
    core.change(Command::Edit(Edit::ConnectTo {
        equipment: id("heater-1"),
        ends: [(id("power"), supply)].into(),
    }));
    let connected = core.step();
    loop {
        program.ask_heater(100.0);
        let message = program.hear().expect("a message");
        if message["type"] == "reset" {
            break;
        }
        assert_eq!(position(), Some(PointValue::Number(0.0)));
    }
    let started = Duration::from_secs(5);
    assert!((0..=ROUND + 1).contains(&(core.step() - connected - steps_in(started))));
    program.say(&json!({ "type": "done" }));
    for _ in 0..200 {
        program.hear_step();
        program.ask_heater(100.0);
    }
    program.hear_step();
    assert_eq!(position(), Some(PointValue::Number(100.0)));
}

// In step.

#[test]
fn time_stands_still_while_the_program_pauses_for_10_seconds() {
    const PAUSE: Duration = Duration::from_secs(10);
    const PAUSED_AT: u64 = 20;
    let time = 2 * MINUTE;
    let fast = Mode::Fast(Speed::new(60.0).expect("a speed"));

    let paused = Folders::with_program(&["--log", "log", "--pause", "20", "10"]);
    let with_pause = record(&paused, fast, time, |control, _| {
        let step = PAUSED_AT * ROUND;
        wait_for("the pause", || control.status().now.step() == step);
        let begun = real_time();
        while control.status().now.step() == step {
            assert!(begun.elapsed() < PATIENCE, "it never went on");
            thread::sleep(Duration::from_millis(1));
        }
        let stood_still = begun.elapsed();
        assert!(stood_still >= PAUSE.mul_f64(0.99), "{stood_still:?}");
        assert!(
            stood_still < PAUSE + Duration::from_secs(5),
            "{stood_still:?}"
        );
    });

    // The program was told every round, also right after the pause.
    let log = paused.log();
    let steps = log.iter().filter(|it| it["type"] == "step");
    let times: Vec<_> = steps
        .map(|it| it["time_ms"].as_i64().expect("a time"))
        .collect();
    assert!(times.len() as u64 >= time.as_secs(), "{}", times.len());
    assert!(
        times.windows(2).all(|it| it[1] == it[0] + 1_000),
        "{times:?}"
    );

    // Nothing in the building noticed.
    let without = Folders::with_program(&[]);
    assert!(record(&without, Mode::Batch, time, |_, _| {}) == with_pause);
}

#[test]
fn two_runs_with_the_same_program_give_identical_data() {
    let run = || {
        let folders = Folders::with_program(&["--log", "log"]);
        let data = record(&folders, Mode::Batch, 60 * MINUTE, |_, _| {});
        (data, folders.log())
    };
    let (first, second) = (run(), run());
    assert!(first == second, "the runs differ");

    // The program really did something, with all of its own numbers.
    let steps = first.1.iter().filter(|it| it["type"] == "step");
    let positions = steps.map(|it| it["positions"]["heater"].as_f64().expect("a position"));
    let mut positions: Vec<_> = positions.map(|it| it as i64).collect();
    positions.sort_unstable();
    positions.dedup();
    assert!(positions.len() > 20, "{positions:?}");
}

#[test]
fn the_program_gets_only_measured_values_and_its_actuator_takes_its_travel_time() {
    const ROUNDS: u64 = 90;
    let core = Core::start(Mode::Batch);
    let mut program = core.program();
    let number = |value: Option<PointValue>| match value {
        Some(PointValue::Number(number)) => number,
        other => panic!("not a number: {other:?}"),
    };
    let mut different = BTreeMap::from([(ROOM, 0), ("heater-1/power", 0), (HEATER, 0)]);
    for round in 0..ROUNDS {
        let message = program.hear().expect("a message");
        let values = different.keys().map(|it| (*it, core.values(it)));
        let values: BTreeMap<_, _> = values.collect();
        // Every field of the message, so nothing else can be in it.
        let expected = json!({
            "type": "step",
            "time_ms": core.time_ms(round * ROUND),
            "sensors": {
                "power": number(values["heater-1/power"].measured),
                "room-temperature": number(values[ROOM].measured),
            },
            "positions": { "heater": number(values[HEATER].measured) },
        });
        assert_eq!(message, expected);
        for (id, count) in &mut different {
            *count += u32::from(values[id].measured != values[id].true_value);
        }

        // 100% takes 60 s, however soon it is asked for.
        let position = number(values[HEATER].true_value);
        let seconds = (round * ROUND) as f64 * STEP.as_secs_f64();
        let on_its_way = (seconds / 60.0 * 100.0).min(100.0);
        assert!(
            (position - on_its_way).abs() < 1e-6,
            "{position} at {seconds} s"
        );
        program.ask_heater(100.0);
    }
    // The sensors are not exact, so the true values would have looked different.
    assert!(different.values().all(|it| *it > 20), "{different:?}");
}

// Setpoints and statuses.

/// Where they are over Modbus, each in its table.
const SETPOINT: u16 = 0;
const ON: u16 = 1;
const ALARM: u16 = 2;
const DEMAND: u16 = 3;

/// Gives the heater two setpoints and three statuses.
fn with_points(equipment: &mut Value) {
    let states = json!(["Off", "Auto", "Boost"]);
    let points = json!([
        { "setpoint": {
            "id": "setpoint",
            "kind": { "number": { "unit": "°C", "min": 5, "max": 30 } },
            "start": { "value": 21, "unit": "°C" },
        } },
        { "setpoint": { "id": "on", "kind": "switch", "start": { "value": true } } },
        { "status": { "id": "alarm", "kind": "switch" } },
        { "status": {
            "id": "demand",
            "kind": { "number": { "unit": "%", "min": 0, "max": 100 } },
        } },
        { "status": {
            "id": "mode",
            "kind": { "number": { "unit": "", "min": 1, "max": 3, "states": states } },
        } },
    ]);
    let all = equipment["points"].as_array_mut().expect("a list");
    all.extend(points.as_array().expect("a list").iter().cloned());
}

/// A client of the heater, as a BMS is.
fn modbus(core: &Core) -> Context {
    let mut addresses = core.addresses.iter();
    let heater = addresses.find(|it| it.0.as_str() == "heater-1");
    let address = heater.expect("the heater is on the network").1;
    let client = tcp::connect_with_timeout(address, Some(PATIENCE));
    let mut client = client.expect("a connection");
    client.set_timeout(Some(PATIENCE));
    client
}

fn write(client: &mut Context, address: u16, register: u16) {
    let written = client.write_single_register(address, register);
    assert_eq!(written.expect("an answer"), Ok(()));
}

fn read(client: &mut Context, address: u16) -> u16 {
    let read = client.read_input_registers(address, 1);
    read.expect("an answer").expect("a value")[0]
}

fn measured(core: &Core, status: &str) -> Option<PointValue> {
    core.values(&format!("heater-1/{status}")).measured
}

#[test]
fn a_program_is_told_of_its_setpoints_and_statuses() {
    let core = Core::start_in(&Folders::with(with_points), Mode::Batch);
    let mut program = Played::connect(core.port);
    let hello = program.hear().expect("a message");
    assert_eq!(hello["version"], 1);
    let states = json!(["Off", "Auto", "Boost"]);
    let points = json!([
        { "setpoint": {
            "id": "setpoint",
            "kind": { "number": { "unit": "°C", "min": 5.0, "max": 30.0 } },
        } },
        { "setpoint": { "id": "on", "kind": "switch" } },
        { "status": { "id": "alarm", "kind": "switch" } },
        { "status": {
            "id": "demand",
            "kind": { "number": { "unit": "%", "min": 0.0, "max": 100.0 } },
        } },
        { "status": {
            "id": "mode",
            "kind": { "number": { "unit": "", "min": 1.0, "max": 3.0, "states": states } },
        } },
    ]);
    assert_eq!(hello["points"], points);
}

#[test]
fn a_setpoint_written_over_modbus_is_in_the_next_step_as_it_was_at_the_end_of_the_last() {
    let core = Core::start_in(&Folders::with(with_points), Mode::Batch);
    // The clock stands still before the first step, and the program looks only after this.
    // The device is still silent on the network, so a person does it.
    for (id, value) in [
        ("heater-1/setpoint", PointValue::Number(25.0)),
        ("heater-1/on", PointValue::Switch(false)),
    ] {
        core.change(Command::Write {
            who: Sender::You,
            point: point(id),
            value,
        });
        assert_eq!(core.values(id).commanded, Some(value));
    }

    let mut program = core.program();
    let start = program.hear().expect("a message");
    let expected = json!({ "setpoint": 21.0, "on": true });
    assert_eq!(start["setpoints"], expected);
    let mut client = modbus(&core);
    program.ask_heater(0.0);
    let mut expected = json!({ "setpoint": 25.0, "on": false });
    for round in 1..20 {
        let message = program.hear().expect("a message");
        assert_eq!(message["time_ms"], core.time_ms(round * ROUND));
        assert_eq!(message["setpoints"], expected, "round {round}");
        // While the building waits for the answer.
        let setpoint = 200 + round as u16;
        write(&mut client, SETPOINT, setpoint);
        write(&mut client, ON, u16::from(round % 2 == 0));
        let setpoint = f64::from(setpoint) / 10.0;
        expected = json!({ "setpoint": setpoint, "on": round % 2 == 0 });
        program.ask_heater(0.0);
    }
}

#[test]
fn a_status_of_the_program_can_be_read_over_modbus() {
    let core = Core::start_in(&Folders::with(with_points), Mode::Batch);
    let mut client = modbus(&core);
    let mut program = core.program();
    program.hear_step();
    assert_eq!(
        (read(&mut client, ALARM), read(&mut client, DEMAND)),
        (0, 0)
    );

    let commands = json!({ "heater": 40 });
    let statuses = json!({ "alarm": true, "demand": 40.5, "mode": 2 });
    program.say(&json!({ "type": "commands", "actuators": commands, "statuses": statuses }));
    program.hear_step();
    assert_eq!(
        (read(&mut client, ALARM), read(&mut client, DEMAND)),
        (1, 405)
    );
    assert_eq!(measured(&core, "mode"), Some(PointValue::Number(2.0)));

    // What is left out stays as it was, the actuators too.
    program.say(&json!({ "type": "commands", "statuses": { "demand": 10 } }));
    program.hear_step();
    assert_eq!(
        (read(&mut client, ALARM), read(&mut client, DEMAND)),
        (1, 100)
    );
    let commanded = core.values(HEATER).commanded;
    assert_eq!(commanded, Some(PointValue::Number(40.0)));
    program.ask_heater(50.0);
    program.hear_step();
    assert_eq!(
        (read(&mut client, ALARM), read(&mut client, DEMAND)),
        (1, 100)
    );

    program.say(&json!({ "type": "commands", "statuses": { "alarm": false } }));
    program.hear_step();
    assert_eq!(read(&mut client, ALARM), 0);
}

#[test]
fn a_wrong_status_names_the_field_and_nothing_of_the_answer_is_used() {
    let core = Core::start_in(&Folders::with(with_points), Mode::Batch);
    let mut program = core.program();
    program.hear_step();
    let good = json!({ "alarm": true, "demand": 40, "mode": 2 });
    let good = json!({ "type": "commands", "actuators": { "heater": 40 }, "statuses": good });
    program.say(&good);
    for (statuses, field, message) in [
        (
            json!({ "alarm": false, "alert": true }),
            "statuses.alert",
            "there is no such status. Known: alarm, demand, mode",
        ),
        // The program cannot write what others ask of it.
        (
            json!({ "alarm": false, "setpoint": 22 }),
            "statuses.setpoint",
            "there is no such status. Known: alarm, demand, mode",
        ),
        (
            json!({ "alarm": 1 }),
            "statuses.alarm",
            "must be true or false, not 1",
        ),
        (
            json!({ "alarm": "yes" }),
            "statuses.alarm",
            "must be true or false",
        ),
        (
            json!({ "alarm": false, "demand": true }),
            "statuses.demand",
            "must be a number, not true",
        ),
        (
            json!({ "alarm": false, "demand": null }),
            "statuses.demand",
            "must be a number in %",
        ),
        (
            json!({ "alarm": false, "demand": 100.5 }),
            "statuses.demand",
            "100.5 % is outside the range 0 to 100 %",
        ),
        (
            json!({ "alarm": false, "mode": 1.5 }),
            "statuses.mode",
            "must be a whole number, one for each of: Off, Auto, Boost",
        ),
        (
            json!({ "alarm": false, "mode": "Auto" }),
            "statuses.mode",
            "must be a number",
        ),
        (
            json!([false]),
            "statuses",
            "must be an object with a value for each status",
        ),
    ] {
        program.hear_step();
        let wrong = json!({ "heater": 90 });
        program.say(&json!({ "type": "commands", "actuators": wrong, "statuses": statuses }));
        let error = json!({ "type": "error", "field": field, "message": message });
        assert_eq!(program.hear(), Some(error), "{statuses}");
        program.hear_step();
        let commanded = core.values(HEATER).commanded;
        assert_eq!(commanded, Some(PointValue::Number(40.0)), "{statuses}");
        let alarm = measured(&core, "alarm");
        assert_eq!(alarm, Some(PointValue::Switch(true)), "{statuses}");
        let demand = measured(&core, "demand");
        assert_eq!(demand, Some(PointValue::Number(40.0)), "{statuses}");
        program.say(&good);
    }

    // Without any status, the field is as unknown as before.
    let core = Core::start(Mode::Batch);
    let mut program = core.program();
    program.hear_step();
    program.say(&json!({ "type": "commands", "actuators": {}, "statuses": {} }));
    let error = json!({ "type": "error", "field": "statuses", "message": "is not known here" });
    assert_eq!(program.hear(), Some(error));
}

#[test]
fn two_runs_with_the_same_writes_give_identical_data() {
    // In simulated steps, with the setpoint in °C. One of four is between two rounds. There
    // are many, because the write and the program race for each.
    let writes = (1..=80).map(|it: u32| {
        let step = 25 * u64::from(it) + u64::from(it % 4 == 1);
        (step, 18.0 + f64::from(it % 10))
    });
    let writes: Vec<_> = writes.collect();
    let run = |delay: Option<Duration>| {
        let folders = Folders::with_program_and(&["--log", "log"], with_points);
        let data = record(&folders, Mode::Batch, 20 * MINUTE, |control, _| {
            let hold = control.hold("the test");
            for &(step, setpoint) in &writes {
                hold.run_until(step);
                assert_eq!(hold.wait().expect("the run goes on").step(), step);
                // The program is asked at this time too. After a delay it is always first.
                if let Some(delay) = delay {
                    thread::sleep(delay);
                }
                let write = Command::Write {
                    who: Sender::Bms,
                    point: point("heater-1/setpoint"),
                    value: PointValue::Number(setpoint),
                };
                let done = Box::new(|outcome: Result<(), _>| outcome.expect("it is accepted"));
                control.send(Request::Change(write, done));
            }
        });
        (data, folders.log())
    };
    let first = run(None);
    let second = run(Some(Duration::from_millis(20)));
    assert!(first == second, "the runs differ");

    // The program heard every write, in the first round after it.
    let steps = first.1.iter().filter(|it| it["type"] == "step");
    let heard: Vec<_> = steps
        .map(|it| it["setpoints"]["setpoint"].as_f64().expect("a setpoint"))
        .collect();
    let changes = (1..heard.len()).filter(|&it| heard[it] != heard[it - 1]);
    let changes: Vec<_> = changes.map(|it| (it, heard[it])).collect();
    let expected = writes.iter().map(|(step, setpoint)| {
        // It counts at the end of the next step.
        let round = (step + 1).div_ceil(ROUND);
        (round as usize, *setpoint)
    });
    assert_eq!(changes, expected.collect::<Vec<_>>());
}

#[test]
fn the_program_starts_anew_when_its_setpoints_or_statuses_change() {
    let folders = Folders::with(with_points);
    let core = Core::start_in(&folders, Mode::Batch);
    let mut program = core.program();
    program.hear_step();
    program.say(&json!({ "type": "commands", "statuses": { "demand": 80 } }));
    program.hear_step();

    // An answer to the old range is on its way while the range changes.
    let file = folders.equipment().join("equipment.json");
    let mut equipment = read_json(&file);
    equipment["points"][5]["status"]["kind"]["number"]["max"] = json!(50);
    fs::write(&file, equipment.to_string()).expect("a file");
    let own = OwnEquipment {
        types: vec![folders.equipment()],
        all: None,
    };
    core.control.send(Request::UseEquipment(own.read()));
    program.say(&json!({ "type": "commands", "statuses": { "demand": 80 } }));
    while program.hear().expect("a message")["type"] != "stop" {}
    program.say(&json!({ "type": "done" }));

    let mut program = Played::connect(core.port);
    let hello = program.hear().expect("a message");
    let demand = &hello["points"][3]["status"];
    assert_eq!(demand["kind"]["number"]["max"], 50.0, "{hello}");
    program.say(&json!({ "type": "ready", "version": 1 }));
    program.hear_step();
}

// Mistakes.

#[test]
fn a_wrong_message_names_the_field_and_does_not_stop_the_building() {
    let core = Core::start(Mode::Batch);
    let mut app = App::connect(core.api);
    let mut program = core.program();
    program.hear_step();
    program.ask_heater(40.0);
    let commands = |actuators: Value| json!({ "type": "commands", "actuators": actuators });
    for (wrong, field, message) in [
        (
            commands(json!({ "heater": 101 })),
            "actuators.heater",
            "101 % is outside the range 0 to 100 %",
        ),
        (
            commands(json!({ "heater": "hot" })),
            "actuators.heater",
            "must be a number in %",
        ),
        (
            commands(json!({ "heater": true })),
            "actuators.heater",
            "must be a number, not true",
        ),
        (
            commands(json!({ "haeter": 50 })),
            "actuators.haeter",
            "there is no such actuator. Known: heater",
        ),
        // Nothing of a wrong message is used.
        (
            commands(json!({ "heater": 90, "valve": 1 })),
            "actuators.valve",
            "there is no such actuator. Known: heater",
        ),
        (
            commands(json!([50])),
            "actuators",
            "must be an object with a number for each actuator",
        ),
        (json!({ "type": "commands" }), "actuators", "is missing"),
        (
            json!({ "type": "commands", "actuators": {}, "time": 1 }),
            "time",
            "is not known here",
        ),
        (
            json!({ "type": "done" }),
            "type",
            "must be \"commands\" here",
        ),
        (
            json!({ "actuators": { "heater": 90 } }),
            "type",
            "is missing",
        ),
    ] {
        let time = program.hear_step();
        program.say(&wrong);
        let error = json!({ "type": "error", "field": field, "message": message });
        assert_eq!(program.hear(), Some(error), "{wrong}");
        // The next round comes as always, with the last good command.
        assert_eq!(program.hear_step(), time + 1_000);
        assert_eq!(
            core.values(HEATER).commanded,
            Some(PointValue::Number(40.0))
        );
        let shown = json!({ "field": field, "message": message });
        app.program_where(|it| it["problem"] == shown);
        program.ask_heater(40.0);
    }

    for wrong in ["heater=50", "{\"type\": \"commands\"", "", "[]"] {
        program.hear_step();
        program.say_line(wrong);
        let error = program.hear().expect("a message");
        assert_eq!(
            (&error["type"], error.get("field")),
            (&json!("error"), None)
        );
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|it| it.contains("JSON")),
            "{error}"
        );
    }

    // Nobody can tell where the next message would start.
    program.hear_step();
    program.say_line(&"x".repeat(100_000));
    let error = program.hear().expect("a message");
    assert_eq!(error["message"], "a line can have 65536 bytes at most");
    core.assert_runs_on();
}

#[test]
fn a_program_with_another_version_is_told_so_and_one_that_fits_is_waited_for() {
    let core = Core::start(Mode::Batch);
    for (wrong, field) in [
        (json!({ "type": "ready", "version": 2 }), "version"),
        (json!({ "type": "ready" }), "version"),
        (json!({ "type": "hello", "version": 1 }), "type"),
    ] {
        let mut program = Played::connect(core.port);
        program.hear();
        program.say(&wrong);
        let error = program.hear().expect("a message");
        assert_eq!(
            (&error["type"], &error["field"]),
            (&json!("error"), &json!(field))
        );
        assert_eq!(program.hear(), None);
    }
    assert_eq!(core.step(), 0);
    core.program().hear_step();
}

#[test]
fn mistakes_in_the_description_are_named() {
    #[track_caller]
    fn assert_problem(change: impl FnOnce(&mut Value), field: &str, message: &str) {
        let problems = Folders::with(change).load().expect_err("it has a mistake");
        let found = problems
            .iter()
            .any(|it| it.field == field && it.message.contains(message));
        assert!(found, "{problems:#?}");
    }
    let function = json!({
        "id": "follow", "type": "follow", "reads": {}, "writes": {},
    });
    assert_problem(
        |it| it["controller"]["functions"] = json!([function]),
        "controller.functions",
        "the program takes their place",
    );
    assert_problem(
        |it| it["controller"] = json!({ "interval_s": 1 }),
        "controller",
        "\"functions\" or a \"program\"",
    );
    for command in [json!([]), json!([""])] {
        assert_problem(
            |it| it["controller"]["program"]["command"] = command,
            "controller.program.command",
            "must name a program",
        );
    }
    assert_problem(
        |it| it["controller"]["program"]["comand"] = json!(["controller"]),
        "controller.program.comand",
        "unknown field",
    );
}

// The program.

#[test]
fn serve_says_where_a_program_must_connect() {
    let folders = Folders::new();
    let mut serve = Program::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("serve")
        .arg(folders.building())
        .arg("--equipment")
        .arg(folders.equipment())
        // Another building may run on this computer.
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
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("bsim-core should start");
    let mut stdin = serve.stdin.take().expect("standard input");
    writeln!(stdin, "{KEY}").expect("the key should be taken");
    let stdout = BufReader::new(serve.stdout.take().expect("standard output"));
    let mut lines = stdout.lines().map(|it| it.expect("a line"));
    let start = "heater-1 equipment-link 127.0.0.1:";
    let port = lines.find_map(|it| it.strip_prefix(start)?.parse().ok());
    let mut program = Played::connect(port.expect("a port"));
    program.hear();
    program.say(&json!({ "type": "ready", "version": 1 }));
    program.hear_step();

    // The app is gone.
    drop(stdin);
    assert_eq!(program.hear(), Some(json!({ "type": "stop" })));
    program.say(&json!({ "type": "done" }));
    assert!(serve.wait().expect("a status").success());
}
