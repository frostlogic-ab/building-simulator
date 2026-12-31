//! Finds the pressures and flows in a network of branches.
//!
//! In each round, every branch is replaced by a straight line through its present
//! flow (Newton's method). The pressures then follow from one set of linear
//! equations that says: what flows into a junction flows out of it. Mass is
//! therefore conserved after every round, not only at the end.
//!
//! The loss of every branch must rise with its flow, always. There is then exactly
//! one solution, and each round comes closer to it from any start.
//!
//! Most of a network is the same from one step to the next: its ducts and pipes always, and
//! its dampers and valves most of the time. What a branch does is therefore worked out again
//! only when its flow or the branch itself has changed. Whoever changes one says so with
//! [`Solver::forget`].
//!
//! A shut branch is taken out. That can leave junctions without a way to any other,
//! which then have a solution of their own.

use super::equations::Equations;

/// A solution is good enough when the pressures around each branch agree within
/// this, in Pa.
const TOLERANCE: f64 = 1e-6;

/// Far more than any network needs.
const MAX_ROUNDS: usize = 100;

/// What a branch does at one flow.
#[derive(Clone, Copy, Debug)]
pub struct Loss {
    /// The pressure lost from its start to its end, in Pa. Below zero in a fan or
    /// a pump.
    pub pressure: f64,
    /// How much the loss rises with the flow, in Pa per kg/s. Always above zero.
    pub slope: f64,
}

impl Loss {
    /// Of a shut branch, whose flow is always zero.
    const SHUT: Self = Self {
        pressure: 0.0,
        slope: f64::INFINITY,
    };
}

/// How the solver ended.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use = "it says whether the solution is good enough"]
pub struct Outcome {
    /// How many times the linear equations were solved.
    pub rounds: usize,
    /// The largest pressure that does not agree around a branch, in Pa.
    pub error: f64,
}

impl Outcome {
    pub fn is_solved(&self) -> bool {
        self.error <= TOLERANCE
    }
}

/// The shape of a network, with its last solution.
#[derive(Clone, Debug, Default)]
pub struct Solver {
    /// The junctions where each branch starts and ends.
    ends: Vec<(usize, usize)>,
    /// Whether the pressure of each junction is always zero.
    fixed: Vec<bool>,
    /// The link of each branch in the equations. `None` when one of its ends is
    /// fixed, or when it ends where it starts.
    links: Vec<Option<usize>>,
    equations: Equations,

    is_shut: Vec<bool>,
    /// For each junction, the first one that open branches join it with.
    groups: Vec<usize>,
    /// Whether the pressure of each junction is zero as long as nothing else opens
    /// or shuts.
    is_zero: Vec<bool>,

    pressures: Vec<f64>,
    flows: Vec<f64>,

    /// What each branch does at its present flow, where `is_known` says so.
    losses: Vec<Loss>,
    is_known: Vec<bool>,

    // Used within a round, and kept to save memory allocations.
    changes: Vec<f64>,
    tried: Vec<Loss>,
}

impl Solver {
    /// A network where nothing flows yet. `fixed` says of each junction whether
    /// its pressure is always zero.
    ///
    /// Where no junction with a fixed pressure can be reached, only differences
    /// in pressure mean something. The first junction there gets zero.
    pub fn new(ends: Vec<(usize, usize)>, fixed: Vec<bool>) -> Self {
        let is_linked = |(from, to): (usize, usize)| from != to && !fixed[from] && !fixed[to];
        let pairs = ends.iter().copied().filter(|it| is_linked(*it));
        let equations = Equations::new(fixed.len(), pairs);
        let links = ends.iter();
        let links = links.map(|it| is_linked(*it).then(|| equations.link(it.0, it.1)));
        let mut solver = Self {
            links: links.collect(),
            equations,
            is_shut: vec![false; ends.len()],
            groups: Vec::new(),
            is_zero: Vec::new(),
            pressures: vec![0.0; fixed.len()],
            flows: vec![0.0; ends.len()],
            losses: vec![Loss::SHUT; ends.len()],
            is_known: vec![false; ends.len()],
            changes: vec![0.0; ends.len()],
            tried: vec![Loss::SHUT; ends.len()],
            ends,
            fixed,
        };
        solver.find_groups();
        solver
    }

