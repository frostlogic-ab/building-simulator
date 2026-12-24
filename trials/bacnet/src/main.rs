//! Serves 50 BACnet devices behind one router to three clients at once, and prints whether every
//! limit in `docs/trials/bacnet-trial.md` held.

mod building;
mod client;
mod network;
mod plan;
mod report;

use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use clap::{Parser, Subcommand};
use tokio::process::{Child, Command};

use building::Building;
use plan::{Plan, Record, now_ms, sleep_until_ms};

type Failure = Box<dyn std::error::Error>;

#[derive(Parser)]
struct Arguments {
    /// How long the clients work.
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..))]
    minutes: u64,
    /// Drop one message in this many on the virtual network, to see that the trial fails.
    #[arg(long, default_value_t = 0)]
    drop_every: u64,
    /// The last device stops to answer after 20 seconds, as if it had lost its power. This shows
    /// what that does to the answers from the other devices. The trial then fails.
    #[arg(long)]
    silence_one: bool,
    /// The client with rusty-bacnet sends its requests by broadcast, so that a silent device does
    /// not hold up its requests to the others.
    #[arg(long)]
    by_broadcast: bool,
    #[command(subcommand)]
    part: Option<Part>,
}

#[derive(Subcommand)]
enum Part {
    /// Run only a client. The trial starts this itself.
    #[command(hide = true)]
    Client { plan: PathBuf, record: PathBuf },
}

#[tokio::main]
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let result = match &arguments.part {
        Some(Part::Client { plan, record }) => run_client(plan, record).await.map(|()| true),
        None => run_trial(&arguments).await,
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("The trial could not run: {error}");
            ExitCode::from(2)
        }
    }
}

async fn run_client(plan: &Path, record: &Path) -> Result<(), Failure> {
    let plan = serde_json::from_slice(&std::fs::read(plan)?)?;
    let result = client::run(plan).await?;
    std::fs::write(record, serde_json::to_vec(&result)?)?;
    Ok(())
}

async fn run_trial(arguments: &Arguments) -> Result<bool, Failure> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let results = folder.join("results");
    std::fs::create_dir_all(&results)?;

    // Downloads Python and the library the first time, so that it does not take from the trial.
    let ready = python_client(folder).arg("--check").status().await;
    if !ready.is_ok_and(|status| status.success()) {
        return Err("the Python client did not start. Is uv installed?".into());
    }

    let start_ms = now_ms() as u64 + 10_000;
    let plans = [1, 2, 3].map(|client| Plan {
        by_broadcast: arguments.by_broadcast,
        ..Plan::new(client, start_ms, arguments.minutes)
    });
    let plan = &plans[0];
    let building = Building::start(plan, arguments.drop_every)
        .await
        .map_err(|error| {
            format!(
                "the devices did not start on UDP port {}: {error}",
                plan.router_port
            )
        })?;
    building.count(plan);
    println!(
        "{} devices behind a router on 127.0.0.1:{}, three clients, {} minutes.",
        plan.devices, plan.router_port, arguments.minutes
    );

    let mut clients = Vec::new();
    for plan in &plans {
        let plan_file = results.join(format!("plan-{}.json", plan.client));
        let record_file = results.join(format!("client-{}.json", plan.client));
        std::fs::write(&plan_file, serde_json::to_vec(plan)?)?;
        // What an earlier run left must not be taken for the result of this one.
        if record_file.exists() {
            std::fs::remove_file(&record_file)?;
        }
        let mut command = if plan.client == 1 {
            let mut command = Command::new(std::env::current_exe()?);
            command.arg("client");
            command
        } else {
            python_client(folder)
        };
        let child = command
            .args([&plan_file, &record_file])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        clients.push((child, record_file));
    }

    if arguments.silence_one {
        let network = std::sync::Arc::clone(&building.network);
        tokio::spawn(async move {
            sleep_until_ms(start_ms + 20_000).await;
            network.silence();
        });
    }

    let memory_mb = watch_memory(plan, arguments.minutes).await;
    let mut records = Vec::new();
    for (child, record_file) in &mut clients {
        records.push(finish(child, record_file).await);
    }

    let report = report::judge(&plans, &records, memory_mb);
    let verdict = if report.passed { "PASS" } else { "FAIL" };
    let counters = building.router.counters();
    let text = format!(
        "{} on {}, {} minutes\n\n{}\nThe virtual network carried {} messages and dropped {} because a queue was full.\n\
         The router reports: {counters:?}\n\n{verdict}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        arguments.minutes,
        report.text,
        building.network.messages(),
        building.network.dropped(),
    );
    println!("\n{text}");
    std::fs::write(results.join("report.md"), text)?;
    Ok(report.passed)
}

fn python_client(folder: &Path) -> Command {
    let mut command = Command::new("uv");
    command.args(["run", "--quiet", "--locked", "--script"]);
    command.arg(folder.join("client.py"));
    command
}

/// The record of a client, or nothing if it failed or did not end in time.
async fn finish(child: &mut Child, record_file: &Path) -> Option<Record> {
    let status = tokio::time::timeout(Duration::from_secs(60), child.wait()).await;
    if !matches!(status, Ok(Ok(status)) if status.success()) {
        eprintln!("A client did not finish: {status:?}");
        return None;
    }
    let record = std::fs::read(record_file).ok()?;
    serde_json::from_slice(&record).ok()
}

/// Waits for the end, and says every ten minutes how much memory this program uses: the devices,
/// the router and nothing else.
async fn watch_memory(plan: &Plan, minutes: u64) -> Option<(f64, f64)> {
    let mut first = None;
    let mut last = 0.0;
    for minute in 1..=minutes {
        sleep_until_ms(plan.start_ms + minute * 60_000).await;
        last = memory_stats::memory_stats()?.physical_mem as f64 / 1e6;
        if minute == report::MEMORY_FROM_MINUTE {
            first = Some(last);
        }
        if minute.is_multiple_of(10) || minute == minutes {
            println!("Minute {minute}: {last:.1} MB of memory");
        }
    }
    // A shorter run says nothing about memory.
    first
        .filter(|_| minutes > report::MEMORY_FROM_MINUTE)
        .map(|first| (first, last))
}
