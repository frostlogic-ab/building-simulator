use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bsim_core::{equipment, model};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check a building folder and print its problems, or "ok"
    Check { folder: PathBuf },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Check { folder } => check(&folder),
    }
}

fn check(folder: &Path) -> ExitCode {
    match model::file::load(folder, &equipment::library()) {
        Ok(_) => {
            println!("ok");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            for problem in problems {
                println!("{problem}");
            }
            ExitCode::FAILURE
        }
    }
}
