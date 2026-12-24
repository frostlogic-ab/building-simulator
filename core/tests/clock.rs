//! The clock, the step loop, commands, holds and batch runs.

use std::path::Path;
use std::process::{Command, Output};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Control, Mode, Moment, STEP, Simulated, Speed, steps_in};
use bsim_core::random::Random;
use chrono::{NaiveDateTime, Weekday};
use tempfile::TempDir;

const HOUR: Duration = Duration::from_secs(3600);

/// How long to wait for something that should happen at once.
const PATIENCE: Duration = Duration::from_secs(10);

/// Writes down everything the clock asks for.
#[derive(Default)]
struct Log {
    events: Vec<Event>,
    /// Told about each step when it begins. The step then waits for an answer.
    gate: Option<(Sender<u64>, Receiver<()>)>,
    /// Told about each command when it is applied.
    applied: Option<Sender<String>>,
    /// How long each step takes on the computer.
    work: Duration,
    /// Where the clock goes with the command `back`.
    back: Option<(Moment, Random)>,
    jump: Option<(Moment, Random)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Event {
    Command {
        at_step: u64,
        number: u64,
        text: String,
    },
    Step {
        from: Moment,
        random: u64,
    },
}

impl Simulated for Log {
    type Command = String;

    fn apply(&mut self, now: Moment, number: u64, text: String) {
        self.events.push(Event::Command {
            at_step: now.step(),
            number,
            text: text.clone(),
        });
        match &*text {
            "keep" => self.back = Some((now, Random::new(7))),
            "back" => self.jump.clone_from(&self.back),
            _ => {}
        }
        if let Some(applied) = &self.applied {
            applied.send(text).expect("the test is listening");
        }
    }

    fn take_jump(&mut self) -> Option<(Moment, Random)> {
        self.jump.take()
    }

    fn step(&mut self, from: Moment, random: &mut Random) {
        let random = random.next_u64();
        self.events.push(Event::Step { from, random });
        thread::sleep(self.work);
        if let Some((begun, go_on)) = &self.gate {
            begun.send(from.step()).expect("the test is listening");
            go_on
                .recv_timeout(PATIENCE)
                .expect("the test lets the step end");
        }
    }
}

impl Log {
    /// The events in short: `3` is the step from moment 3, `3:a` is command a
    /// applied at moment 3.
    fn summary(&self) -> Vec<String> {
        let short = |event: &Event| match event {
            Event::Command { at_step, text, .. } => format!("{at_step}:{text}"),
            Event::Step { from, .. } => from.step().to_string(),
        };
        self.events.iter().map(short).collect()
    }

    fn steps(&self) -> Vec<Moment> {
        let from = |event: &Event| match event {
            Event::Step { from, .. } => Some(*from),
            Event::Command { .. } => None,
        };
        self.events.iter().filter_map(from).collect()
    }
}

fn monday() -> NaiveDateTime {
    "2026-01-12T00:00:00".parse().expect("a date and time")
}

fn clock(mode: Mode, log: Log) -> (Clock<Log>, Control<String>) {
    let clock = Clock::new(log, monday(), 1);
    let control = clock.control();
    control.set_mode(mode);
    (clock, control)
}

fn fast(speed: f64) -> Mode {
    Mode::Fast(Speed::new(speed).expect("a speed in range"))
}

/// Runs the clock on another thread during `test`, and stops it afterwards, also
/// when the test fails.
fn while_running(clock: &mut Clock<Log>, test: impl FnOnce()) {
    struct Stop(Control<String>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.stop();
        }
    }

    let stop = Stop(clock.control());
    thread::scope(|scope| {
        scope.spawn(|| clock.run());
        let _stop = stop;
        test();
    });
}

/// Waits until the clock is as wanted. Fails after a generous time.
#[track_caller]
fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    for _ in 0..5_000 {
        if is_so() {
            return;
        }
        thread::sleep(Duration::from_millis(2));
    }
    panic!("this never happened: {what}");
}

// Commands.

