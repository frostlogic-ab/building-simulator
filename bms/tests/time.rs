//! The clock of the BMS, against a building that is made here from its messages.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bsim_bms::time::Clock;
use serde_json::{Value, json};

const KEY: &str = "a-key-for-tests-with-40-characters-in-it";

/// 2026-01-12, a Monday.
const START_MS: u64 = 1_768_176_000_000;

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);

fn at(milliseconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(START_MS + milliseconds)
}

/// The side of the building, which only does what the test says.
struct Building {
    port: u16,
    followers: Receiver<TcpStream>,
}

struct Follower(BufReader<TcpStream>);

impl Building {
    fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let (came, followers) = channel();
        thread::spawn(move || {
            let mut streams = listener.incoming().flatten();
            // It ends with the test.
            while streams.next().is_some_and(|it| came.send(it).is_ok()) {}
        });
        Self { port, followers }
    }

    /// Waits for the BMS, and tells it the time.
    fn admit(&self, milliseconds: u64) -> Follower {
        let stream = self.followers.recv_timeout(PATIENCE).expect("a follower");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        let mut follower = Follower(BufReader::new(stream));
        follower.assert_says(&json!({ "type": "hello", "key": KEY }));
        follower.tell(milliseconds);
        follower
    }
}

impl Follower {
    #[track_caller]
    fn assert_says(&mut self, expected: &Value) {
        let mut line = String::new();
        self.0.read_line(&mut line).expect("a message");
        let message: Value = serde_json::from_str(&line).expect("JSON");
        assert_eq!(message, *expected);
    }

    #[track_caller]
    fn assert_asks_for(&mut self, milliseconds: u64) {
        let time_ms = START_MS + milliseconds;
        self.assert_says(&json!({ "type": "run_until", "time_ms": time_ms }));
    }

    fn tell(&mut self, milliseconds: u64) {
        let message = json!({ "type": "time", "time_ms": START_MS + milliseconds });
        writeln!(self.0.get_mut(), "{message}").expect("a connection");
    }
}

#[tokio::test]
async fn the_time_is_that_of_the_building_and_stands_still_in_between() {
    let building = Building::start();
    let port = building.port;
    let core = thread::spawn(move || {
        let mut follower = building.admit(0);
        follower.assert_asks_for(5_000);
        follower.tell(5_000);
        // The building may take larger steps than the BMS asks for.
        follower.assert_asks_for(5_100);
        follower.tell(5_500);
        follower
    });
    let clock = Clock::of_building(port, KEY.to_owned()).await;
    let mut clock = clock.expect("the building can be followed");
    assert_eq!(clock.now(), at(0));
    thread::sleep(Duration::from_millis(20));
    assert_eq!(clock.now(), at(0));

    assert_eq!(clock.wait_until(at(5_000)).await, at(5_000));
    // It is that late already, so there is nothing to wait for.
    assert_eq!(clock.wait_until(at(4_000)).await, at(5_000));
    assert_eq!(clock.wait_until(at(5_100)).await, at(5_500));
    assert_eq!(clock.now(), at(5_500));
    assert!(clock.to_string().starts_with("from the building"));
    core.join()
        .expect("the building was asked for the right times");
}

#[tokio::test]
async fn without_the_building_the_time_goes_on_until_it_can_be_followed_again() {
    let building = Building::start();
    let port = building.port;
    let core = thread::spawn(move || {
        drop(building.admit(0));
        // The first new attempt gets no answer, and the second one does.
        let silent = building.followers.recv_timeout(PATIENCE);
        (silent.expect("another attempt"), building.admit(100))
    });
    let clock = Clock::of_building(port, KEY.to_owned()).await;
    let mut clock = clock.expect("the building can be followed");

    let begun = Instant::now();
    let now = clock.wait_until(at(300)).await;
    assert!(now >= at(300) && now < at(60_000), "{now:?}");
    assert!(begun.elapsed() >= Duration::from_millis(290));
    let from = clock.to_string();
    assert!(from.starts_with("from this computer, not"), "{from}");

    // The time of the building counts, also when it is earlier.
    assert_eq!(clock.wait_until(at(60_000)).await, at(100));
    assert_eq!(clock.now(), at(100));
    assert!(clock.to_string().starts_with("from the building"));
    core.join().expect("the BMS should have come back");
}

#[tokio::test]
async fn a_building_that_says_anything_but_the_time_is_not_followed() {
    let time = json!({ "type": "time", "time_ms": START_MS }).to_string();
    for message in [
        json!({ "type": "time", "time_ms": START_MS, "room-temperature": 21.0 }).to_string(),
        json!({ "type": "value", "point": "room-unit-1/room-temperature", "value": 21.0 })
            .to_string(),
        // Right, but far too long.
        format!("{}{time}", " ".repeat(100_000)),
    ] {
        let building = Building::start();
        let port = building.port;
        let core = thread::spawn(move || {
            let stream = building.followers.recv_timeout(PATIENCE);
            let mut follower = Follower(BufReader::new(stream.expect("a follower")));
            // The BMS may leave before it has all been sent.
            let _ = writeln!(follower.0.get_mut(), "{message}");
            follower
        });
        let clock = Clock::of_building(port, KEY.to_owned()).await;
        assert!(clock.is_err());
        core.join().expect("the BMS should have come");
    }
}

#[test]
fn run_says_when_the_building_cannot_be_followed() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = listener.local_addr().expect("an address").port();
    drop(listener);
    let project = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room/bms");
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-bms"))
        .args(["run", project, "--follow", &port.to_string()])
        .stdin(Stdio::null())
        .output()
        .expect("bsim-bms should start");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.starts_with("cannot follow the time of "), "{text}");
}

#[tokio::test]
async fn the_clock_of_the_computer_waits_in_real_time() {
    let before = SystemTime::now();
    let mut clock = Clock::of_computer();
    let start = clock.now();
    assert!(start >= before && start <= SystemTime::now());
    let begun = Instant::now();
    let time = start + Duration::from_millis(300);
    assert!(clock.wait_until(time).await >= time);
    assert!(begun.elapsed() >= Duration::from_millis(290));
    assert_eq!(clock.to_string(), "from this computer");
}
