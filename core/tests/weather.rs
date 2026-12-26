//! Real weather: the years that come with the program, the switch between by hand and
//! real, and the weather station on the network.

mod common;

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::weather::RealWeather;
use bsim_core::model::{Building, Id, file, values::Value};
use bsim_core::physics::weather::{Weather, WeatherYear, years};
use bsim_core::points::{Change, PointId, Refused, What};
use bsim_core::protocols::modbus::Modbus;
use bsim_core::protocols::{Place, Servers};
use bsim_core::simulation::{Command, Request, Simulation};
use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use common::assert_balance;
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio_modbus::client::sync::{Reader, tcp};

const STOCKHOLM: &str = "stockholm-2019";
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
/// How long the switch between by hand and real takes.
const SWITCH: Duration = Duration::from_secs(600);

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn point(text: &str) -> PointId {
    text.parse().expect("a point")
}

fn outdoors() -> PointId {
    point("outdoor/temperature")
}

fn day(text: &str) -> NaiveDate {
    text.parse().expect("a date")
}

fn time(text: &str) -> NaiveDateTime {
    text.parse().expect("a time")
}

fn stockholm() -> &'static WeatherYear {
    &years()[&id(STOCKHOLM)]
}

fn file_of(year: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/weather");
    fs::read_to_string(path.join(format!("{year}.csv"))).expect("the file of the year")
}

/// Everything but the time. The first seven are in the file.
fn values(weather: &Weather) -> [f64; 9] {
    [
        weather.temperature,
        weather.humidity,
        weather.wind_speed,
        weather.global_sun,
        weather.direct_sun,
        weather.diffuse_sun,
        weather.precipitation,
        weather.clouds,
        weather.snow_depth,
    ]
}

// The file.

#[test]
fn every_hour_of_the_year_is_read_without_a_gap() {
    assert!(!years().is_empty());
    for (id, year) in years() {
        let text = file_of(id.as_str());
        let mut expected = year.first_day().and_hms_opt(0, 0, 0).expect("midnight");
        let rows = text.lines().filter(|it| !it.starts_with('#')).skip(1);
        for row in rows {
            let (at, numbers) = row.split_once(',').expect("a time and values");
            assert_eq!(at, expected.format("%Y-%m-%dT%H:%M").to_string());
            let numbers: Vec<f64> = numbers.split(',').map(|it| it.parse().unwrap()).collect();
            let weather = year.at(expected);
            assert_eq!(&values(&weather)[..7], numbers, "{id} at {at}");
            assert_eq!(weather.time, expected);
            expected += TimeDelta::hours(1);
        }
        let end = year.last_day() + TimeDelta::days(1);
        assert_eq!(expected.date(), end, "{id} must have the whole year");
        assert_eq!((end - year.first_day()).num_days(), 365);
    }
}

#[test]
fn the_year_is_like_one_in_stockholm() {
    let year = stockholm();
    assert_eq!(year.place(), "Stockholm");
    assert!((year.latitude() - 59.34).abs() < 0.1 && (year.longitude() - 18.05).abs() < 0.1);
    let mean = |month: u32| {
        let hours = (0..28 * 24).map(|hour| {
            let first = NaiveDate::from_ymd_opt(2019, month, 1).unwrap();
            let at = first.and_hms_opt(0, 0, 0).unwrap() + TimeDelta::hours(hour);
            year.at(at).temperature
        });
        hours.sum::<f64>() / f64::from(28 * 24)
    };
    let (january, july) = (mean(1), mean(7));
    assert!((-5.0..1.0).contains(&january), "{january}");
    assert!((15.0..22.0).contains(&july), "{july}");
    // The hours are in local standard time, or the sun would be at its highest at another one.
    let sun = |hour: u32| {
        let days = (0..365).map(|it| year.first_day() + TimeDelta::days(it));
        days.map(|it| year.at(it.and_hms_opt(hour, 0, 0).unwrap()).global_sun)
            .sum::<f64>()
    };
    let highest = (0..24).max_by(|a, b| sun(*a).total_cmp(&sun(*b)));
    assert_eq!(highest, Some(12));
}