#[test]
fn commands_sent_during_a_step_take_effect_at_the_next_step_in_arrival_order() {
    let (begun, steps) = channel();
    let (go_on, wait) = channel();
    let log = Log {
        gate: Some((begun, wait)),
        ..Log::default()
    };
    let (mut clock, control) = clock(Mode::Batch, log);

    let events = thread::scope(|scope| {
        let run = scope.spawn(|| {
            clock.run_until(3);
            clock.simulated().events.clone()
        });
        assert_eq!(steps.recv_timeout(PATIENCE), Ok(0));
        go_on.send(()).unwrap();

        // Step 1 is now being taken, and does not end before we say so.
        assert_eq!(steps.recv_timeout(PATIENCE), Ok(1));
        let other = control.clone();
        assert_eq!(control.send("a".to_owned()), 1);
        assert_eq!(other.send("b".to_owned()), 2);
        assert_eq!(control.send("c".to_owned()), 3);
        go_on.send(()).unwrap();

        assert_eq!(steps.recv_timeout(PATIENCE), Ok(2));
        go_on.send(()).unwrap();
        run.join().unwrap()
    });

    let numbers: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Command { number, .. } => Some(*number),
            Event::Step { .. } => None,
        })
        .collect();
    assert_eq!(numbers, [1, 2, 3]);
    let log = clock.simulated();
    assert_eq!(log.summary(), ["0", "1", "2:a", "2:b", "2:c", "2"]);
}

#[test]
fn commands_from_many_threads_are_applied_in_the_order_of_their_numbers() {
    let (mut clock, control) = clock(Mode::Batch, Log::default());
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..250 {
                    let number = control.send(String::new());
                    assert!((1..=1000).contains(&number));
                }
            });
        }
        scope.spawn(|| clock.run_until(2_000));
    });
    clock.run_until(2_001);

    let numbers = clock.simulated().events.iter().filter_map(|it| match it {
        Event::Command { number, .. } => Some(*number),
        Event::Step { .. } => None,
    });
    assert!(numbers.eq(1..=1000));
}

#[test]
fn commands_are_applied_at_once_while_the_clock_is_paused() {
    let (applied, commands) = channel();
    let log = Log {
        applied: Some(applied),
        ..Log::default()
    };
    let (mut clock, control) = clock(Mode::Paused, log);
    while_running(&mut clock, || {
        control.send("a".to_owned());
        assert_eq!(commands.recv_timeout(PATIENCE).as_deref(), Ok("a"));
    });
    assert_eq!(clock.simulated().summary(), ["0:a"]);
}

// Modes and speed.

#[test]
fn a_slow_step_lowers_the_reported_speed_and_no_step_is_skipped_or_lengthened() {
    // 0.5 simulated seconds in at least 10 ms is 50x at most.
    let log = Log {
        work: Duration::from_millis(10),
        ..Log::default()
    };
    let (mut clock, control) = clock(fast(600.0), log);
    clock.run_until(100);

    let speed = control.status().true_speed.expect("a measured speed");
    assert!(speed > 0.0 && speed <= 50.0, "{speed}");

    let steps = clock.simulated().steps();
    assert_eq!(steps.len(), 100);
    for (index, moment) in steps.iter().enumerate() {
        assert_eq!(moment.step(), index as u64);
        assert_eq!(moment.seconds(), index as f64 * 0.5);
        let since_start = moment.date_time() - monday();
        assert_eq!(since_start.to_std(), Ok(STEP * index as u32));
    }
}

#[test]
fn a_run_is_never_faster_than_its_speed() {
    #[expect(clippy::disallowed_methods, reason = "the test measures real time")]
    let begun = std::time::Instant::now();
    let (mut clock, _) = clock(fast(100.0), Log::default());
    clock.run_until(100);
    // 50 simulated seconds at 100x.
    assert!(begun.elapsed() >= Duration::from_millis(500));
}

#[test]
fn step_mode_takes_one_step_and_pauses() {
    let (mut clock, control) = clock(Mode::Paused, Log::default());
    while_running(&mut clock, || {
        for step in 1..=3 {
            control.set_mode(Mode::Step);
            wait_for("one step", || control.status().now.step() == step);
            assert_eq!(control.status().mode, Mode::Paused);
        }
        thread::sleep(Duration::from_millis(20));
        let status = control.status();
        assert_eq!((status.now.step(), status.true_speed), (3, Some(0.0)));
    });
    assert_eq!(clock.simulated().summary(), ["0", "1", "2"]);
}

