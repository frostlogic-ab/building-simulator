//! The stored values of points.

mod common;

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, SystemTime};

use bsim_bms::config::{PointId, Project};
use bsim_bms::modbus_client::Poller;
use bsim_bms::trends::{Trend, Trends};
use common::{Behaviour, Client, INTERVAL, Program, TestDevice, number, project, switch, write};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const DAY: Duration = Duration::from_secs(24 * 3600);

/// 2026-01-12 in milliseconds.
const START_MS: i64 = 1_768_176_000_000;

fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(START_MS.unsigned_abs())
}

fn trends(interval_s: f64, points: &[&str]) -> Json {
    json!({ "format_version": 1, "interval_s": interval_s, "keep_days": 30, "points": points })
}

fn points() -> Vec<Json> {
    vec![
        number("room", "input", 0, 0.1, "°C"),
        switch("running", "input", 1),
        number("other", "input", 2, 0.1, "°C"),
    ]
}

/// A unit that measures 21.0 °C, and a BMS that stores it every three readings.
struct Building {
    unit: TestDevice,
    folder: TempDir,
    poller: Poller,
    trends: Trends,
}

impl Building {
    fn new() -> Self {
        let unit = TestDevice::start(&[(0, 210), (1, 1), (2, 5)], &[]);
        let folder = project(0.7, &[("unit", unit.address, points())]);
        let content = trends(3.0 * INTERVAL.as_secs_f64(), &["unit/room", "unit/running"]);
        write(folder.path(), "trends.json", &content);
        let (poller, trends) = Self::open(folder.path(), start());
        Self {
            unit,
            folder,
            poller,
            trends,
        }
    }

    fn open(folder: &Path, now: SystemTime) -> (Poller, Trends) {
        let project = Project::load(folder).expect("a project");
        let settings = project.trends.as_ref().expect("trends");
        let trends = Trends::open(folder, settings).expect("a file");
        (Poller::new(&project, now), trends)
    }

    /// The BMS is stopped, and started again at the time `now`.
    fn restart(self, now: SystemTime) -> Self {
        let Self {
            unit,
            folder,
            poller,
            trends,
        } = self;
        drop((poller, trends));
        let (poller, trends) = Self::open(folder.path(), now);
        Self {
            unit,
            folder,
            poller,
            trends,
        }
    }

    async fn poll(&mut self, times: usize) {
        for _ in 0..times {
            let now = self.poller.next();
            self.poller.poll(now).await;
            let stored = self.trends.store(self.poller.points(), now);
            stored.expect("room on the disk");
        }
    }

    async fn read(&self, point: &str) -> Trend {
        let read = self.trends.read(&id(point), i64::MIN, i64::MAX);
        let read = read.expect("a point that is stored");
        read.done().await.expect("a trend")
    }

    /// The room as seconds since the start and its value.
    async fn room(&self) -> Vec<(i64, f64)> {
        let Trend { times, values } = self.read("unit/room").await;
        let times = times.into_iter().map(|it| (it - START_MS) / 1000);
        times.zip(values).collect()
    }
}

fn id(point: &str) -> PointId {
    PointId::try_from(point.to_owned()).expect("a point")
}

#[tokio::test]
async fn a_value_is_stored_once_in_each_interval() {
    let mut it = Building::new();
    it.poll(1).await;
    it.unit.set_input(0, 220);
    it.unit.set_input(1, 0);
    it.poll(6).await;
    assert_eq!(it.room().await, [(0, 21.0), (30, 22.0), (60, 22.0)]);
    assert_eq!(it.read("unit/running").await.values, [1.0, 0.0, 0.0]);

    let part = it
        .trends
        .read(&id("unit/room"), START_MS + 1, START_MS + 30_000);
    let part = part.expect("a point that is stored").done().await;
    assert_eq!(part.expect("a trend").times, [START_MS + 30_000]);
    let other = it.trends.read(&id("unit/other"), 0, i64::MAX);
    assert_eq!(
        other.err().as_deref(),
        Some("unit/other: this point is not stored")
    );
}

