//! The refrigerant circuits of a building, and the refrigerants that they can have.
//!
//! Parts in one piece of equipment and pipes between several make a circuit together.
//! Its receiver says which refrigerant it has.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use schemars::JsonSchema;
use serde::Deserialize;

use crate::model::Building;
use crate::model::connection::{Connection, End, Medium};
use crate::model::moment::{Restoring, SavedMoment};
use crate::model::values::Value;
use crate::physics::balance::HeatReport;
use crate::physics::network::Branch;
use crate::physics::refrigerant::{
    BranchId, Circuit, Compressor, CompressorSize, ExpansionValve, HeatExchanger,
    HeatExchangerSize, Part, Pipe, Place, Receiver, Refrigerant, State, Stream, Width,
};
use crate::physics::water_network::WaterNetwork;

/// The air outside a pipe, in Pa. Pressure sensors count from there.
const ATMOSPHERE: f64 = 101_325.0;

/// A refrigerant that this program has a table of. To add one, see CONTRIBUTING.md.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum RefrigerantName {
    /// R290.
    Propane,
}

impl RefrigerantName {
    pub fn table(self) -> Arc<Refrigerant> {
        static PROPANE: LazyLock<Arc<Refrigerant>> =
            LazyLock::new(|| built_in(include_str!("../../data/refrigerants/propane.json")));
        match self {
            Self::Propane => Arc::clone(&PROPANE),
        }
    }
}

/// # Panics
/// If the table has a mistake, which a test would have found.
fn built_in(table: &str) -> Arc<Refrigerant> {
    let table = Refrigerant::read(table);
    Arc::new(table.unwrap_or_else(|error| panic!("built-in refrigerant: {error}")))
}

/// What a part does to the refrigerant, before it is known which one that is.
#[derive(Clone)]
pub enum Sized {
    Compressor(CompressorSize),
    ExpansionValve(Width),
    HeatExchanger(HeatExchangerSize),
    Receiver(Receiver, RefrigerantName),
    Pipe(Pipe),
}

/// All refrigerant circuits of a building.
#[derive(Default)]
pub struct Refrigeration {
    circuits: Vec<Circuit>,
    exchangers: Vec<ExchangerAtWork>,
}

/// An evaporator or a condenser.
pub struct ExchangerAtWork {
    pub refrigerant: BranchId,
    /// Its other side in the water network. `None` when that is air.
    pub water: Option<BranchId>,
}

/// Something that cannot be, and the part where it is.
pub struct Impossible {
    pub part: BranchId,
    pub message: String,
}

impl Refrigeration {
    /// Joins the parts inside the equipment with the refrigerant pipes of `building`.
    /// Everything has `temperature`, in °C.
    ///
    /// # Errors
    /// Why some circuits cannot be.
    pub fn new(
        building: &Building,
        parts: Vec<Branch<Sized>>,
        exchangers: Vec<ExchangerAtWork>,
        temperature: f64,
    ) -> Result<Self, Vec<Impossible>> {
        let mut problems = Vec::new();
        let connections = building.connections().iter();
        let pipes = connections.filter(|it| it.medium == Medium::Refrigerant);
        let branches = parts.into_iter().chain(pipes.map(pipe)).collect();
        let circuits = joined(branches).into_iter().filter_map(|branches| {
            circuit(branches, temperature)
                .map_err(|problem| problems.push(problem))
                .ok()
        });
        let circuits = circuits.collect();
        if problems.is_empty() {
            Ok(Self {
                circuits,
                exchangers,
            })
        } else {
            Err(problems)
        }
    }

    /// Continues from `old`, the circuits before a change of the building.
    pub fn continue_from(&mut self, old: &Self) {
        for circuit in &mut self.circuits {
            let name = name_of(circuit);
            circuit.continue_from(&old.circuits, |it| name_of(it) == name);
        }
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for circuit in &self.circuits {
            circuit.save_in(moment);
        }
    }

    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for circuit in &mut self.circuits {
            circuit.restore_from(saved);
        }
    }

    pub fn circuits(&self) -> &[Circuit] {
        &self.circuits
    }

    pub fn part(&self, id: &BranchId) -> Option<&Part> {
        self.circuits
            .iter()
            .find_map(|it| Some(&it.branch(id)?.part))
    }

    pub fn part_mut(&mut self, id: &BranchId) -> Option<&mut Part> {
        self.circuits.iter_mut().find_map(|it| it.part_mut(id))
    }

    /// The state where parts meet.
    pub fn state(&self, place: &End) -> Option<&State> {
        let place = Place::Between(place.clone());
        self.circuits.iter().find_map(|it| it.state(&place))
    }

    /// What a pressure sensor shows there: bar above the air outside.
    pub fn pressure(&self, place: &End) -> Option<f64> {
        Some((self.state(place)?.pressure - ATMOSPHERE) / 100_000.0)
    }

    /// The electricity that a compressor uses, in W.
    pub fn power(&self, compressor: &BranchId) -> Option<f64> {
        let mut circuits = self.circuits.iter();
        circuits.find_map(|it| it.power_of(compressor))
    }

    /// Lets air or water pass the exchanger with this place in the list, and returns the
    /// temperature at which it leaves.
    pub fn pass(&mut self, exchanger: usize, stream: Stream) -> f64 {
        let id = &self.exchangers[exchanger].refrigerant;
        let mut circuits = self.circuits.iter_mut();
        let circuit = circuits.find(|it| it.branch(id).is_some());
        circuit
            .expect("every exchanger is in a circuit")
            .pass(id, stream)
    }

    /// Lets the water pass all exchangers that have it.
    pub fn pass_water(&mut self, water: &mut WaterNetwork) {
        for index in 0..self.exchangers.len() {
            let Some(id) = self.exchangers[index].water.clone() else {
                continue;
            };
            let entering = water.entering(&id).expect("the water knows it");
            let stream = Stream {
                capacity_flow: entering.capacity_flow(),
                temperature: entering.temperature,
            };
            water.set_leaving(&id, self.pass(index, stream));
        }
    }

    /// Moves the refrigerant one step, after air and water have passed.
    pub fn step(&mut self) {
        for circuit in &mut self.circuits {
            circuit.step();
        }
    }

    /// One for each circuit, under the name of its first receiver.
    pub fn heat_reports(&self) -> impl Iterator<Item = HeatReport> {
        self.circuits.iter().map(|it| it.heat_report(name_of(it)))
    }
}

