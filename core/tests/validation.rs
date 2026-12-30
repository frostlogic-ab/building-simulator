//! The engine against the reference curves in `validation/reference/`.

#[path = "common/deviations.rs"]
mod deviations;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use bsim_core::equipment::library;
use deviations::coverage;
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
fn the_cooling_follows_the_reference() {
    for part in [
        "Chilled beam",
        "Cooling coil",
        "Dry cooler",
        "Cold water tank",
    ] {
        assert_follows(part);
    }
}

#[test]
fn the_refrigeration_is_as_near_to_published_data_as_it_says() {
    let problems = RESULTS.refrigeration.problems();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_whole_chiller_is_compared_at_six_operating_points_and_more() {
    let points = &RESULTS.refrigeration.chillers;
    let is_compared = |it: &&_| {
        let it: &deviations::refrigeration::OperatingPoint = it;
        let power = it.power.expect("every machine has its electricity");
        assert!(!power.is_given && power.difference().is_finite(), "{it:?}");
        !it.cooling.is_given
    };
    // The size of each machine follows from one of its points. The cooling there is given.
    let free = points.iter().filter(is_compared).count();
    assert!(points.len() >= 12 && free >= 6, "{free} of {points:#?}");
    for it in points.iter().filter(|it| it.cooling.is_given) {
        assert!(it.cooling.difference().abs() < 0.01, "{it:?}");
    }
}

/// Refrigerant is drawn, compressed and paid for as in a data sheet, or the comparison says
/// nothing.
#[test]
fn the_compressors_are_compared_over_all_of_their_work() {
    let points = &RESULTS.refrigeration.compressors;
    let machines: BTreeSet<_> = points.iter().map(|it| &it.machine).collect();
    assert_eq!(machines.len(), 3);
    assert!(points.iter().filter(|it| it.power.is_some()).count() >= 6);
}

/// The types that came with the cooling. Each has a row, with a number or "not validated".
#[test]
fn every_new_part_of_the_cooling_has_a_row() {
    const TYPES: [&str; 11] = [
        "buffer-tank",
        "chilled-beam",
        "chiller",
        "cold-water-pump",
        "dry-cooler",
        "evaporator",
        "refrigeration-plant",
        "room-cooler",
        "server-rack",
        "vav-damper",
        "vav-extract-damper",
    ];
    let library = library();
    let rows = coverage::rows(&RESULTS);
    let names = TYPES.map(|id| {
        let mut types = library.iter();
        let (_, found) = types.find(|(it, _)| it.as_str() == id).expect("the type");
        found.name.clone()
    });
    let parts = ["Compressor", "Frost", "Defrost"].map(str::to_owned);
    for name in names.iter().chain(&parts) {
        assert!(rows.iter().any(|it| it.part == name), "{name} has no row");
    }
    for row in rows {
        let has_number = row.result.contains(|it: char| it.is_ascii_digit());
        let is_open = row.result.starts_with(coverage::NOT_VALIDATED);
        assert!(has_number || is_open, "{}: {}", row.part, row.result);
        assert_eq!(row.compared_with.is_none(), is_open, "{}", row.part);
    }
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
