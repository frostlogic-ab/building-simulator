//! Pressure and flow of the air, solved across the whole building in every step.
//!
//! Air flows in branches that meet in junctions. The ducts come from the air
//! connections of the building, and the parts inside the equipment from the
//! equipment itself. A junction is a port of a piece of equipment, a place inside
//! it, a room or the outdoors. All pressures are compared with the outdoors.
//!
//! In each step, set the speed of the fans and the position of the dampers, call
//! [`AirNetwork::step`], and read the flows. Air weighs the same at all
//! temperatures here, so warm air does not rise by itself.

mod parts;
mod solver;

pub use parts::{AirTerminal, Damper, Duct, Fan, FanSize, Filter, Part, Resistance};
pub use solver::Outcome;

use crate::model::connection::{Connection, End, Medium};
use crate::model::values::Value;
use crate::model::{Building, Id, OUTDOOR};
use solver::Solver;

/// A flow of 1 l/s, in kg/s.
pub const LITRE_PER_SECOND: f64 = parts::DENSITY / 1000.0;

/// All air in the building that is joined, or that can be.
#[derive(Clone, Debug, Default)]
pub struct AirNetwork {
    /// In the order of their ids.
    branches: Vec<Branch>,
    /// In their own order. The solver knows both by their place in the list.
    junctions: Vec<End>,
    solver: Solver,
}

/// A part between two junctions.
#[derive(Clone, Debug)]
pub struct Branch {
    pub id: BranchId,
    pub from: End,
    pub to: End,
    pub part: Part,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum BranchId {
    /// The id of a connection.
    Duct(Id),
    /// One of the ways that air takes through a part. A wheel has two.
    Inside { equipment: Id, part: Id, path: Id },
}

impl AirNetwork {
    /// The parts inside the equipment, without any ducts between them.
    ///
    /// # Panics
    /// If two parts have the same id, or if one has the id of a duct.
    pub fn new(inside: Vec<Branch>) -> Self {
        let mut network = Self::default();
        for branch in &inside {
            let is_duct = matches!(branch.id, BranchId::Duct(_));
            assert!(!is_duct, "{:?} is not inside equipment", branch.id);
        }
        network.arrange(inside);
        network
    }

    /// Joins the parts with the air connections of `building`, instead of those
    /// there were before. The parts inside the equipment stay as they are.
    pub fn connect(&mut self, building: &Building) {
        let mut branches = std::mem::take(&mut self.branches);
        branches.retain(|it| !matches!(it.id, BranchId::Duct(_)));
        let connections = building.connections().iter();
        let ducts = connections.filter(|it| it.medium == Medium::Air);
        branches.extend(ducts.map(|it| duct(building, it)));
        self.arrange(branches);
    }

    /// Continues from `old`, the network before a change of the building. A fan
    /// that was there keeps its speed and temperature, also with another size.
    pub fn continue_from(&mut self, old: &Self) {
        for branch in &mut self.branches {
            if let (Part::Fan(fan), Some(Part::Fan(old))) = (&mut branch.part, old.part(&branch.id))
            {
                fan.replace(old);
            }
        }
        let ids = |it: &Self| {
            it.branches
                .iter()
                .map(|it| it.id.clone())
                .collect::<Vec<_>>()
        };
        if self.junctions == old.junctions && ids(self) == ids(old) {
            self.solver.start_from(&old.solver);
        }
    }

    fn arrange(&mut self, mut branches: Vec<Branch>) {
        branches.sort_by(|a, b| a.id.cmp(&b.id));
        for pair in branches.windows(2) {
            assert!(pair[0].id != pair[1].id, "{:?} exists twice", pair[0].id);
        }

        let ends = branches.iter().flat_map(|it| [&it.from, &it.to]);
        let mut junctions: Vec<_> = ends.cloned().collect();
        junctions.sort();
        junctions.dedup();
        let place = |end: &End| junctions.binary_search(end).expect("every end is there");
        let ends = branches.iter().map(|it| (place(&it.from), place(&it.to)));
        let fixed: Vec<_> = junctions
            .iter()
            .map(|it| it.id.as_str() == OUTDOOR)
            .collect();

        self.solver = Solver::new(ends.collect(), &fixed);
        self.branches = branches;
        self.junctions = junctions;
    }

    /// Finds the pressures and flows for the present speeds and positions. It
    /// starts from the last ones, or from still air after a change of the network.
    pub fn step(&mut self) -> Outcome {
        let branches = &self.branches;
        self.solver
            .solve(|index, flow| branches[index].part.loss(flow))
    }

    /// Every branch with its flow from start to end, in kg/s. Below zero, the air
    /// flows the other way.
    pub fn flows(&self) -> impl Iterator<Item = (&Branch, f64)> {
        let flows = self.solver.flows().iter().copied();
        self.branches.iter().zip(flows)
    }

    /// The flow in one branch, in kg/s.
    pub fn flow(&self, id: &BranchId) -> Option<f64> {
        self.find(id).map(|index| self.solver.flows()[index])
    }

    /// The pressure in a junction, in Pa above the outdoors. Without a way to the
    /// outdoors, only differences between pressures mean something.
    pub fn pressure(&self, junction: &End) -> Option<f64> {
        let index = self.junctions.binary_search(junction).ok()?;
        Some(self.solver.pressures()[index])
    }

    /// The pressure that is lost from the start of a branch to its end, in Pa.
    /// Below zero, it is a fan that gives pressure.
    pub fn pressure_drop(&self, id: &BranchId) -> Option<f64> {
        let branch = &self.branches[self.find(id)?];
        Some(self.pressure(&branch.from)? - self.pressure(&branch.to)?)
    }

    pub fn part(&self, id: &BranchId) -> Option<&Part> {
        self.find(id).map(|index| &self.branches[index].part)
    }

    /// To set a speed or a position, or to put in another size.
    pub fn part_mut(&mut self, id: &BranchId) -> Option<&mut Part> {
        self.find(id).map(|index| &mut self.branches[index].part)
    }

    fn find(&self, id: &BranchId) -> Option<usize> {
        self.branches.binary_search_by(|it| it.id.cmp(id)).ok()
    }
}

/// The duct of an air connection. It has an air terminal where it ends in a room
/// or outdoors.
fn duct(building: &Building, connection: &Connection) -> Branch {
    let metres = |size: &str| match connection.sizes[size].value {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the building is checked"),
    };
    let mut duct = Duct::new(metres("length"), metres("diameter") / 1000.0);
    for end in [&connection.from, &connection.to] {
        let is_room = building.rooms().iter().any(|room| room.id == end.id);
        if is_room || end.id.as_str() == OUTDOOR {
            duct = duct.with_terminal();
        }
    }
    Branch {
        id: BranchId::Duct(connection.id.clone()),
        from: connection.from.clone(),
        to: connection.to.clone(),
        part: Part::Duct(duct),
    }
}