#[test]
fn the_values_are_smooth_between_the_hours() {
    let year = stockholm();
    const STEPS: i32 = 60;
    for hour in 0..365 * 24 {
        let from = year.first_day().and_hms_opt(0, 0, 0).unwrap() + TimeDelta::hours(hour);
        let to = from + TimeDelta::hours(1);
        let (first, last) = (values(&year.at(from)), values(&year.at(to)));
        let mut before = first;
        for minute in 1..=STEPS {
            let now = values(&year.at(from + TimeDelta::minutes(minute.into())));
            for (column, &value) in now.iter().enumerate() {
                let (low, high) = (
                    first[column].min(last[column]),
                    first[column].max(last[column]),
                );
                assert!((low..=high).contains(&value), "{from}, {column}: {value}");
                // At most three times as steep as a straight line.
                let most = 3.0 * (high - low) / f64::from(STEPS) + 1e-9;
                assert!((value - before[column]).abs() <= most, "{from}, {column}");
            }
            before = now;
        }
    }
}

#[test]
fn snow_lies_when_it_did_in_reality() {
    // What SMHI measured in the mornings at Stockholm-Observatoriekullen.
    let depth = |date: NaiveDate| {
        stockholm()
            .at(date.and_hms_opt(7, 0, 0).unwrap())
            .snow_depth
    };
    for date in day("2019-01-15").iter_days().take(30) {
        assert!(depth(date) > 0.5, "{date}: {} cm", depth(date));
    }
    for date in day("2019-04-01").iter_days().take(200) {
        assert_eq!(depth(date), 0.0, "{date}");
    }
    // The deepest snow of the year.
    let deepest = depth(day("2019-02-04"));
    assert!((20.0..38.0).contains(&deepest), "{deepest} cm, not 29");
}

#[test]
fn it_snows_when_it_is_cold_and_rains_when_it_is_warm() {
    let start = stockholm().first_day().and_hms_opt(0, 0, 0).unwrap();
    let year = (0..365 * 24).map(|hour| stockholm().at(start + TimeDelta::hours(hour)));
    let (mut rain, mut snow) = (0.0, 0.0);
    for it in year {
        assert!((it.rain() + it.snowfall() - it.precipitation).abs() < 1e-12);
        assert!(it.rain() >= 0.0 && it.snowfall() >= 0.0);
        if it.temperature >= 2.0 {
            assert_eq!(it.snowfall(), 0.0, "{}", it.time);
        }
        if it.temperature <= 0.0 {
            assert_eq!(it.rain(), 0.0, "{}", it.time);
        }
        rain += it.rain();
        snow += it.snowfall();
    }
    assert!((400.0..650.0).contains(&rain), "{rain} mm");
    assert!((40.0..200.0).contains(&snow), "{snow} mm");
}

#[test]
fn clouds_are_what_is_missing_of_the_sun() {
    let at = |text| stockholm().at(time(text));
    let start = stockholm().first_day().and_hms_opt(12, 0, 0).unwrap();
    let noons = (0..365).map(|day| stockholm().at(start + TimeDelta::days(day)));
    let summer = noons.filter(|it| (5..=8).contains(&chrono::Datelike::month(&it.time)));
    let (mut clear, mut covered) = (0, 0);
    for it in summer {
        if it.direct_sun > 800.0 {
            assert!(it.clouds < 20.0 || it.precipitation >= 0.2, "{it:?}");
            clear += 1;
        } else if it.direct_sun < 10.0 {
            assert!(it.clouds > 95.0, "{it:?}");
            covered += 1;
        }
    }
    assert!(clear >= 20 && covered >= 5, "{clear} and {covered}");
    // At night they change from what they were in the evening to what they are in the morning.
    let night = at("2019-07-23T00:00:00").clouds;
    assert!((0.0..=100.0).contains(&night));
}

#[test]
fn a_file_without_precipitation_is_dry() {
    let text = file_of(STOCKHOLM);
    let dry = text.lines().map(|line| match line.rsplit_once(',') {
        Some((rest, _)) if !line.starts_with('#') => rest,
        _ => line,
    });
    let year = WeatherYear::read(&dry.collect::<Vec<_>>().join("\n")).expect("it is valid");
    let there = values(&year.at(time("2019-02-04T07:00:00")));
    let real = values(&stockholm().at(time("2019-02-04T07:00:00")));
    assert_eq!(there[..6], real[..6]);
    assert_eq!((there[6], there[8]), (0.0, 0.0));
}