fn pipe(connection: &Connection) -> Branch<Sized> {
    let size = |id: &str| match connection.sizes[id].value {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the building is checked"),
    };
    Branch {
        id: BranchId::Connection(connection.id.clone()),
        from: connection.from.clone(),
        to: connection.to.clone(),
        part: Sized::Pipe(Pipe::new(size("length"), size("diameter") / 1000.0)),
    }
}

/// Divides `branches` into those that hang together.
fn joined(branches: Vec<Branch<Sized>>) -> Vec<Vec<Branch<Sized>>> {
    let mut groups: Vec<Vec<Branch<Sized>>> = Vec::new();
    // Which group has a place.
    let mut places: BTreeMap<End, usize> = BTreeMap::new();
    for branch in branches {
        let found = [&branch.from, &branch.to].map(|it| places.get(it).copied());
        let group = found[0].or(found[1]).unwrap_or_else(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        if let Some(other) = found[1].filter(|it| *it != group) {
            // The branch joins two groups. The other one stays empty.
            let moved = std::mem::take(&mut groups[other]);
            groups[group].extend(moved);
            for place in places.values_mut().filter(|it| **it == other) {
                *place = group;
            }
        }
        places.insert(branch.from.clone(), group);
        places.insert(branch.to.clone(), group);
        groups[group].push(branch);
    }
    groups.retain(|it| !it.is_empty());
    groups
}

/// Fills one circuit.
fn circuit(branches: Vec<Branch<Sized>>, temperature: f64) -> Result<Circuit, Impossible> {
    let problem = |part: &BranchId, message: String| Impossible {
        part: part.clone(),
        message,
    };
    let mut receivers = branches.iter().filter_map(|it| match it.part {
        Sized::Receiver(_, name) => Some((&it.id, name)),
        _ => None,
    });
    let Some((_, name)) = receivers.next() else {
        let is_inside = |it: &&Branch<Sized>| matches!(it.id, BranchId::Inside { .. });
        let part = branches.iter().find(is_inside).unwrap_or(&branches[0]);
        let message = "its circuit has no receiver, and so no refrigerant";
        return Err(problem(&part.id, message.to_owned()));
    };
    if let Some((id, _)) = receivers.find(|(_, other)| *other != name) {
        let message = "another receiver in its circuit has another refrigerant";
        return Err(problem(id, message.to_owned()));
    }
    let refrigerant = name.table();
    let mut filled = Vec::with_capacity(branches.len());
    for branch in branches {
        let part = match branch.part {
            Sized::Compressor(size) => Part::Compressor(Compressor::new(size)),
            Sized::ExpansionValve(open) => Part::ExpansionValve(ExpansionValve::new(open)),
            Sized::HeatExchanger(size) => {
                let exchanger = HeatExchanger::new(size, &refrigerant, temperature)
                    .map_err(|error| problem(&branch.id, error.to_string()))?;
                Part::HeatExchanger(Box::new(exchanger))
            }
            Sized::Receiver(receiver, _) => {
                let fits = receiver.check(&refrigerant);
                fits.map_err(|error| problem(&branch.id, error.to_string()))?;
                Part::Receiver(receiver)
            }
            Sized::Pipe(pipe) => Part::Pipe(pipe),
        };
        filled.push(Branch {
            id: branch.id,
            from: branch.from,
            to: branch.to,
            part,
        });
    }
    Ok(Circuit::new(refrigerant, filled, temperature))
}

/// The first receiver of a circuit, for example `chiller-1/receiver`.
fn name_of(circuit: &Circuit) -> String {
    let mut branches = circuit.branches().iter();
    let receiver = branches.find(|it| matches!(it.part, Part::Receiver(_)));
    match receiver.map(|it| &it.id) {
        Some(BranchId::Inside {
            equipment, part, ..
        }) => format!("{equipment}/{part}"),
        _ => unreachable!("every circuit has a receiver, inside equipment"),
    }
}
