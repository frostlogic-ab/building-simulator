//! What is checked of the cooling and the refrigeration, part by part, and what is not.

use std::fmt::Write as _;

use super::refrigeration::Spread;
use super::{Deviation, Results};

pub const NOT_VALIDATED: &str = "**Not validated**";

/// One row: the part, what it is compared with, and how far off it is.
pub struct Row {
    pub part: &'static str,
    /// `None` when there is nothing to compare it with.
    pub compared_with: Option<&'static str>,
    pub result: String,
}

/// Every part that came with the cooling. An equipment type has the name that it has in the app.
pub fn rows(results: &Results) -> Vec<Row> {
    let compared = |part, compared_with, result| Row {
        part,
        compared_with: Some(compared_with),
        result,
    };
    let nothing = |part, why: &str| Row {
        part,
        compared_with: None,
        result: format!("{NOT_VALIDATED}. {why}"),
    };
    let curves = |part: &str| {
        let of_part = results.deviations.iter().filter(|it| it.part == part);
        of_part.collect::<Vec<_>>()
    };
    let largest = |of_part: &[&Deviation]| {
        let largest = of_part.iter().map(|it| it.largest).fold(0.0, f64::max);
        format!("{largest:.2} °C")
    };
    let coil = curves("Cooling coil");
    let (humid, dry): (Vec<_>, Vec<_>) = coil.iter().partition(|it| it.curve.contains("humid"));
    let percent = |Spread { largest, average }: Spread| {
        format!("at most {largest:.1}%, {average:.1}% on average")
    };
    let of = &results.refrigeration;
    vec![
        compared(
            "Properties of propane",
            "CoolProp, which the table is made with (`core/tests/refrigerant.rs`)",
            "At most 0.5%".to_owned(),
        ),
        compared(
            "Compressor",
            "Data sheets of three propane compressors",
            format!(
                "Cooling {}. Electricity {}",
                percent(of.compressor_cooling()),
                percent(of.compressor_power())
            ),
        ),
        compared(
            "Chiller",
            "Published data of six propane machines",
            format!(
                "Electricity {}. Cooling {}",
                percent(of.chiller_power()),
                percent(of.chiller_cooling())
            ),
        ),
        nothing(
            "Plate evaporator and condenser",
            "Only as a part of the chiller, where they are too small",
        ),
        nothing(
            "Expansion valve and receiver",
            "Only as a part of the chiller, which has settled",
        ),
        nothing(
            "Refrigeration plant",
            "Its compressors are like the small ones above. Its condenser and the whole plant have not been compared",
        ),
        nothing(
            "Evaporator",
            "Without frost, its heat follows from the power that someone gives it",
        ),
        compared(
            "Frost",
            "Measurements of a cooler for cold rooms",
            format!(
                "Heat {}. Thickness {}",
                percent(of.frost_heat()),
                percent(of.frost_thickness())
            ),
        ),
        nothing(
            "Defrost",
            "No open measurements with the heat and the time of a defrost were found",
        ),
        nothing(
            "Goods, and the doors of cold rooms",
            "The walls are those of every room, which are compared",
        ),
        compared(
            "Chilled beam",
            "The Modelica library with the data of TROX DID 632A, from 71% to 129% of its supply air",
            format!("{} in the water back", largest(&curves("Chilled beam"))),
        ),
        nothing(
            "Chilled beam without supply air, and water that settles on it",
            "The share that is left without supply air is an assumption of 35%",
        ),
        compared(
            "Room cooler",
            "Its coil with the Modelica library. Its fan and its control are not validated",
            format!(
                "{} in dry air, and {} in air with 70% relative humidity",
                largest(&dry),
                largest(&humid)
            ),
        ),
        nothing(
            "Server rack",
            "It gives all of its electricity to the room as heat",
        ),
        compared(
            "Cold water tank",
            "The Modelica library",
            format!(
                "{} in the top layer of a tank that stands still for 48 h",
                largest(&curves("Cold water tank"))
            ),
        ),
        compared(
            "Dry cooler",
            "Its coil with the Modelica library. Its fans and their control are not validated",
            largest(&curves("Dry cooler")),
        ),
        nothing(
            "Cold water pump",
            "It is made of the pump and the valves of the heating, whose power has no reference",
        ),
        nothing(
            "Water that settles on a heat recovery wheel",
            "It follows the same law as on the coil of the room cooler, which is compared",
        ),
        nothing(
            "Doors of an entrance",
            "They follow the equation of de Gids and Phaff (1982), which comes from measurements at 33 buildings. Others have found it 30% off on average",
        ),
        nothing(
            "Air curtain",
            "What it holds back is a number from the linked design, at the lower end of what the ASHRAE Handbook gives",
        ),
        nothing(
            "Air between the areas of one hall",
            "How much shelves hold back is an assumption. With open cabinets, the aisle is as cool as the lower end of what has been published: see core/tests/entrance.rs",
        ),
        nothing(
            "Supply air damper",
            "Its pressure follows the equation of the library, but there is no curve",
        ),
        nothing("Extract air damper", "As the supply air damper"),
        nothing(
            "CO₂ in the rooms",
            "It follows from the people and the air that passes",
        ),
        nothing(
            "Controllers of all of these",
            "They are our own, and not those of a product",
        ),
    ]
}

pub fn text(results: &Results) -> String {
    let mut text = HEADING.to_owned();
    for it in rows(results) {
        let compared_with = it.compared_with.unwrap_or("–");
        writeln!(text, "| {} | {compared_with} | {} |", it.part, it.result)
            .expect("a text takes everything");
    }
    text
}

const HEADING: &str = "
## What is checked of the cooling

Every part that slice 6 brought, and those of the store ventilation. In all of them, heat in, heat out and heat stored add up, which the automatic tests check. That does not say that the heat is right.

| Part | Compared with | How far off |
|---|---|---|
";
