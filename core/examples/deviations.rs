//! Compares the engine with the reference curves, and writes how far it is from them
//! to `validation/deviations.md`.
//!
//! With `--check` it writes nothing, and fails when that file is out of date. Either
//! way it fails when a limit is broken.

#[path = "../tests/common/deviations.rs"]
mod deviations;

#[path = "../tests/common/ashrae140.rs"]
mod ashrae140;

use std::process::ExitCode;
use std::{env, fs, io};

fn main() -> io::Result<ExitCode> {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let only_checks = match &arguments[..] {
        [] => false,
        [argument] if argument == "--check" => true,
        _ => {
            eprintln!("Usage: deviations [--check]");
            return Ok(ExitCode::from(2));
        }
    };
    let results = deviations::results();
    let ashrae140 = ashrae140::results();
    let file = deviations::published();
    if !only_checks {
        let text = deviations::text(&results) + &ashrae140::text(&ashrae140);
        fs::write(&file, text)?;
    }
    let published = fs::read_to_string(&file).unwrap_or_default();
    let mut problems = deviations::problems(&results, &published);
    problems.extend(ashrae140::problems(&ashrae140, &published));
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