#[tokio::test]
async fn a_silent_device_leaves_a_gap() {
    let mut it = Building::new();
    it.poll(1).await;
    it.unit.behave(Behaviour::Closes);
    it.poll(4).await;
    it.unit.behave(Behaviour::Answers);
    // The first reading in an interval that succeeds is stored.
    it.poll(3).await;
    assert_eq!(it.room().await, [(0, 21.0), (50, 21.0), (60, 21.0)]);
}

#[tokio::test]
async fn trends_are_still_there_after_a_restart() {
    let mut it = Building::new();
    it.poll(4).await;
    let mut it = it.restart(start() + 4 * INTERVAL);
    assert_eq!(it.room().await, [(0, 21.0), (30, 21.0)]);
    it.unit.set_input(0, 200);
    it.poll(3).await;
    // Not a second value in the interval that had one already.
    assert_eq!(it.room().await, [(0, 21.0), (30, 21.0), (60, 20.0)]);
}

/// The whole program, which gets no chance to end properly.
#[test]
fn trends_are_still_there_after_the_bms_restarts() {
    let unit = TestDevice::start(&[(0, 210), (1, 1), (2, 5)], &[]);
    let folder = project(5.0, &[("unit", unit.address, points())]);
    write(folder.path(), "trends.json", &trends(1.0, &["unit/room"]));
    let command = json!({ "type": "get-trend", "point": "unit/room" });

    let mut stored = Vec::new();
    for (register, value) in [(210, 21.0), (195, 19.5)] {
        unit.set_input(0, register);
        let bms = Program::start(folder.path());
        let mut client = Client::connect(bms.port);
        // It reads as soon as it starts.
        client.wait_until("a reading", |state| state["time_ms"].is_number());
        stored.push(value);
        let trend = client.command(&command).expect("a trend");
        assert_eq!(trend["values"], json!(stored));
        let times = trend["times_ms"].as_array().expect("a list");
        assert_eq!(times.len(), stored.len());
        // Another interval, or it would not store the next one.
        std::thread::sleep(Duration::from_millis(1100));
    }
}

#[tokio::test]
async fn values_are_kept_for_thirty_days() {
    let mut it = Building::new();
    it.poll(1).await;
    // To the second as old as it may be.
    let mut it = it.restart(start() + 30 * DAY);
    it.poll(1).await;
    let days_30 = 30 * 24 * 3600;
    assert_eq!(it.room().await, [(0, 21.0), (days_30, 21.0)]);
    let mut it = it.restart(start() + 31 * DAY);
    it.poll(1).await;
    let day = 24 * 3600;
    assert_eq!(it.room().await, [(days_30, 21.0), (days_30 + day, 21.0)]);
}

#[tokio::test]
async fn when_the_time_goes_back_the_values_after_it_are_gone() {
    let mut it = Building::new();
    it.poll(10).await;
    assert_eq!(it.room().await.len(), 4);
    let mut it = it.restart(start() + 4 * INTERVAL);
    it.unit.set_input(0, 200);
    it.poll(3).await;
    assert_eq!(it.room().await, [(0, 21.0), (30, 21.0), (60, 20.0)]);
}

/// The disk of a computer can stand still for seconds, for example when another program writes a
/// lot. A building that waits for the BMS lets it go after 5 s.
#[tokio::test]
async fn the_bms_goes_on_while_the_disk_stands_still() {
    let mut it = Building::new();
    it.poll(1).await;
    assert_eq!(it.room().await.len(), 1);
    // Nothing can be written as long as another program does.
    let file = rusqlite::Connection::open(it.folder.path().join("data/trends.sqlite"));
    let file = file.expect("a file");
    file.execute_batch("BEGIN IMMEDIATE").expect("the lock");
    let begun = std::time::Instant::now();
    it.poll(6).await;
    let took = begun.elapsed();
    file.execute_batch("ROLLBACK").expect("no lock");
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert_eq!(it.room().await, [(0, 21.0), (30, 21.0), (60, 21.0)]);
}

