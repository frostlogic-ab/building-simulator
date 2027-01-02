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
use crate::model::moment::{Owner, Restoring, SavedMoment, stored};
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
    /// Where a room is open to another one, by the ids of both.
    Opening { from: Id, to: Id },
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
            Self::Opening { from, to } => write!(f, "{from} to {to}"),
        }
    }
}

/// The name of the state that a branch has in a saved moment. It is unique for its owner.
pub(super) fn state_name(id: &BranchId) -> String {
    match id {
        BranchId::Connection(_) => "inside".to_owned(),
        BranchId::Inside { part, path, .. } => format!("{part}/{path}"),
        BranchId::Opening { to, .. } => format!("opening to {to}"),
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

/// The last solution, as it is saved.
struct Solution {
    /// What each branch is and what it joins. The junctions follow from that.
    shape: Vec<String>,
    pressures: Vec<f64>,
    flows: Vec<f64>,
    is_shut: Vec<bool>,
}

stored!(Solution: shape, pressures, flows, is_shut);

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

    /// Saves the last solution. The next one starts there, and so depends on it in its last
    /// digits.
    pub fn save_in(&self, name: &str, moment: &mut SavedMoment) {
        moment.put_value(Owner::Networks, name.to_owned(), &self.solution());
    }

    /// Starts from the saved solution, if that has the same branches. The flows of another
    /// network would not conserve mass here. The solution is then found from still air or
    /// water, which gives the same but for the last digits.
    pub fn restore_from(&mut self, name: &str, saved: &mut Restoring) {
        let Some(solution) = saved.read::<Solution>(Owner::Networks, name) else {
            return;
        };
        let own = self.solution();
        if solution.shape == own.shape
            && solution.pressures.len() == own.pressures.len()
            && solution.flows.len() == own.flows.len()
            && solution.is_shut.len() == own.is_shut.len()
        {
            let Solution {
                pressures,
                flows,
                is_shut,
                ..
            } = solution;
            self.solver.start_at(pressures, flows, is_shut);
        }
    }

    fn solution(&self) -> Solution {
        let branches = self.branches.iter();
        let shape = branches.map(|it| {
            let (from, to) = (&it.from, &it.to);
            let ends = format!("{}/{} to {}/{}", from.id, from.port, to.id, to.port);
            format!("{}: {ends}", it.id)
        });
        Solution {
            shape: shape.collect(),
            pressures: self.solver.pressures().to_vec(),
            flows: self.solver.flows().to_vec(),
            is_shut: self.solver.is_shut().to_vec(),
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

    /// To move the heat in a branch. Whoever does more than that, so that the pressure or the
    /// flow becomes another, must take [`Self::part_mut`] or [`Self::branches_mut`].
    pub fn branches_for_heat(&mut self) -> &mut [Branch<P>] {
        &mut self.branches
    }

    /// The same for one branch.
    pub fn part_for_heat(&mut self, id: &BranchId) -> Option<&mut P> {
        self.find(id).map(|index| &mut self.branches[index].part)
    }

    pub fn branches_mut(&mut self) -> &mut [Branch<P>] {
        for index in 0..self.branches.len() {
            self.solver.forget(index);
        }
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
        let index = self.find(id)?;
        self.solver.forget(index);
        Some(&mut self.branches[index].part)
    }

    pub fn find(&self, id: &BranchId) -> Option<usize> {
        self.branches.binary_search_by(|it| it.id.cmp(id)).ok()
    }

    pub fn find_junction(&self, junction: &End) -> Option<usize> {
        self.junctions.binary_search(junction).ok()
    }
}