#[test]
fn speed_goes_from_1_to_600() {
    assert!(Speed::new(1.0).is_some() && Speed::new(600.0) == Some(Speed::MAX));
    for wrong in [0.0, 0.9, 600.1, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(Speed::new(wrong), None, "{wrong}");
    }
}

// Holds.

#[test]
fn the_clock_waits_for_everyone_who_holds_it() {
    let (mut clock, control) = clock(Mode::Batch, Log::default());
    let bms = control.hold("BMS");
    let program = control.hold("Program");
    while_running(&mut clock, || {
        assert_eq!(control.status().held_by, ["BMS", "Program"]);

        bms.run_until(20);
        program.run_until(10);
        assert_eq!(program.wait().map(Moment::step), Some(10));
        assert_eq!(control.status().held_by, ["Program"]);
        assert_eq!(control.status().now.step(), 10);

        drop(program);
        assert_eq!(bms.wait().map(Moment::step), Some(20));
        assert_eq!(control.status().held_by, ["BMS"]);

        control.stop();
        assert_eq!(bms.wait(), None);
    });
}

#[test]
fn a_hold_made_during_a_step_waits_for_its_end() {
    let (begun, steps) = channel();
    let (go_on, wait) = channel();
    let log = Log {
        gate: Some((begun, wait)),
        ..Log::default()
    };
    let (mut clock, control) = clock(Mode::Batch, log);
    while_running(&mut clock, || {
        assert_eq!(steps.recv_timeout(PATIENCE), Ok(0));
        let hold = control.hold("BMS");
        go_on.send(()).unwrap();
        assert_eq!(hold.wait().map(Moment::step), Some(1));
        // Before the hold lets go, or another step would begin and never end.
        control.stop();
    });
}

/// The BMS had asked to be waited for at step 8, and would sleep until then.
#[test]
fn whoever_holds_the_clock_hears_at_once_that_it_went_back() {
    let (mut clock, control) = clock(Mode::Batch, Log::default());
    let bms = control.hold("BMS");
    while_running(&mut clock, || {
        bms.run_until(3);
        assert_eq!(bms.wait().map(Moment::step), Some(3));
        control.send("keep".to_owned());
        bms.run_until(8);
        assert_eq!(bms.wait().map(Moment::step), Some(8));
        // Of the time before the clock went back, so it does not count.
        control.send("back".to_owned());
        control.send("after".to_owned());
        wait_for("the clock is back", || control.status().now.step() == 3);
        bms.run_until(9);
        assert_eq!(control.status().held_by, ["BMS"]);
        assert_eq!(bms.wait().map(Moment::step), Some(3));
        bms.run_until(5);
        assert_eq!(bms.wait().map(Moment::step), Some(5));
    });
    let events = [
        "0", "1", "2", "3:keep", "3", "4", "5", "6", "7", "8:back", "3:after", "3", "4",
    ];
    assert_eq!(clock.simulated().summary(), events);
    // The random numbers go back too.
    let mut random = Random::new(7);
    let last = clock.simulated().events.iter().rev().take(2).rev();
    for event in last {
        let expected = random.next_u64();
        assert!(matches!(event, Event::Step { random, .. } if *random == expected));
    }
}

#[test]
fn a_panic_in_a_step_lets_go_of_those_who_wait() {
    struct Broken;
    impl Simulated for Broken {
        type Command = ();
        fn apply(&mut self, _: Moment, _: u64, (): ()) {}
        fn step(&mut self, _: Moment, _: &mut Random) {
            panic!("this step is broken on purpose");
        }
    }

    let mut clock = Clock::new(Broken, monday(), 1);
    let control = clock.control();
    control.set_mode(Mode::Batch);
    let hold = control.hold("BMS");
    hold.run_until(5);
    let run = thread::spawn(move || clock.run());
    assert_eq!(hold.wait(), None);
    assert!(run.join().is_err());
}

#[test]
fn commands_from_a_holder_arrive_at_the_same_steps_in_every_run() {
    let run = || {
        let (mut clock, control) = clock(Mode::Batch, Log::default());
        let hold = control.hold("BMS");
        thread::scope(|scope| {
            scope.spawn(|| {
                while let Some(now) = hold.wait() {
                    control.send(format!("a{}", now.step()));
                    control.send(format!("b{}", now.step()));
                    hold.run_until(now.step() + 7);
                }
            });
            clock.run_until(2_000);
            control.stop();
        });
        clock.simulated().events.clone()
    };

    let events = run();
    assert_eq!(events, run());
    let commands = events.iter().filter_map(|event| match event {
        Event::Command { at_step, text, .. } => Some((*at_step, text.clone())),
        Event::Step { .. } => None,
    });
    let expected = (0..2_000)
        .step_by(7)
        .flat_map(|step| [(step, format!("a{step}")), (step, format!("b{step}"))]);
    assert!(commands.eq(expected));
}