/// A month of the points of one room, with a value every minute.
#[tokio::test]
async fn a_month_is_read_quickly() {
    let it = Building::new();
    // Only the file, because a month of readings takes longer.
    let file = rusqlite::Connection::open(it.folder.path().join("data/trends.sqlite"));
    let minutes = 30 * 24 * 60;
    let sql = "WITH RECURSIVE minutes(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM minutes
                   WHERE i + 1 < ?1)
               INSERT INTO samples SELECT number, ?2 + i * 60000, i FROM minutes, points";
    let file = file.expect("a file");
    file.execute(sql, [minutes, START_MS]).expect("values");
    let begun = std::time::Instant::now();
    assert_eq!(it.read("unit/room").await.values.len(), 43_200);
    assert!(begun.elapsed() < Duration::from_secs(2));
}

/// The folder of a building must not change in Git because it runs.
#[tokio::test]
async fn all_that_is_stored_is_in_a_folder_that_git_ignores() {
    let mut it = Building::new();
    it.poll(4).await;
    let files = fs::read_dir(it.folder.path()).expect("a folder");
    let names = files.map(|it| it.expect("a file").file_name().into_string());
    let mut names: Vec<_> = names.map(|it| it.expect("a name")).collect();
    names.sort();
    assert_eq!(names, ["data", "devices", "project.json", "trends.json"]);
    let ignored = fs::read_to_string(it.folder.path().join("data/.gitignore"));
    assert!(ignored.expect("a file").lines().any(|it| it == "*"));
}

/// The first version had the file beside the settings.
#[tokio::test]
async fn values_from_an_earlier_version_are_moved_and_kept() {
    let mut it = Building::new();
    it.poll(4).await;
    let before = it.room().await;
    assert!(!before.is_empty());
    let Building {
        unit,
        folder,
        poller,
        trends,
    } = it;
    drop((poller, trends));
    let old = folder.path().join("trends.sqlite");
    fs::rename(folder.path().join("data/trends.sqlite"), &old).expect("a file");
    fs::remove_dir_all(folder.path().join("data")).expect("a folder");
    let (poller, trends) = Building::open(folder.path(), start() + 4 * INTERVAL);
    let it = Building {
        unit,
        folder,
        poller,
        trends,
    };
    assert_eq!(it.room().await, before);
    assert!(!old.exists());
}

// The settings.

#[test]
fn the_trends_of_one_room_are_valid() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room/bms");
    let project = Project::load(&folder).expect("a project");
    let settings = project.trends.expect("trends");
    assert_eq!(settings.keep, 30 * DAY);
    assert!(
        settings
            .points
            .contains(&id("room-unit-1/room-temperature"))
    );
}

#[test]
fn trends_with_a_mistake_say_where_it_is() {
    let address = SocketAddr::from(([127, 0, 0, 1], 5021));
    let mut too_short = trends(60.0, &[]);
    too_short["keep_days"] = json!(29);
    for (content, expected) in [
        (trends(60.0, &["unit/x"]), "unit/x: there is no such point"),
        (trends(60.0, &["unit/room"; 2]), "it is there twice"),
        (trends(0.5, &[]), "interval_s: "),
        (too_short, "keep_days: must be at least 30"),
    ] {
        let folder = project(1.0, &[("unit", address, points())]);
        write(folder.path(), "trends.json", &content);
        let problem = Project::load(folder.path()).expect_err(expected);
        assert!(problem.file.ends_with("trends.json"), "{problem}");
        assert!(problem.text.contains(expected), "{problem}");
    }
}

#[test]
fn a_file_that_holds_something_else_is_refused_and_left_alone() {
    let address = SocketAddr::from(([127, 0, 0, 1], 5021));
    let folder = project(1.0, &[("unit", address, points())]);
    write(folder.path(), "trends.json", &trends(60.0, &["unit/room"]));
    fs::create_dir(folder.path().join("data")).expect("a folder");
    let file = folder.path().join("data/trends.sqlite");
    let content = "not a database, but something that someone may still need".repeat(20);
    fs::write(&file, &content).expect("a file");
    let project = Project::load(folder.path()).expect("a project");
    let opened = Trends::open(folder.path(), &project.trends.expect("trends"));
    let problem = opened.err().expect("a problem");
    assert!(problem.contains("trends.sqlite"), "{problem}");
    assert_eq!(fs::read_to_string(&file).expect("text"), content);
}
