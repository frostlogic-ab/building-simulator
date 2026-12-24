//! What the networks of air and of water have in common: branches that meet in
//! junctions, and the pressures and flows in them.
//!
//! What a branch does to the flow is up to its part, which differs between air and
//! water.

mod equations;
pub(super) mod losses;
mod solver;

pub use solver::{Loss, Outcome};

use std::fmt;

use crate::model::Id;
use crate::model::connection::End;
use solver::Solver;

/// A part between two junctions.
#[derive(Clone, Debug)]
pub struct Branch<P> {
    pub id: BranchId,
    pub from: End,
    pub to: End,
    pub part: P,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum BranchId {
    /// A duct or a pipe, by the id of its connection.
    Connection(Id),
    /// One of the ways that air or water takes through a part. A wheel has two.
    Inside { equipment: Id, part: Id, path: Id },
}

/// The id of the connection, or the equipment, its part and the way through that,
/// as in `ahu-1/coil/water`.
impl fmt::Display for BranchId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connection(id) => write!(f, "{id}"),
            Self::Inside {
                equipment,
                part,
                path,
            } => write!(f, "{equipment}/{part}/{path}"),
        }
    }
}

/// What passed through a branch in the last step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passing {
    /// In kg/s from start to end. Below zero, it goes the other way.
    pub flow: f64,
    /// The temperature at the start of the branch, in °C.
    pub start: f64,
    /// The temperature at its end, in °C.
    pub end: f64,
}

/// Branches with the last solution. The solver knows branches and junctions by
/// their place in the lists.
#[derive(Clone, Debug)]
pub(super) struct Network<P> {
    /// In the order of their ids.
    branches: Vec<Branch<P>>,
    /// In their own order.
    junctions: Vec<End>,
    solver: Solver,
}

impl<P> Default for Network<P> {
    fn default() -> Self {
        Self {
            branches: Vec::new(),
            junctions: Vec::new(),
            solver: Solver::default(),
        }
    }
}

impl<P> Network<P> {
    /// The parts inside the equipment, without any connections between them.
    /// `is_fixed` says whether the pressure in a junction is always zero.
    ///
    /// # Panics
    /// If two parts have the same id, or if one has the id of a connection.
    pub fn new(inside: Vec<Branch<P>>, is_fixed: impl Fn(&End) -> bool) -> Self {
        for Branch { id, .. } in &inside {
            let is_inside = matches!(id, BranchId::Inside { .. });
            assert!(is_inside, "{id:?} is not inside equipment");
        }
        Self::arranged(inside, is_fixed)
    }

    /// Joins the parts with `connections`, instead of those there were before.
    pub fn connect(&mut self, connections: Vec<Branch<P>>, is_fixed: impl Fn(&End) -> bool) {
        let mut branches = std::mem::take(&mut self.branches);
        branches.retain(|it| matches!(it.id, BranchId::Inside { .. }));
        branches.extend(connections);
        *self = Self::arranged(branches, is_fixed);
    }

    fn arranged(mut branches: Vec<Branch<P>>, is_fixed: impl Fn(&End) -> bool) -> Self {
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
        let fixed = junctions.iter().map(is_fixed).collect();
        Self {
            solver: Solver::new(ends.collect(), fixed),
            branches,
            junctions,
        }
    }

    /// Starts from the last solution of `old`, if that has the same branches.
    pub fn start_from(&mut self, old: &Self) {
        let ids = |it: &Self| -> Vec<_> { it.branches.iter().map(|it| it.id.clone()).collect() };
        if self.junctions == old.junctions && ids(self) == ids(old) {
            self.solver.start_from(&old.solver);
        }
    }

    /// Finds the pressures and flows, starting from the last ones. `is_shut` says
    /// of a part whether it lets nothing through, and `loss` what any other does at
    /// a flow.
    pub fn solve(
        &mut self,
        is_shut: impl Fn(&P) -> bool,
        loss: impl Fn(&P, f64) -> Loss,
    ) -> Outcome {
        let branches = &self.branches;
        self.solver.solve(
            |index| is_shut(&branches[index].part),
            |index, flow| loss(&branches[index].part, flow),
        )
    }

    pub fn branches(&self) -> &[Branch<P>] {
        &self.branches
    }

    pub fn branches_mut(&mut self) -> &mut [Branch<P>] {
        &mut self.branches
    }

    pub fn junctions(&self) -> &[End] {
        &self.junctions
    }

    pub fn solver(&self) -> &Solver {
        &self.solver
    }

    /// Every branch with its flow from start to end, in kg/s.
    pub fn flows(&self) -> impl Iterator<Item = (&Branch<P>, f64)> {
        let flows = self.solver.flows().iter().copied();
        self.branches.iter().zip(flows)
    }

    /// The flow in one branch, in kg/s.
    pub fn flow(&self, id: &BranchId) -> Option<f64> {
        self.find(id).map(|index| self.solver.flows()[index])
    }

    /// Where a branch starts and ends.
    pub fn ends(&self, id: &BranchId) -> Option<(End, End)> {
        let branch = &self.branches[self.find(id)?];
        Some((branch.from.clone(), branch.to.clone()))
    }

    /// The pressure that is lost from the start of a branch to its end, in Pa.
    pub fn pressure_drop(&self, id: &BranchId) -> Option<f64> {
        let (from, to) = self.solver.ends()[self.find(id)?];
        Some(self.solver.pressures()[from] - self.solver.pressures()[to])
    }

    pub fn part(&self, id: &BranchId) -> Option<&P> {
        self.find(id).map(|index| &self.branches[index].part)
    }

    pub fn part_mut(&mut self, id: &BranchId) -> Option<&mut P> {
        self.find(id).map(|index| &mut self.branches[index].part)
    }

    pub fn find(&self, id: &BranchId) -> Option<usize> {
        self.branches.binary_search_by(|it| it.id.cmp(id)).ok()
    }

    pub fn find_junction(&self, junction: &End) -> Option<usize> {
        self.junctions.binary_search(junction).ok()
    }
}
