//! The room model against ASHRAE 140, the second proof in spec section 6.
//!
//! The yearly cases are left out of a plain `cargo test`. Run them with
//! `cargo test -p bsim-core --release --test ashrae140 -- --include-ignored`.

#[path = "common/ashrae140.rs"]
mod ashrae140;

use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::thread;

use ashrae140::{CASES, Case, Compared, Hour, LONG_STEP};
use bsim_core::clock::STEP;

/// The years run once for all tests.
static RESULTS: LazyLock<Vec<Compared>> = LazyLock::new(ashrae140::results);

#[track_caller]
fn assert_case(case: &str) {
    let values: Vec<_> = RESULTS.iter().filter(|it| it.case == case).collect();
    assert!(!values.is_empty(), "nothing is compared for case {case}");
    for it in values {
        println!("{it:?}");
        assert!(it.passes(), "{it:#?}");
    }
}

#[test]
#[ignore = "runs a year"]
fn case_600_has_light_walls() {
    assert_case("600");
}

#[test]
#[ignore = "runs a year"]
fn case_900_has_heavy_walls() {
    assert_case("900");
}

#[test]
#[ignore = "runs a year"]
fn case_600ff_has_light_walls_and_no_heating_or_cooling() {
    assert_case("600FF");
}

#[test]
#[ignore = "runs a year"]
fn case_900ff_has_heavy_walls_and_no_heating_or_cooling() {
    assert_case("900FF");
}

#[test]
#[ignore = "runs a year"]
fn the_published_results_are_those_of_the_engine() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../validation/deviations.md");
    let published = fs::read_to_string(file).expect("the published results");
    let problems = ashrae140::problems(&RESULTS, &published);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Without this, a year with the long step would prove nothing about the program.
#[test]
fn a_step_of_a_minute_gives_the_same_week_as_the_step_of_the_program() {
    const WEEK: usize = 7 * 24;
    thread::scope(|scope| {
        for case in &CASES {
            scope.spawn(move || {
                let week = |step| -> Vec<Hour> {
                    let mut it = Case::start(case.building, case.has_heating_and_cooling);
                    (0..WEEK).map(|_| it.hour(step)).collect()
                };
                let (short, long) = (week(STEP), week(LONG_STEP));
                let furthest = |of: fn(&Hour) -> f64| {
                    let both = short.iter().zip(&long);
                    both.map(|(one, other)| (of(one) - of(other)).abs())
                        .fold(0.0, f64::max)
                };
                let sum = |hours: &[Hour], of: fn(&Hour) -> f64| -> f64 {
                    hours.iter().map(of).sum::<f64>() / 1000.0
                };
                let name = case.name;
                let air = furthest(|it| it.air);
                println!("case {name}: the air is at most {air:.3} °C apart");
                assert!(air < 0.1, "case {name}: {air} °C");
                for of in [|it: &Hour| it.heating, |it: &Hour| it.cooling] {
                    let power = furthest(of);
                    let (one, other) = (sum(&short, of), sum(&long, of));
                    println!(
                        "case {name}: {one:.3} and {other:.3} kWh, at most {power:.1} W apart"
                    );
                    assert!(power < 25.0, "case {name}: {power} W");
                    assert!((one - other).abs() <= 0.005 * one, "case {name}");
                }
            });
        }
    });
}