    /// Starts from the last solution of `old`, if that has the same shape. The
    /// flows of another shape would not conserve mass here.
    pub fn start_from(&mut self, old: &Self) {
        if self.ends == old.ends && self.fixed == old.fixed {
            self.clone_from(old);
            // Its branches can have other sizes here.
            self.is_known.fill(false);
        }
    }

    /// Says that a branch may do something else at the same flow from now on.
    pub fn forget(&mut self, branch: usize) {
        self.is_known[branch] = false;
    }

    /// Starts from a solution that a network of this shape had. `is_shut` says of each
    /// branch whether it let nothing through then.
    pub fn start_at(&mut self, pressures: Vec<f64>, flows: Vec<f64>, is_shut: Vec<bool>) {
        assert_eq!(pressures.len(), self.fixed.len());
        assert_eq!(
            (flows.len(), is_shut.len()),
            (self.ends.len(), self.ends.len())
        );
        self.pressures = pressures;
        self.flows = flows;
        self.is_shut = is_shut;
        self.is_known.fill(false);
        self.find_groups();
    }

    /// Whether each branch let nothing through in the last step.
    pub fn is_shut(&self) -> &[bool] {
        &self.is_shut
    }

    /// The junctions where each branch starts and ends.
    pub fn ends(&self) -> &[(usize, usize)] {
        &self.ends
    }

    /// The pressure in each junction, in Pa.
    pub fn pressures(&self) -> &[f64] {
        &self.pressures
    }

    /// The flow in each branch, in kg/s.
    pub fn flows(&self) -> &[f64] {
        &self.flows
    }

    /// Whether branches that were open in the last step join two junctions.
    pub fn are_joined(&self, a: usize, b: usize) -> bool {
        self.groups[a] == self.groups[b]
    }

    /// Starts from the last solution. `is_shut` tells whether a branch lets nothing
    /// through, and `loss` what any other does at a flow.
    pub fn solve(
        &mut self,
        is_shut: impl Fn(usize) -> bool,
        loss: impl Fn(usize, f64) -> Loss,
    ) -> Outcome {
        self.shut(is_shut);
        for (index, flow) in self.flows.iter().enumerate() {
            if !self.is_shut[index] && !self.is_known[index] {
                self.losses[index] = loss(index, *flow);
                self.is_known[index] = true;
            }
        }
        let mut rounds = 0;
        loop {
            let error = self.error();
            if error <= TOLERANCE || rounds == MAX_ROUNDS {
                return Outcome { rounds, error };
            }
            rounds += 1;
            self.find_pressures();
            self.change_flows(&loss);
        }
    }

    fn shut(&mut self, is_shut: impl Fn(usize) -> bool) {
        let (mut has_changed, mut has_stopped) = (false, false);
        for (index, was_shut) in self.is_shut.iter_mut().enumerate() {
            let is_shut = is_shut(index);
            has_changed |= is_shut != *was_shut;
            has_stopped |= is_shut && self.flows[index] != 0.0;
            *was_shut = is_shut;
            if is_shut {
                self.losses[index] = Loss::SHUT;
                self.is_known[index] = false;
            }
        }
        if has_stopped {
            // Without that flow, the others no longer conserve mass.
            self.flows.fill(0.0);
            self.is_known.fill(false);
        }
        if has_changed {
            self.find_groups();
        }
    }

    /// Finds which junctions are joined, and gives each group without a fixed
    /// pressure a zero.
    fn find_groups(&mut self) {
        // Each junction points to another that it is joined with, or to itself.
        fn first_of(groups: &mut [usize], mut junction: usize) -> usize {
            while groups[junction] != junction {
                groups[junction] = groups[groups[junction]];
                junction = groups[junction];
            }
            junction
        }

        self.groups.clear();
        self.groups.extend(0..self.fixed.len());
        for ((from, to), is_shut) in self.ends.iter().zip(&self.is_shut) {
            if !is_shut {
                let from = first_of(&mut self.groups, *from);
                let to = first_of(&mut self.groups, *to);
                self.groups[from.max(to)] = from.min(to);
            }
        }
        for junction in 0..self.fixed.len() {
            self.groups[junction] = first_of(&mut self.groups, junction);
        }
        let mut has_fixed = vec![false; self.fixed.len()];
        for (group, is_fixed) in self.groups.iter().zip(&self.fixed) {
            has_fixed[*group] |= is_fixed;
        }
        let junctions = self.groups.iter().zip(&self.fixed).enumerate();
        self.is_zero = junctions
            .map(|(junction, (group, is_fixed))| {
                *is_fixed || (*group == junction && !has_fixed[junction])
            })
            .collect();
    }