#[test]
fn the_slope_does_not_jump_at_an_hour() {
    let year = stockholm();
    let second = |at: NaiveDateTime| {
        let value = |seconds| year.at(at + TimeDelta::seconds(seconds)).temperature;
        (value(0) - value(-1), value(1) - value(0))
    };
    for hour in 1..365 * 24 {
        let at = year.first_day().and_hms_opt(0, 0, 0).unwrap() + TimeDelta::hours(hour);
        let (before, after) = second(at);
        // In °C for each second. A straight line would jump by up to 0.002.
        assert!((after - before).abs() < 1e-5, "{at}: {before} and {after}");
    }
}

#[test]
fn after_the_last_hour_the_year_begins_again() {
    let year = stockholm();
    assert_eq!(
        year.at(time("2020-01-01T00:00:00")),
        year.at(time("2019-01-01T00:00:00"))
    );
    assert_eq!(
        year.at(time("2018-12-31T23:30:00")),
        year.at(time("2019-12-31T23:30:00"))
    );
    assert_eq!(year.same_day(day("2024-02-29")), day("2019-02-28"));
    assert_eq!(year.same_day(day("2026-07-22")), day("2019-07-22"));
}

#[test]
fn a_file_with_a_mistake_is_refused() {
    let good = file_of(STOCKHOLM);
    assert!(WeatherYear::read(&good).is_ok());
    let without = |part: &str| {
        let lines = good.lines().filter(|it| !it.starts_with(part));
        lines.collect::<Vec<_>>().join("\n")
    };
    for (text, expected) in [
        (
            without("2019-03-05T07:00"),
            "must be for 2019-03-05 07:00:00, not",
        ),
        (without("2019-12-31T23:00"), "not 8759 hours"),
        (without("2019-01-01T00:00"), "not 8759 hours"),
        (without("# credit"), "# credit"),
        (without("# licence"), "# licence"),
        (without("# source"), "# source"),
        (without("time,"), "the columns must be time,temperature_c"),
        (
            good.replace("2019-01-01T01:00,4.9", "2019-01-01T01:00,"),
            "line 13: temperature_c is not a number",
        ),
        (
            good.replace("2019-01-01T01:00,4.9", "2019-01-01T01:00,-999"),
            "line 13: temperature_c must be from -50 to 50",
        ),
        (good.replace("T01:00,4.9", "T01:00,1,4.9"), "too many"),
    ] {
        let problem = WeatherYear::read(&text).expect_err(expected);
        assert!(problem.contains(expected), "{expected}: {problem}");
    }
}

// In a building.

/// `one-room` with these changes in its files.
fn folder_with(change: impl Fn(&str, &mut Json)) -> TempDir {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    let folder = TempDir::new().expect("a temporary folder");
    for name in [
        "building",
        "constructions",
        "rooms",
        "equipment",
        "connections",
    ] {
        let file = format!("{name}.json");
        let text = fs::read_to_string(from.join(&file)).expect("a file");
        let mut json = serde_json::from_str(&text).expect("JSON");
        change(name, &mut json);
        fs::write(folder.path().join(file), json.to_string()).expect("a file");
    }
    folder
}

fn one_room() -> Building {
    file::load(folder_with(|_, _| {}).path(), &library()).expect("one-room should be valid")
}

fn real(from: &str) -> RealWeather {
    RealWeather {
        year: id(STOCKHOLM),
        from: day(from),
        since: None,
    }
}

fn one_room_in(from: &str) -> Clock<Simulation> {
    let building = one_room()
        .with_weather(real(from))
        .expect("there is such weather");
    batch(building)
}

fn batch(building: Building) -> Clock<Simulation> {
    let clock = Simulation::start(building);
    clock.control().set_mode(Mode::Batch);
    clock
}

fn run_for(clock: &mut Clock<Simulation>, time: Duration) {
    let now = clock.control().status().now.step();
    clock.run_until(now + steps_in(time));
}

/// Makes a change, and takes no step.
fn change(clock: &mut Clock<Simulation>, command: Command) -> Result<(), Refused> {
    let (send, answer) = std::sync::mpsc::channel();
    let answered = Box::new(move |outcome| send.send(outcome).expect("the test listens"));
    clock.control().send(Request::Change(command, answered));
    let now = clock.control().status().now.step();
    clock.run_until(now + 1);
    answer.try_recv().expect("an answer")
}

