//! How the clock waits for the BMS: with small followers that are made here, and
//! with the BMS itself, as the program that it is.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bsim_core::api::Key;
use bsim_core::clock::followers::{Followers, TIME_LIMIT};
use bsim_core::clock::{Control, Mode, STEP, Speed, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::file;
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{AddressList, Servers};
use bsim_core::simulation::{Request, Simulation};
use serde_json::{Value, json};
use tempfile::TempDir;

const KEY: &str = "a-key-for-tests-with-40-characters-in-it";
const APP_KEY: &str = "another-key-for-the-app-with-many-characters";
const FASTEST: Mode = Mode::Fast(Speed::MAX);
const HOUR: Duration = Duration::from_secs(3600);

/// How often the BMS polls, and the steps in between.
const INTERVAL: Duration = Duration::from_secs(5);
const INTERVAL_STEPS: u64 = 10;

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(30);

fn one_room() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room")
}

#[expect(clippy::disallowed_methods, reason = "the test measures real time")]
fn real_time() -> Instant {
    Instant::now()
}

/// Waits until it is so. Fails after a generous time.
#[track_caller]
fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = real_time();
    while !is_so() {
        assert!(begun.elapsed() < PATIENCE, "this never happened: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// One room with its network and its followers. It ends when this is dropped.
struct Core {
    control: Control<Request>,
    port: u16,
    devices: Vec<AddressList>,
    /// The first moment, as followers are told it.
    start_ms: i64,
    clock: Option<JoinHandle<()>>,
}

impl Core {
    fn start(mode: Mode) -> Self {
        let building = file::load(&one_room(), &library()).expect("one-room should be valid");
        let start_ms = building.start().and_utc().timestamp_millis();
        let mut clock = Simulation::start(building);
        let control = clock.control();
        control.set_mode(mode);
        let modbus = Modbus::new(0);
        let servers = Servers::start(&[&modbus], clock.simulated(), control.clone());
        let servers = servers.expect("the servers should start");
        let key = Key::new(KEY).expect("a good key");
        let followers = Followers::start(control.clone(), key).expect("a port");
        let port = followers.port();
        let devices = servers.address_lists().to_vec();
        let clock = thread::spawn(move || {
            clock.run();
            drop((servers, followers));
        });
        Self {
            control,
            port,
            devices,
            start_ms,
            clock: Some(clock),
        }
    }

    fn step(&self) -> u64 {
        self.control.status().now.step()
    }

    fn held_by(&self) -> Vec<String> {
        self.control.status().held_by
    }

    fn time_ms(&self, step: u64) -> i64 {
        self.start_ms + step as i64 * STEP.as_millis() as i64
    }

    fn follower(&self) -> Follower {
        let mut follower = Follower::connect(self.port);
        follower.say(&json!({ "type": "hello", "key": KEY }));
        follower
    }

    #[track_caller]
    fn assert_runs_on(&self) {
        let step = self.step();
        wait_for("the building runs on", || self.step() > step + 1_000);
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.control.stop();
        if let Some(clock) = self.clock.take() {
            let ended = clock.join();
            assert!(ended.is_ok() || thread::panicking(), "the clock panicked");
        }
    }
}

/// A follower that says what the test wants.
struct Follower(BufReader<TcpStream>);

impl Follower {
    fn connect(port: u16) -> Self {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("a connection");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        stream.set_nodelay(true).expect("a quick connection");
        Self(BufReader::new(stream))
    }

    fn say(&mut self, message: &Value) {
        let line = format!("{message}\n");
        let sent = self.0.get_mut().write_all(line.as_bytes());
        sent.expect("a connection");
    }

    fn run_until(&mut self, time_ms: i64) {
        self.say(&json!({ "type": "run_until", "time_ms": time_ms }));
    }

    /// `None` when the core has closed the connection.
    fn hear(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.0.read_line(&mut line) {
            Ok(0) => None,
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => None,
            Err(error) => panic!("nothing was said: {error}"),
            Ok(_) => Some(serde_json::from_str(&line).expect("JSON")),
        }
    }

    #[track_caller]
    fn assert_told(&mut self, time_ms: i64) {
        let expected = json!({ "type": "time", "time_ms": time_ms });
        assert_eq!(self.hear(), Some(expected));
    }
}

// What a follower is told, and what it may say.

#[test]
fn the_clock_runs_to_the_time_that_a_follower_asks_for_and_waits_there() {
    let core = Core::start(Mode::Paused);
    let mut follower = core.follower();
    follower.assert_told(core.time_ms(0));
    core.control.set_mode(Mode::Batch);

    // The second time is not that of a step, so the next step has to do.
    for (asked_ms, step) in [(5_000, 10), (5_700, 12), (3_600_000, 7_200)] {
        follower.run_until(core.start_ms + asked_ms);
        follower.assert_told(core.time_ms(step));
        thread::sleep(Duration::from_millis(20));
        assert_eq!((core.step(), core.held_by()), (step, vec!["BMS".into()]));
    }
    drop(follower);
    core.assert_runs_on();
}

#[test]
fn it_is_known_whether_a_follower_has_come_and_has_left() {
    let building = file::load(&one_room(), &library()).expect("one-room should be valid");
    let mut clock = Simulation::start(building);
    let control = clock.control();
    let key = Key::new(KEY).expect("a good key");
    let followers = Followers::start(control.clone(), key).expect("a port");
    assert!(!followers.has_come() && !followers.has_lost_one());

    let mut stranger = Follower::connect(followers.port());
    stranger.say(&json!({ "type": "hello", "key": "x".repeat(40) }));
    assert_eq!(stranger.hear(), None);
    assert!(!followers.has_come() && !followers.has_lost_one());

    let mut follower = Follower::connect(followers.port());
    follower.say(&json!({ "type": "hello", "key": KEY }));
    assert!(follower.hear().is_some());
    assert!(followers.has_come() && !followers.has_lost_one());
    control.set_mode(Mode::Batch);
    // The clock goes on only after it is known that the follower has left.
    thread::scope(|scope| {
        scope.spawn(|| clock.run_until(10));
        thread::sleep(Duration::from_millis(20));
        assert!(!followers.has_lost_one());
        drop(follower);
    });
    assert!(followers.has_lost_one());
}

#[test]
fn a_follower_without_the_right_key_is_told_nothing_and_not_waited_for() {
    let core = Core::start(Mode::Batch);
    let hello = |key: &str| json!({ "type": "hello", "key": key }).to_string();
    for first in [
        hello(&KEY[1..]),
        hello(&KEY.to_uppercase()),
        hello(""),
        json!({ "type": "run_until", "time_ms": core.time_ms(1_000_000_000) }).to_string(),
        // What a web page could make a browser send, with the key further down.
        format!("POST / HTTP/1.1\r\n\r\n{}", hello(KEY)),
    ] {
        let mut follower = Follower::connect(core.port);
        let stream = follower.0.get_mut();
        writeln!(stream, "{first}").expect("a connection");
        assert_eq!(follower.hear(), None, "{first}");
    }
    core.assert_runs_on();
}

#[test]
fn a_follower_that_does_not_keep_to_the_messages_is_let_go() {
    let core = Core::start(Mode::Paused);
    let now = core.time_ms(0);
    let later = core.time_ms(10);
    for wrong in [
        // The building would never move again.
        json!({ "type": "run_until", "time_ms": now }),
        json!({ "type": "run_until", "time_ms": i64::MIN }),
        // Only the time may come this way.
        json!({ "type": "run_until", "time_ms": later, "supply-air-setpoint": 21.0 }),
        json!({ "type": "write", "point": "ahu-1/supply-air-setpoint", "value": 21.0 }),
        json!({ "type": "hello", "key": KEY }),
        json!({ "type": "run_until", "time_ms": "x".repeat(5_000) }),
    ] {
        let mut follower = core.follower();
        follower.assert_told(now);
        assert_eq!(core.held_by(), ["BMS"]);
        follower.say(&wrong);
        assert_eq!(follower.hear(), None, "{wrong}");
        wait_for("it lets go", || core.held_by().is_empty());
    }
}

#[test]
fn a_follower_that_hangs_is_let_go_after_the_time_limit() {
    let core = Core::start(FASTEST);
    let mut hangs = core.follower();
    let mut dribbles = core.follower();
    assert!(hangs.hear().is_some() && dribbles.hear().is_some());
    let begun = real_time();
    let step = core.step();
    assert_eq!(core.held_by(), ["BMS", "BMS"]);

    // One that always seems to be about to say something must not get more time.
    thread::scope(|scope| {
        let mut stream = dribbles.0.get_ref().try_clone().expect("a connection");
        scope.spawn(move || {
            while stream.write_all(b" ").is_ok() {
                thread::sleep(Duration::from_millis(100));
            }
        });
        assert_eq!(hangs.hear(), None);
        assert_eq!(dribbles.hear(), None);
    });
    wait_for("the building runs on", || core.step() > step);
    let waited = begun.elapsed();
    assert!(waited >= TIME_LIMIT.mul_f64(0.9), "only {waited:?}");
    assert!(waited < TIME_LIMIT + Duration::from_secs(5), "{waited:?}");
    core.assert_runs_on();

    // It is welcome again.
    assert!(core.follower().hear().is_some());
}

#[test]
fn outside_software_is_never_waited_for() {
    let core = Core::start(FASTEST);
    // They connect and never finish what they say.
    let device = &core.devices[0];
    let mut modbus = TcpStream::connect((device.host, device.port)).expect("a connection");
    modbus.write_all(&[0, 1, 0, 0, 0, 6]).expect("a connection");
    let mut stranger = Follower::connect(core.port);
    let stream = stranger.0.get_mut();
    stream.write_all(b"{").expect("a connection");

    let first = core.step();
    wait_for("the building runs", || {
        assert_eq!(core.held_by(), [""; 0]);
        core.step() > first + 2_000
    });
}

// The BMS itself.

/// The program, which is built first if needed. This package cannot depend on it,
/// or Cargo would do that.
static BMS: LazyLock<PathBuf> = LazyLock::new(|| {
    let folder = Path::new(env!("CARGO_BIN_EXE_bsim-core"));
    let folder = folder.parent().expect("a folder");
    let mut build = Command::new(env!("CARGO"));
    build.args(["build", "--package", "bsim-bms", "--manifest-path"]);
    build.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml"));
    let target = folder.parent().expect("the folder of all builds");
    build.arg("--target-dir").arg(target);
    if folder.ends_with("release") {
        build.arg("--release");
    }
    let output = build.output().expect("cargo should start");
    assert!(output.status.success(), "{output:?}");
    folder.join(format!("bsim-bms{}", std::env::consts::EXE_SUFFIX))
});

/// The BMS, running one room. It ends when this is dropped.
struct Bms {
    program: Child,
    _project: TempDir,
}

impl Bms {
    /// Follows the building at `port`, and finds `devices` where they say.
    fn start(port: u16, devices: &[AddressList]) -> Self {
        let project = tempfile::tempdir().expect("a folder");
        let write = |file: &str, content: Value| {
            fs::write(project.path().join(file), content.to_string()).expect("a file");
        };
        let poll = json!({ "interval_s": INTERVAL.as_secs(), "timeout_s": 4, "tries": 3 });
        write(
            "project.json",
            json!({ "format_version": 1, "name": "Test", "poll": poll }),
        );
        fs::create_dir(project.path().join("devices")).expect("a folder");
        for device in devices {
            write(&format!("devices/{}.json", device.device), json!(device));
        }

        let mut program = Command::new(&*BMS)
            .arg("run")
            .arg(project.path())
            .args(["--follow", &port.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("bsim-bms should start");
        let stdin = program.stdin.as_mut().expect("standard input");
        writeln!(stdin, "{KEY}").expect("the key should be taken");
        Self {
            program,
            _project: project,
        }
    }

    fn kill(&mut self) {
        self.program.kill().expect("it should run");
        self.program.wait().expect("it should end");
    }
}

impl Drop for Bms {
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

/// Stands between a client and the server at `server`, and calls `on_data` with
/// everything that passes before it goes on. The first argument says if it comes
/// from the client. Returns the port to connect to.
fn between(server: SocketAddr, on_data: impl Fn(bool, &[u8]) + Send + Sync + 'static) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let on_data = Arc::new(on_data);
    thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let server = TcpStream::connect(server).expect("a connection");
            let pairs = [(true, &client, &server), (false, &server, &client)];
            for (is_client, from, to) in pairs {
                to.set_nodelay(true).expect("a quick connection");
                let mut from = from.try_clone().expect("a connection");
                let mut to = to.try_clone().expect("a connection");
                let on_data = Arc::clone(&on_data);
                thread::spawn(move || {
                    let mut data = [0; 4096];
                    while let Ok(length @ 1..) = from.read(&mut data) {
                        on_data(is_client, &data[..length]);
                        if to.write_all(&data[..length]).is_err() {
                            break;
                        }
                    }
                    // One side is gone, so the other has to know.
                    let _ = to.shutdown(Shutdown::Both);
                });
            }
        }
    });
    port
}

/// What the BMS did while the building ran.
struct Observed {
    start_ms: i64,
    /// For each device, the step at which each request came.
    requests: Vec<Vec<u64>>,
    /// All messages of the followers, and if they are from the BMS.
    messages: Vec<(bool, Value)>,
}

/// Runs the building with the BMS for `polls` polls, and until just before the
/// next one.
fn observe(mode: Mode, polls: u64) -> Observed {
    let core = Core::start(Mode::Paused);
    let requests: Vec<_> = core.devices.iter().map(|_| Arc::default()).collect();
    let mut devices = core.devices.clone();
    for (device, requests) in devices.iter_mut().zip(&requests) {
        let (control, requests) = (core.control.clone(), Arc::clone(requests));
        let requests: Arc<Mutex<Vec<u64>>> = requests;
        device.port = between((device.host, device.port).into(), move |is_client, _| {
            if is_client {
                let status = control.status();
                assert_eq!(status.held_by, ["BMS"], "the building did not wait");
                requests.lock().expect("a list").push(status.now.step());
            }
        });
    }
    let data = Arc::new([Mutex::default(), Mutex::default()]);
    let seen = Arc::clone(&data);
    let order = Arc::new(Mutex::new(Vec::new()));
    let ordered = Arc::clone(&order);
    let followers = SocketAddr::from((Ipv4Addr::LOCALHOST, core.port));
    let port = between(followers, move |is_client, data| {
        let mut line: MutexGuard<'_, Vec<u8>> = seen[usize::from(is_client)].lock().expect("data");
        line.extend(data);
        while let Some(end) = line.iter().position(|&it| it == b'\n') {
            let message: Vec<_> = line.drain(..=end).collect();
            let message = serde_json::from_slice(&message).expect("JSON");
            ordered.lock().expect("a list").push((is_client, message));
        }
    });

    let hold = core.control.hold("test");
    hold.run_until(polls * INTERVAL_STEPS - 1);
    let mut bms = Bms::start(port, &devices);
    // Hello, the time, and the answer after the first poll.
    wait_for("the first poll", || {
        order.lock().expect("a list").len() == 3
    });
    core.control.set_mode(mode);
    hold.wait().expect("the clock should run");
    bms.kill();

    let leftovers = data.iter().all(|it| it.lock().expect("data").is_empty());
    assert!(leftovers, "a message without an end");
    let steps = |it: &Arc<Mutex<Vec<u64>>>| it.lock().expect("a list").clone();
    Observed {
        start_ms: core.start_ms,
        requests: requests.iter().map(steps).collect(),
        messages: order.lock().expect("a list").clone(),
    }
}

/// The BMS reads both devices at 0 s, 5 s, 10 s and so on, and never in between.
fn assert_polls_at_every_interval(mode: Mode, polls: u64) {
    let observed = observe(mode, polls);
    assert_eq!(observed.requests.len(), 2);
    for mut steps in observed.requests {
        steps.dedup();
        let expected = (0..polls).map(|it| it * INTERVAL_STEPS);
        assert!(steps.iter().copied().eq(expected), "{steps:?}");
    }
}

#[test]
fn at_600x_the_bms_polls_at_exactly_its_interval() {
    assert_polls_at_every_interval(FASTEST, steps_in(HOUR) / INTERVAL_STEPS);
}

/// The clock waits in the same way in every mode, so a whole day can be quick.
#[test]
fn as_fast_as_possible_the_bms_polls_at_exactly_its_interval_for_a_day() {
    assert_polls_at_every_interval(Mode::Batch, steps_in(24 * HOUR) / INTERVAL_STEPS);
}

#[test]
#[ignore = "takes two and a half minutes"]
fn at_600x_the_bms_polls_at_exactly_its_interval_for_a_day() {
    assert_polls_at_every_interval(FASTEST, steps_in(24 * HOUR) / INTERVAL_STEPS);
}

#[test]
fn no_message_carries_anything_but_time_and_control_words() {
    let polls = 50;
    let observed = observe(Mode::Batch, polls);
    let start_ms = observed.start_ms;
    let interval_ms = INTERVAL.as_millis() as i64;
    let mut expected = vec![(true, json!({ "type": "hello", "key": KEY }))];
    for poll in 0..polls as i64 {
        let now = start_ms + poll * interval_ms;
        let next = now + interval_ms;
        expected.push((false, json!({ "type": "time", "time_ms": now })));
        expected.push((true, json!({ "type": "run_until", "time_ms": next })));
    }
    // Every field of every message, so nothing else can be in any of them.
    assert_eq!(observed.messages, expected);
}

#[test]
fn stopping_the_bms_at_600x_does_not_stop_the_building() {
    let core = Core::start(FASTEST);
    let mut bms = Bms::start(core.port, &core.devices);
    wait_for("the BMS follows", || !core.held_by().is_empty());
    core.assert_runs_on();
    bms.kill();
    core.assert_runs_on();
    let step = core.step();
    wait_for("the building runs", || {
        assert_eq!(core.held_by(), [""; 0]);
        core.step() > step + 1_000
    });
}

/// Run it in a release build, with `--nocapture` to see the result.
#[test]
#[ignore = "it only measures, for half a minute"]
fn the_speed_that_one_room_reaches_with_the_bms() {
    for (mode, time) in [(FASTEST, 4 * HOUR), (Mode::Batch, 24 * HOUR)] {
        let core = Core::start(mode);
        let _bms = Bms::start(core.port, &core.devices);
        wait_for("the BMS follows", || !core.held_by().is_empty());
        let (begun, first) = (real_time(), core.step());
        let hold = core.control.hold("test");
        hold.run_until(first + steps_in(time));
        hold.wait().expect("the clock should run");
        let speed = time.as_secs_f64() / begun.elapsed().as_secs_f64();
        println!("{mode:?}: {speed:.0}x");
    }
}

// The program.

struct Serve(Child);

impl Serve {
    fn start(keys: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
            .arg("serve")
            .arg(one_room())
            // Another building may run on this computer.
            .args([
                "--followers",
                "--modbus-port",
                "0",
                "--bacnet-port",
                "0",
                "--opcua-port",
                "0",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("bsim-core should start");
        let stdin = child.stdin.as_mut().expect("standard input");
        for key in keys {
            writeln!(stdin, "{key}").expect("the key should be taken");
        }
        Self(child)
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn serve_lets_the_bms_follow_with_a_key_of_its_own() {
    let mut serve = Serve::start(&[APP_KEY, KEY]);
    let stdout = serve.0.stdout.as_mut().expect("standard output");
    let lines = BufReader::new(stdout).lines().take(3);
    let lines: Vec<_> = lines.map(|it| it.expect("a line")).collect();
    let api: u16 = lines[0].parse().expect("the port of the local API");
    let port = lines[1].parse().expect("the port to follow");
    assert_ne!(api, port);
    assert!(lines[2].starts_with("ahu-1 modbus-tcp "), "{lines:?}");

    let mut app = Follower::connect(port);
    app.say(&json!({ "type": "hello", "key": APP_KEY }));
    assert_eq!(app.hear(), None);
    let mut bms = Follower::connect(port);
    bms.say(&json!({ "type": "hello", "key": KEY }));
    let first = bms.hear().expect("the time");
    let now = first["time_ms"].as_i64().expect("a time");
    // It runs in real time.
    bms.run_until(now + 1_000);
    bms.assert_told(now + 1_000);
}

#[test]
fn serve_refuses_the_same_key_for_the_app_and_the_bms() {
    let mut serve = Serve::start(&[KEY, KEY]);
    assert!(!serve.0.wait().expect("a status").success());
    let mut message = String::new();
    let stderr = serve.0.stderr.as_mut().expect("standard error");
    stderr.read_to_string(&mut message).expect("text");
    assert!(message.contains("a key of its own"), "{message}");
}