    fn error(&self) -> f64 {
        let branches = self.losses.iter().zip(&self.ends).zip(&self.is_shut);
        let open = branches.filter(|(_, is_shut)| !**is_shut);
        let errors = open.map(|((loss, ends), _)| (loss.pressure - self.difference(*ends)).abs());
        errors.fold(0.0, f64::max)
    }

    fn difference(&self, (from, to): (usize, usize)) -> f64 {
        self.pressures[from] - self.pressures[to]
    }

    /// Finds the pressures at which mass is conserved in every junction, with each
    /// branch as a straight line.
    fn find_pressures(&mut self) {
        self.equations.clear();
        for (index, (from, to)) in self.ends.iter().copied().enumerate() {
            if self.is_shut[index] || from == to {
                continue;
            }
            let loss = self.losses[index];
            let conductance = 1.0 / loss.slope;
            // The flow when the pressures at both ends are the same.
            let flow = self.flows[index] - loss.pressure * conductance;
            match (self.is_zero[from], self.is_zero[to]) {
                (false, false) => {
                    let link = self.links[index].expect("neither end is fixed");
                    self.equations.add_to_link(link, conductance);
                }
                (false, true) => self.equations.add_to_ground(from, conductance),
                (true, false) => self.equations.add_to_ground(to, conductance),
                (true, true) => {}
            }
            for (junction, flow) in [(from, -flow), (to, flow)] {
                if !self.is_zero[junction] {
                    self.equations.add_flow(junction, flow);
                }
            }
        }
        for junction in (0..self.is_zero.len()).filter(|it| self.is_zero[*it]) {
            self.equations.add_to_ground(junction, 1.0);
        }
        self.equations.solve();
        for (junction, pressure) in self.pressures.iter_mut().enumerate() {
            *pressure = self.equations.potential(junction);
        }
    }

    /// Moves the flows to where the straight lines say, or a part of the way when
    /// that is too far.
    ///
    /// Both the old and the new flows conserve mass, so everything between them
    /// does too. The losses follow the flows.
    fn change_flows(&mut self, loss: &impl Fn(usize, f64) -> Loss) {
        // The solution is the lowest point of a bowl. This is how steep the bowl is
        // where the flows are now, and below after a share of the way. It starts
        // below zero and only rises. The differences in pressure cancel out in the
        // sum. They are there because without them, rounding would hide the last
        // small steps.
        let mut steepness_now = 0.0;
        for (index, loss) in self.losses.iter().enumerate() {
            let missing = self.difference(self.ends[index]) - loss.pressure;
            // Nothing for a shut branch, which has an endless slope.
            self.changes[index] = missing / loss.slope;
            if !self.is_shut[index] {
                steepness_now -= missing * self.changes[index];
            }
        }

        let mut tried = std::mem::take(&mut self.tried);
        let mut steepness = |share: f64| -> f64 {
            let branches = self.flows.iter().zip(&self.changes).enumerate();
            let open = branches.filter(|(index, _)| !self.is_shut[*index]);
            let parts = open.map(|(index, (flow, change))| {
                let loss = loss(index, flow + share * change);
                tried[index] = loss;
                (loss.pressure - self.difference(self.ends[index])) * change
            });
            parts.sum()
        };
        let enough = 0.5 * f64::abs(steepness_now);
        let mut share = 1.0;
        if steepness(share) > enough {
            let (mut near, mut far) = (0.0, 1.0);
            // Halving 40 times comes as close as makes sense.
            for _ in 0..40 {
                share = 0.5 * (near + far);
                let steepness = steepness(share);
                if steepness.abs() <= enough {
                    break;
                }
                if steepness < 0.0 {
                    near = share;
                } else {
                    far = share;
                }
            }
        }
        for (flow, change) in self.flows.iter_mut().zip(&self.changes) {
            *flow += share * change;
        }
        // The last share that was tried is the one that was taken.
        self.tried = std::mem::replace(&mut self.losses, tried);
        for (loss, is_shut) in self.losses.iter_mut().zip(&self.is_shut) {
            if *is_shut {
                *loss = Loss::SHUT;
            }
        }
    }
}