fn temperature(clock: &Clock<Simulation>) -> f64 {
    let values = clock.simulated().points().values(&outdoors());
    match values.and_then(|it| it.true_value) {
        Some(Value::Number(temperature)) => temperature,
        other => panic!("{other:?}"),
    }
}

fn by_hand(temperature: f64) -> Command {
    Command::ChangePhysically {
        point: outdoors(),
        value: Value::Number(temperature),
    }
}

fn use_weather(from: &str) -> Command {
    Command::UseWeather {
        year: id(STOCKHOLM),
        from: Some(day(from)),
    }
}

/// Makes a change, runs until the switch is over, and checks that the temperature never
/// jumped and that it took its time. Returns the temperature then.
#[track_caller]
fn assert_moves(clock: &mut Clock<Simulation>, command: Command) -> f64 {
    let first = temperature(clock);
    let mut all = vec![first];
    change(clock, command).expect("accepted");
    all.push(temperature(clock));
    while all.len() <= steps_in(SWITCH) as usize + 1 {
        run_for(clock, Duration::from_millis(500));
        all.push(temperature(clock));
    }
    let last = *all.last().expect("a temperature");
    let whole = (last - first).abs();
    assert!(whole > 3.0, "from {first} to {last} is too little to tell");
    // At the steepest, it is one and a half times as steep as a straight line.
    let most = 2.0 * whole / steps_in(SWITCH) as f64;
    for (step, pair) in all.windows(2).enumerate() {
        let jump = (pair[1] - pair[0]).abs();
        assert!(jump <= most, "step {step}: from {} to {}", pair[0], pair[1]);
    }
    let middle = all[all.len() / 2];
    let share = (middle - first) / (last - first);
    assert!((0.4..0.6).contains(&share), "{share} in the middle");
    last
}

#[test]
fn the_building_follows_the_weather_of_the_chosen_day() {
    let mut clock = one_room_in("2019-07-22");
    for hour in 0..30 {
        let expected = stockholm().at(time("2019-07-22T00:00:00") + TimeDelta::hours(hour));
        // A step uses the weather from when it begins.
        run_for(&mut clock, Duration::from_millis(500));
        assert_eq!(temperature(&clock), expected.temperature, "hour {hour}");
        run_for(&mut clock, HOUR - Duration::from_millis(500));
    }
}

#[test]
fn snow_that_is_set_by_hand_follows_the_temperature() {
    let now = |clock: &Clock<Simulation>| *clock.simulated().outdoors().now();
    let mut clock = batch(one_room());
    // Before the first step too.
    assert_eq!(now(&clock).snow_depth, 10.0);
    assert!(now(&clock).snowfall() > 0.0);
    change(&mut clock, by_hand(8.0)).expect("accepted");
    run_for(&mut clock, SWITCH + MINUTE);
    assert_eq!((now(&clock).snow_depth, now(&clock).snowfall()), (0.0, 0.0));

    // The real snow is back with the real weather.
    change(&mut clock, use_weather("2019-02-04")).expect("accepted");
    run_for(&mut clock, SWITCH + MINUTE);
    assert!(now(&clock).snow_depth > 15.0, "{:?}", now(&clock));
    change(&mut clock, by_hand(8.0)).expect("accepted");
    run_for(&mut clock, SWITCH + MINUTE);
    assert_eq!(now(&clock).snow_depth, 0.0);
}

#[test]
fn switching_between_hand_and_real_never_makes_the_temperature_jump() {
    let mut clock = batch(one_room());
    run_for(&mut clock, HOUR);
    assert_eq!(temperature(&clock), -10.0);

    // From by hand to real weather on a warm day.
    let now = assert_moves(&mut clock, use_weather("2019-07-22"));
    assert!((now - 17.0).abs() < 4.0, "{now}");
    // By hand again, which wins for as long as nobody lets go.
    assert_eq!(assert_moves(&mut clock, by_hand(-5.0)), -5.0);
    run_for(&mut clock, 10 * HOUR);
    assert_eq!(temperature(&clock), -5.0);
    // Another temperature by hand, while there is real weather.
    assert_eq!(assert_moves(&mut clock, by_hand(8.0)), 8.0);
    // The real weather has gone on in the meantime.
    let now = assert_moves(&mut clock, Command::FollowWeather);
    let start = clock.simulated().building().start();
    let passed = clock.control().status().now.date_time() - start;
    let real = stockholm().at(time("2019-07-22T00:00:00") + passed);
    assert!((now - real.temperature).abs() < 0.01, "{now} and {real:?}");
    // Other real weather.
    assert_moves(&mut clock, use_weather("2019-01-21"));
}

