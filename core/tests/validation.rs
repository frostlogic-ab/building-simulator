//! The engine against the reference curves in `validation/reference/`.

#[path = "common/deviations.rs"]
mod deviations;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use deviations::{Deviation, LIMIT, Results};

/// The cases run once for all tests.
static RESULTS: LazyLock<Results> = LazyLock::new(deviations::results);

fn of_part(part: &str) -> Vec<&'static Deviation> {
    let all = RESULTS.deviations.iter();
    all.filter(|it| it.part == part).collect()
}

#[track_caller]
fn assert_follows(part: &str) {
    let deviations = of_part(part);
    assert!(!deviations.is_empty(), "nothing is compared for {part}");
    for it in deviations {
        assert!(it.passes(), "{it:#?}");
        // The largest one leaves out differences that are only rounding.
        assert!(it.average <= it.largest + 1e-6, "{it:#?}");
        // A wider limit needs a reason.
        assert_eq!(it.limit > LIMIT, it.reason.is_some(), "{it:#?}");
    }
}

#[test]
fn the_room_follows_the_reference() {
    assert_follows("Room");
}

#[test]
fn the_wheel_follows_the_reference() {
    assert_follows("Wheel");
}

#[test]
fn the_coil_follows_the_reference() {
    assert_follows("Coil");
}

#[test]
fn the_whole_unit_follows_the_reference() {
    assert_follows("Whole unit");
}

#[test]
fn the_radiator_follows_the_reference() {
    assert_follows("Radiator");
}

#[test]
fn the_substation_follows_the_reference() {
    assert_follows("Substation");
}

#[test]
fn the_whole_floor_follows_the_reference() {
    assert_follows("Whole floor");
}

#[test]
fn with_the_heating_shut_each_room_stays_within_half_a_degree_for_24_hours() {
    let all = RESULTS.deviations.iter();
    let rooms: Vec<_> = all
        .filter(|it| it.curve == "floor-heating-shut.csv")
        .collect();
    assert_eq!(rooms.len(), 2, "{rooms:#?}");
    for room in rooms {
        assert!(room.largest < 0.5, "{room:#?}");
    }
}

/// Spec, section 12, the first point under "Done when".
#[test]
fn with_the_heating_off_the_room_stays_within_half_a_degree_for_48_hours() {
    for curve in ["unit-heating-shut.csv", "unit-stopped.csv"] {
        let mut deviations = RESULTS.deviations.iter();
        let room = deviations.find(|it| it.curve == curve && it.value == "Room air");
        let room = room.expect("the room is compared");
        assert!(room.largest < 0.5, "{room:#?}");
        // tests/slice-1/ shows this.
        println!(
            "measured: at most {:.2} °C from it ({})",
            room.largest,
            room.case.to_lowercase()
        );
    }
}

#[test]
fn every_curve_is_compared() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../validation/reference");
    let files = fs::read_dir(folder).expect("the curves");
    let files = files.map(|it| {
        it.expect("a file")
            .file_name()
            .into_string()
            .expect("a name")
    });
    let compared = RESULTS.deviations.iter().map(|it| it.curve.to_owned());
    assert_eq!(
        compared.collect::<BTreeSet<_>>(),
        files.collect::<BTreeSet<_>>()
    );
}

/// The table in spec section 12.
#[test]
fn switching_things_off_does_what_the_spec_says() {
    let [nothing, heating, unit, heating_and_wheel] = &RESULTS.switched_off[..] else {
        panic!("the table has four rows");
    };
    for room in nothing.engine {
        assert!((room - 21.0).abs() < 0.5, "{nothing:?}");
    }
    assert!(heating.engine[1] < heating.engine[0] - 1.0, "{heating:?}");
    // The air of a unit that runs cools the room faster than the walls do.
    assert!(heating.engine[0] < unit.engine[0] - 2.0, "{heating:?}");
    // Frost protection stops the unit within minutes, so the rest is the same.
    for (one, other) in heating_and_wheel.engine.iter().zip(unit.engine) {
        assert!((one - other).abs() < 0.2, "{heating_and_wheel:?}");
    }
    let stopped = RESULTS.switched_off.iter();
    let stopped: Vec<_> = stopped.map(|it| it.frost_protection_stopped_it).collect();
    assert_eq!(stopped, [false, false, false, true]);
}

#[test]
fn the_published_deviations_are_those_of_the_engine() {
    let published = fs::read_to_string(deviations::published()).unwrap_or_default();
    let problems = deviations::problems(&RESULTS, &published);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_number_changed_by_hand_is_noticed() {
    let text = deviations::text(&RESULTS);
    assert_eq!(deviations::problems(&RESULTS, &text), Vec::<String>::new());
    let digits = text.char_indices().filter(|(_, it)| it.is_ascii_digit());
    for (at, digit) in digits {
        let other = if digit == '9' { "8" } else { "9" };
        let mut changed = text.clone();
        changed.replace_range(at..=at, other);
        let problems = deviations::problems(&RESULTS, &changed);
        assert_eq!(problems.len(), 1, "{digit} at {at}");
        assert!(problems[0].contains("is out of date"), "{problems:?}");
    }
}
