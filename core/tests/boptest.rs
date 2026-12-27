//! A whole building against one of BOPTEST, the third proof in spec section 6.
//!
//! The runs of three weeks are left out of a plain `cargo test`. Run them with
//! `cargo test -p bsim-core --release --test boptest -- --include-ignored`.

#[path = "common/boptest.rs"]
mod boptest;

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use boptest::{PERIODS, Period, Results};

/// The periods run once for all tests.
static RESULTS: LazyLock<Results> = LazyLock::new(boptest::results);

#[track_caller]
fn assert_follows(period: Period) {
    let values = RESULTS.compared.iter();
    let values: Vec<_> = values.filter(|it| it.period == period.name).collect();
    assert_eq!(values.len(), 8, "not every limit is checked");
    for it in values {
        println!("{it:?}");
        assert!(it.passes(), "{it:#?}");
    }
}

#[test]
#[ignore = "runs three weeks"]
fn the_building_follows_the_reference_on_typical_heating_days() {
    assert_follows(PERIODS[0]);
}

#[test]
#[ignore = "runs three weeks"]
fn the_building_follows_the_reference_on_peak_heating_days() {
    assert_follows(PERIODS[1]);
}

#[test]
#[ignore = "runs three weeks"]
fn the_published_results_are_those_of_the_engine() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../validation/deviations.md");
    let published = fs::read_to_string(file).expect("the published results");
    let problems = boptest::problems(&RESULTS, &published);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// So that a plain `cargo test` notices a building that no longer loads or runs.
#[test]
fn the_first_hours_follow_the_reference() {
    for period in PERIODS {
        let furthest = boptest::first_hours(period, 3.0);
        println!("{}: at most {furthest:.2} °C", period.name);
        assert!(furthest < 0.5, "{}: {furthest} °C", period.name);
    }
}