// Simulated date and time.

#[test]
fn date_time_and_weekday_follow_the_steps() {
    let (mut clock, control) = clock(Mode::Batch, Log::default());
    let mut after = |time: Duration| {
        clock.run_until(steps_in(time));
        let now = control.status().now;
        (now.date_time().to_string(), now.weekday())
    };
    let at = |text: &str, weekday| (text.to_owned(), weekday);

    assert_eq!(
        after(Duration::ZERO),
        at("2026-01-12 00:00:00", Weekday::Mon)
    );
    assert_eq!(after(STEP), at("2026-01-12 00:00:00.500", Weekday::Mon));
    assert_eq!(
        after(HOUR * 24 - STEP),
        at("2026-01-12 23:59:59.500", Weekday::Mon)
    );
    assert_eq!(after(HOUR * 24), at("2026-01-13 00:00:00", Weekday::Tue));
    assert_eq!(
        after(HOUR * 24 * 6),
        at("2026-01-18 00:00:00", Weekday::Sun)
    );
}

// Random numbers.

#[test]
fn random_numbers_are_those_of_splitmix64() {
    let mut random = Random::new(1_234_567);
    let numbers = [(); 5].map(|()| random.next_u64());
    // The reference values of Rosetta Code, "Pseudo-random numbers/Splitmix64".
    let expected = [
        6_457_827_717_110_365_317,
        3_203_168_211_198_807_973,
        9_817_491_932_198_370_423,
        4_593_380_528_125_082_431,
        16_408_922_859_458_223_821,
    ];
    assert_eq!(numbers, expected);
}

#[test]
fn random_fractions_fill_the_range_from_0_to_1() {
    let mut random = Random::new(1);
    let numbers = [(); 10_000].map(|()| random.next_f64());
    assert!(numbers.iter().all(|it| (0.0..1.0).contains(it)));
    let mean = numbers.iter().sum::<f64>() / numbers.len() as f64;
    assert!((mean - 0.5).abs() < 0.02, "{mean}");
}

#[test]
fn the_seed_decides_the_random_numbers_of_a_run() {
    let run = |seed| {
        let mut clock = Clock::new(Log::default(), monday(), seed);
        clock.control().set_mode(Mode::Batch);
        clock.run_until(100);
        clock.simulated().events.clone()
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
}

// Batch runs from the command line.

fn run_one_room(days: &str, out: &Path) -> Output {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room");
    Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(["run", folder, "--batch", "--days", days, "--out"])
        .arg(out)
        .output()
        .expect("bsim-core should start")
}

#[test]
fn two_batch_runs_give_the_same_file() {
    let folder = TempDir::new().expect("a temporary folder");
    let [first, second] = ["first.csv", "second.csv"].map(|name| {
        let out = folder.path().join(name);
        let output = run_one_room("2", &out);
        assert!(output.status.success(), "{output:?}");
        std::fs::read_to_string(&out).expect("the file should be written")
    });
    assert_eq!(first, second);

    let lines: Vec<_> = first.lines().collect();
    assert_eq!(lines.len(), 1 + 48 + 1);
    let titles: Vec<_> = lines[0].split(',').collect();
    assert_eq!(titles[0], "time");
    assert!(titles.contains(&"outdoor/temperature [°C]"), "{titles:?}");
    assert!(titles.contains(&"ahu-1/supply-air [°C]"), "{titles:?}");
    assert!(lines[1].starts_with("2026-01-12T00:00:00,"));
    assert!(lines[49].starts_with("2026-01-14T00:00:00,"));
}

#[test]
fn a_batch_run_that_cannot_write_its_file_fails() {
    let folder = TempDir::new().expect("a temporary folder");
    let output = run_one_room("1", &folder.path().join("missing/out.csv"));
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.starts_with("cannot write "), "{text}");
}