#[test]
fn a_change_in_the_middle_of_a_switch_does_not_jump_either() {
    let mut clock = batch(one_room());
    change(&mut clock, use_weather("2019-07-22")).expect("accepted");
    run_for(&mut clock, SWITCH / 2);
    let between = temperature(&clock);
    assert!((0.0..8.0).contains(&between), "{between}");
    assert_eq!(assert_moves(&mut clock, by_hand(-20.0)), -20.0);

    // Taking back the real weather leaves only by hand, and that takes its time too.
    change(&mut clock, Command::Undo).expect("undone");
    run_for(&mut clock, SWITCH / 2);
    let between = temperature(&clock);
    change(&mut clock, Command::Undo).expect("undone");
    assert!((temperature(&clock) - between).abs() < 0.1);
    run_for(&mut clock, SWITCH / 2);
    change(&mut clock, by_hand(20.0)).expect("accepted");
    assert!(temperature(&clock) < 15.0);
    run_for(&mut clock, SWITCH);
    assert_eq!(temperature(&clock), 20.0);
}

#[test]
fn undoing_a_choice_of_weather_never_makes_the_temperature_jump() {
    let mut clock = batch(one_room());
    // Each of these waits until the switch before it is over.
    assert_moves(&mut clock, use_weather("2019-07-22"));
    assert_moves(&mut clock, use_weather("2019-01-21"));
    assert_moves(&mut clock, by_hand(12.0));
    assert_moves(&mut clock, Command::FollowWeather);
    run_for(&mut clock, SWITCH);

    assert_eq!(assert_moves(&mut clock, Command::Undo), 12.0);
    assert_moves(&mut clock, Command::Undo);
    let july = assert_moves(&mut clock, Command::Undo);
    assert!(july > 10.0, "{july}");
    assert_eq!(assert_moves(&mut clock, Command::Undo), -10.0);
    assert_eq!(clock.simulated().building().weather(), None);
}

#[test]
fn the_rest_of_the_weather_does_not_jump_either() {
    let building = one_room_with_a_station(None);
    let mut clock = batch(building);
    let feels = |clock: &Clock<Simulation>| {
        STATION.map(|(name, _)| {
            let values = clock.simulated().points().values(&station_point(name));
            match values.and_then(|it| it.true_value) {
                Some(Value::Number(number)) => number,
                other => panic!("{name}: {other:?}"),
            }
        })
    };
    // At noon there is sun, wind and drier air.
    run_for(&mut clock, 12 * HOUR);
    for command in [use_weather("2019-07-26"), Command::Undo] {
        let first = feels(&clock);
        let mut all = vec![first];
        change(&mut clock, command.clone()).expect("accepted");
        all.push(feels(&clock));
        for _ in 0..steps_in(SWITCH) {
            run_for(&mut clock, Duration::from_millis(500));
            all.push(feels(&clock));
        }
        let last = all[all.len() - 1];
        for (column, (name, _)) in STATION.iter().enumerate() {
            let whole = (last[column] - first[column]).abs();
            assert!(whole > 1.0, "{command:?}, {name}: too little to tell");
            let most = 2.0 * whole / steps_in(SWITCH) as f64;
            for (step, pair) in all.windows(2).enumerate() {
                let jump = (pair[1][column] - pair[0][column]).abs();
                assert!(jump <= most, "{command:?}, {name}, step {step}: {jump}");
            }
        }
        run_for(&mut clock, SWITCH);
    }
}

