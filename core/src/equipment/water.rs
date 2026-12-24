//! The way of the heating water: from each heat source through one row of pipes,
//! valves and coils, and back.
//!
//! Water that splits needs a solver for the whole network, as the air has. Until
//! there is one, a building where it splits is refused.

use std::fmt;

use super::parts::PartType;
use crate::model::connection::{End, Medium};
use crate::model::file::CONNECTIONS;
use crate::model::{Building, Id, Problem};

/// Which part of which piece of equipment. It reads `ahu-1/coil`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PartId {
    pub equipment: Id,
    pub part: Id,
}

impl fmt::Display for PartId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.equipment, self.part)
    }
}

/// The way of the water from one heat source.
pub struct Circuit {
    pub source: PartId,
    /// Where the water leaves the source.
    pub start: End,
    /// What it passes, in order.
    pub passes: Vec<Passed>,
    /// Whether it comes back to the source. If not, nothing flows.
    pub is_closed: bool,
}

pub struct Passed {
    /// `None` for a pipe.
    pub part: Option<PartId>,
    /// Where the water is after it.
    pub reaches: End,
}

/// Something that water passes.
struct Way {
    from: End,
    to: End,
    /// `None` for a pipe.
    part: Option<PartId>,
    is_source: bool,
}

/// The circuit of every heat source, or what keeps it from being one.
pub fn circuits(building: &Building) -> Vec<Result<Circuit, String>> {
    let ways = ways(building);
    let sources = ways.iter().enumerate().filter(|(_, way)| way.is_source);
    sources.map(|(index, _)| follow(&ways, index)).collect()
}

/// Every place where the water splits, as a problem of the building.
pub fn split_circuits(building: &Building) -> Vec<Problem> {
    let wrong = circuits(building).into_iter().filter_map(Result::err);
    wrong
        .map(|message| Problem::new(CONNECTIONS, "connections", message))
        .collect()
}

fn ways(building: &Building) -> Vec<Way> {
    let pipes = building.connections().iter();
    let pipes = pipes.filter(|it| it.medium == Medium::Water);
    let mut ways: Vec<_> = pipes
        .map(|it| Way {
            from: it.from.clone(),
            to: it.to.clone(),
            part: None,
            is_source: false,
        })
        .collect();
    for equipment in building.equipment() {
        for part in &building.type_of(equipment).body {
            for (path, medium) in part.part_type.paths() {
                if *medium != Medium::Water {
                    continue;
                }
                let end = |place: &Id| End {
                    id: equipment.id.clone(),
                    port: place.clone(),
                };
                let path = &part.paths[*path];
                ways.push(Way {
                    from: end(&path.from),
                    to: end(&path.to),
                    part: Some(PartId {
                        equipment: equipment.id.clone(),
                        part: part.id.clone(),
                    }),
                    is_source: part.part_type == PartType::HeatSource,
                });
            }
        }
    }
    ways
}

/// Follows the water from the heat source at `source` in `ways`. No place on the
/// way has a third way out, so it can only end or come back.
fn follow(ways: &[Way], source: usize) -> Result<Circuit, String> {
    let start = &ways[source];
    let mut circuit = Circuit {
        source: start.part.clone().expect("a source is a part"),
        start: start.to.clone(),
        passes: Vec::new(),
        is_closed: false,
    };
    let mut last = source;
    let mut at = &start.to;
    loop {
        let ways = ways.iter().enumerate();
        let mut onward =
            ways.filter(|(index, way)| *index != last && (way.from == *at || way.to == *at));
        let Some((index, way)) = onward.next() else {
            return Ok(circuit);
        };
        if onward.next().is_some() {
            return Err(format!(
                "the water splits at \"{}\" of \"{}\", which cannot be simulated yet",
                at.port, at.id
            ));
        }
        if index == source {
            circuit.is_closed = true;
            return Ok(circuit);
        }
        if way.is_source {
            return Err(format!(
                "the water of \"{}\" passes another heat source, \"{}\", which cannot be simulated yet",
                start.to.id, way.to.id
            ));
        }
        at = if way.from == *at { &way.to } else { &way.from };
        last = index;
        circuit.passes.push(Passed {
            part: way.part.clone(),
            reaches: at.clone(),
        });
    }
}
