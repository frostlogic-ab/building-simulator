//! The program of `fixtures/own-heater`, for the tests in `link.rs` and
//! `link_failures.rs`. It holds the room at 23 °C. Like any program on the equipment link, it knows nothing of the
//! simulator but `docs/equipment-link.md`. Where its equipment has the setpoints and statuses
//! of `with_points` in `link.rs`, it follows and reports them.
//!
//! `--log FILE` writes every line that it hears to a file in `data`. `--pause STEP SECONDS`
//! makes it stand still before it answers that step, as at a breakpoint. `--crash STEP`
//! makes it fail there. `--print TEXT` prints that when it starts.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;
use std::{env, thread};

use serde_json::{Value, json};

const SETPOINT: f64 = 23.0;

fn main() {
    let mut log = None;
    let mut pause = None;
    let mut crash = None;
    let mut arguments = env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut next = || arguments.next().expect("a value");
        match argument.as_str() {
            "--log" => log = Some(File::create(Path::new("data").join(next())).expect("a file")),
            "--pause" => {
                let step: u64 = next().parse().expect("a step");
                pause = Some((step, next().parse().expect("seconds")));
            }
            "--crash" => crash = Some(next().parse().expect("a step")),
            "--print" => println!("{}", next()),
            other => panic!("what is {other}?"),
        }
    }

    let port = env::var("BSIM_LINK_PORT").expect("a port");
    let port = port.parse().expect("a port");
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("a connection");
    stream.set_nodelay(true).expect("a quick connection");
    let lines = BufReader::new(stream.try_clone().expect("a connection")).lines();

    let mut steps = 0;
    let mut integral: f64 = 0.0;
    let mut has_points = false;
    for line in lines {
        // The simulator is gone, so there is nothing left to do.
        let Ok(line) = line else { return };
        if let Some(log) = &mut log {
            writeln!(log, "{line}").expect("a line in the file");
        }
        let message: Value = serde_json::from_str(&line).expect("JSON");
        let answer = match message["type"].as_str() {
            Some("hello") => {
                has_points = !message["points"].is_null();
                json!({ "type": "ready", "version": 1 })
            }
            Some("step") => {
                if let Some((step, seconds)) = pause
                    && step == steps
                {
                    thread::sleep(Duration::from_secs(seconds));
                }
                assert!(crash != Some(steps), "it crashes, as it was asked to");
                steps += 1;
                let measured = message["sensors"]["room-temperature"].as_f64();
                let setpoint = &message["setpoints"]["setpoint"];
                let setpoint = setpoint.as_f64().unwrap_or(SETPOINT);
                let error = setpoint - measured.expect("a temperature");
                integral = (integral + error * 0.02).clamp(0.0, 100.0);
                let heater = (error * 40.0 + integral).clamp(0.0, 100.0);
                let mut answer = json!({ "type": "commands", "actuators": { "heater": heater } });
                if has_points {
                    answer["statuses"] = json!({ "alarm": error > 2.0, "demand": heater });
                }
                answer
            }
            Some("reset") => {
                integral = 0.0;
                json!({ "type": "done" })
            }
            Some("stop") => json!({ "type": "done" }),
            _ => continue,
        };
        if writeln!(stream, "{answer}").is_err() || message["type"] == "stop" {
            return;
        }
    }
}