#[test]
fn another_day_does_not_let_go_of_a_temperature_by_hand() {
    let mut clock = batch(one_room());
    assert_moves(&mut clock, use_weather("2019-07-22"));
    assert_eq!(assert_moves(&mut clock, by_hand(-25.0)), -25.0);
    let from = |clock: &Clock<Simulation>| {
        let weather = clock.simulated().building().weather();
        weather.expect("there is real weather").from
    };
    for (command, day_of) in [
        (use_weather("2019-01-21"), "2019-01-21"),
        (Command::Undo, "2019-07-22"),
        (use_weather("2019-01-21"), "2019-01-21"),
    ] {
        change(&mut clock, command).expect("accepted");
        assert_eq!(from(&clock), day(day_of));
        for _ in 0..30 {
            assert_eq!(temperature(&clock), -25.0);
            run_for(&mut clock, MINUTE);
        }
    }
    // Only this lets go, and then the new day counts.
    let now = assert_moves(&mut clock, Command::FollowWeather);
    assert!((-10.0..0.0).contains(&now), "{now}");
}

#[test]
fn without_real_weather_a_temperature_by_hand_is_there_at_once() {
    let mut clock = batch(one_room());
    change(&mut clock, by_hand(3.0)).expect("accepted");
    assert_eq!(temperature(&clock), 3.0);
    let refused = change(&mut clock, Command::FollowWeather);
    assert_eq!(refused, Err(Refused::NoRealWeather));
}

#[test]
fn every_choice_of_weather_can_be_undone() {
    let mut clock = batch(one_room());
    let weather = |clock: &Clock<Simulation>| clock.simulated().building().weather().cloned();
    let settle = |clock: &mut Clock<Simulation>| run_for(clock, 2 * SWITCH);
    let listed = |clock: &Clock<Simulation>| {
        let last = clock.simulated().points().activity().last().cloned();
        last.expect("a change")
    };

    change(&mut clock, use_weather("2019-07-22")).expect("accepted");
    settle(&mut clock);
    let chosen = weather(&clock);
    assert_eq!(chosen.as_ref().map(|it| it.from), Some(day("2019-07-22")));
    // The same as now, but by hand.
    let now = temperature(&clock);
    change(&mut clock, by_hand(now)).expect("accepted");
    assert!(
        matches!(listed(&clock).what, What::Point { change: Change::Hand, new, .. } if new == Value::Number(now))
    );
    settle(&mut clock);
    assert_eq!(temperature(&clock), now);
    change(&mut clock, Command::FollowWeather).expect("accepted");
    assert_eq!(weather(&clock), chosen);
    assert!(matches!(
        listed(&clock).what,
        What::Point {
            change: Change::Auto,
            ..
        }
    ));

    change(&mut clock, Command::Undo).expect("undone");
    assert!(listed(&clock).is_undo);
    settle(&mut clock);
    assert_eq!(temperature(&clock), now);
    change(&mut clock, Command::Undo).expect("undone");
    settle(&mut clock);
    assert_ne!(temperature(&clock), now);
    assert_eq!(weather(&clock), chosen);
    change(&mut clock, Command::Undo).expect("undone");
    settle(&mut clock);
    assert_eq!(weather(&clock), None);
    assert_eq!(temperature(&clock), -10.0);
    assert_eq!(
        change(&mut clock, Command::Undo),
        Err(Refused::NothingToUndo)
    );
}

#[test]
fn without_a_day_the_weather_is_that_of_the_same_date() {
    let mut clock = batch(one_room());
    let same = Command::UseWeather {
        year: id(STOCKHOLM),
        from: None,
    };
    change(&mut clock, same).expect("accepted");
    let weather = clock.simulated().building().weather().cloned();
    assert_eq!(weather.map(|it| it.from), Some(day("2019-01-12")));
}

#[test]
fn weather_that_does_not_exist_is_refused() {
    let mut clock = batch(one_room());
    for (year, from, expected) in [
        ("atlantis-2019", "2019-01-01", "Known: stockholm-2019"),
        (
            STOCKHOLM,
            "2020-01-01",
            "must be from 2019-01-01 to 2019-12-31",
        ),
    ] {
        let command = Command::UseWeather {
            year: id(year),
            from: Some(day(from)),
        };
        let refused = change(&mut clock, command).expect_err(expected);
        assert!(refused.to_string().contains(expected), "{refused}");
    }
}

