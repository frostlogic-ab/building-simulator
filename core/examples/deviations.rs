//! Compares the engine with the reference curves, and writes how far it is from them
//! to `validation/deviations.md`.
//!
//! With `--check` it writes nothing, and fails when that file is out of date. Either
//! way it fails when a limit is broken.
//!
//! With `--speed COMPUTER` in a release build, it also measures how fast the office
//! template runs on this computer, of which it writes the name. Otherwise that part of
//! the file stays as it is, because it differs between computers and from run to run.

#[path = "../tests/common/deviations.rs"]
mod deviations;

#[path = "../tests/common/ashrae140.rs"]
mod ashrae140;

#[path = "../tests/common/speed.rs"]
mod speed;

use std::process::ExitCode;
use std::{env, fs, io};

fn main() -> io::Result<ExitCode> {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let (only_checks, computer) = match arguments[..] {
        [] => (false, None),
        ["--check"] => (true, None),
        ["--speed", computer] => (false, Some(computer)),
        _ => {
            eprintln!("Usage: deviations [--check | --speed COMPUTER]");
            return Ok(ExitCode::from(2));
        }
    };
    if computer.is_some() && cfg!(debug_assertions) {
        eprintln!("A debug build is many times slower. Measure the speed with cargo run --release");
        return Ok(ExitCode::from(2));
    }
    let file = deviations::published();
    // Before the rest, which keeps every processor busy.
    let speed = match computer {
        Some(computer) => speed::text(&speed::measure(), computer),
        None => speed::part_of(&fs::read_to_string(&file).unwrap_or_default()).to_owned(),
    };
    let results = deviations::results();
    let ashrae140 = ashrae140::results();
    if !only_checks {
        let text = deviations::text(&results) + &ashrae140::text(&ashrae140) + &speed;
        fs::write(&file, text)?;
    }
    let published = fs::read_to_string(&file).unwrap_or_default();
    let mut problems = deviations::problems(&results, &published);
    problems.extend(ashrae140::problems(&ashrae140, &published));
    if speed.is_empty() {
        problems.push("validation/deviations.md has no part on speed".to_owned());
    }
    for problem in &problems {
        eprintln!("{problem}");
    }
    Ok(if problems.is_empty() {
        println!("The engine is within every limit, and validation/deviations.md is up to date.");
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