#[test]
fn the_building_file_can_have_real_weather() {
    let with = |weather: Json| {
        folder_with(|name, json| {
            if name == "building" {
                json["weather"] = weather.clone();
            }
        })
    };
    let folder = with(json!({ "year": STOCKHOLM, "from": "2019-07-22", "since": "2026-01-11" }));
    let building = file::load(folder.path(), &library()).expect("a valid building");
    let clock = batch(building.clone());
    // The run starts on the day after `since`.
    let expected = stockholm().at(time("2019-07-23T00:00:00"));
    assert_eq!(temperature(&clock), expected.temperature);

    let saved = TempDir::new().expect("a folder");
    file::save(&building, saved.path()).expect("saved");
    assert_eq!(file::load(saved.path(), &library()), Ok(building));

    for (field, weather) in [
        (
            "weather.year",
            json!({ "year": "atlantis-2019", "from": "2019-07-22" }),
        ),
        (
            "weather.from",
            json!({ "year": STOCKHOLM, "from": "2026-07-22" }),
        ),
        (
            "weather.since",
            json!({ "year": STOCKHOLM, "from": "2019-07-22", "since": "9999-01-01" }),
        ),
    ] {
        let problems = file::load(with(weather).path(), &library()).expect_err(field);
        assert_eq!(problems[0].field, field);
    }
}

#[test]
fn the_heat_adds_up_in_real_weather() {
    for from in ["2019-01-21", "2019-07-22"] {
        assert_balance(&mut one_room_in(from), 6 * HOUR);
    }
}

// The weather station.

/// Its points, with what the file says for 13:00 on the hot day, 26 July, and some room
/// for the error of each sensor.
const STATION: [(&str, (f64, f64)); 4] = [
    ("outdoor-temperature", (29.4, 0.5)),
    ("outdoor-humidity", (44.0, 3.0)),
    ("wind-speed", (4.0, 0.6)),
    ("sun", (671.0, 10.0)),
];

fn station_point(name: &str) -> PointId {
    point(&format!("weather-station-1/{name}"))
}

/// `one-room` with a weather station, and real weather from this day.
fn one_room_with_a_station(from: Option<&str>) -> Building {
    let folder = folder_with(|name, json| match (name, from) {
        ("building", Some(from)) => json["weather"] = json!({ "year": STOCKHOLM, "from": from }),
        ("equipment", _) => {
            let list = json["equipment"].as_array_mut().expect("a list");
            list.push(json!({
                "id": "weather-station-1",
                "name": "Weather station",
                "type": "weather-station",
                "position": { "x_m": 2, "y_m": 2, "z_m": 3.3 },
            }));
        }
        ("connections", _) => {
            let list = json["connections"].as_array_mut().expect("a list");
            let mut cables = list.iter().filter(|it| it["id"] == "ahu-1-cable");
            let mut cable = cables.next().expect("a cable").clone();
            cable["id"] = json!("weather-station-1-cable");
            cable["to"]["id"] = json!("weather-station-1");
            list.push(cable);
        }
        _ => {}
    });
    file::load(folder.path(), &library()).expect("a valid building")
}

#[test]
fn the_weather_station_can_be_read_over_modbus() {
    let mut clock = batch(one_room_with_a_station(Some("2019-07-26")));
    // The hot day at 13:00.
    run_for(&mut clock, 13 * HOUR + MINUTE);
    let control = clock.control();
    control.set_mode(Mode::Paused);
    let modbus = Modbus::new(0);
    let servers = Servers::start(&[&modbus], clock.simulated(), control.clone());
    let servers = servers.expect("the servers should start");
    let mut lists = servers.address_lists().iter();
    let station = lists.find(|it| it.device.as_str() == "weather-station-1");
    let station = station.expect("the station is on the network").clone();
    let clock = thread::spawn(move || {
        clock.run();
        drop(servers);
    });

    let address = SocketAddr::from((station.host, station.port));
    let mut client = tcp::connect(address).expect("a connection");
    let mut read = |name: &str| {
        let mut points = station.points.iter();
        let point = points.find(|it| it.point.as_str() == name).expect(name);
        let Place::Register { address, scale, .. } = point.place else {
            panic!("{name} is not a register");
        };
        let registers = client.read_input_registers(address, 1);
        let registers = registers.expect("a connection").expect("a value");
        f64::from(registers[0].cast_signed()) * scale
    };
    for (name, (expected, room)) in STATION {
        let measured = read(name);
        let wrong = (measured - expected).abs();
        assert!(wrong <= room, "{name}: {measured} is not {expected}");
    }

    control.stop();
    clock.join().expect("the clock ends");
}
