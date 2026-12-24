//! Finds the pressures and flows in a network of branches.
//!
//! In each round, every branch is replaced by a straight line through its present
//! flow (Newton's method). The pressures then follow from one set of linear
//! equations that says: what flows into a junction flows out of it. Mass is
//! therefore conserved after every round, not only at the end.
//!
//! The loss of every branch must rise with its flow, always. There is then exactly
//! one solution, and each round comes closer to it from any start.

/// A solution is good enough when the pressures around each branch agree within
/// this, in Pa.
pub const TOLERANCE: f64 = 1e-6;

/// Far more than any network needs.
const MAX_ROUNDS: usize = 100;

/// What a branch does at one flow.
#[derive(Clone, Copy, Debug)]
pub struct Loss {
    /// The pressure lost from its start to its end, in Pa. Below zero in a fan.
    pub pressure: f64,
    /// How much the loss rises with the flow, in Pa per kg/s. Always above zero.
    pub slope: f64,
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
    /// The row of each junction in the equations. `None` where the pressure is
    /// fixed at zero.
    rows: Vec<Option<usize>>,
    pressures: Vec<f64>,
    flows: Vec<f64>,

    // Used within a round, and kept to save memory allocations.
    losses: Vec<Loss>,
    changes: Vec<f64>,
    matrix: Vec<f64>,
    right: Vec<f64>,
}

impl Solver {
    /// A network where nothing flows yet. `fixed` says of each junction whether
    /// its pressure is always zero.
    ///
    /// Where no junction with a fixed pressure can be reached, only differences
    /// in pressure mean something. The first junction there gets zero.
    pub fn new(ends: Vec<(usize, usize)>, fixed: &[bool]) -> Self {
        let mut row = 0;
        let rows: Vec<_> = with_a_reference(&ends, fixed)
            .into_iter()
            .map(|fixed| {
                (!fixed).then(|| {
                    row += 1;
                    row - 1
                })
            })
            .collect();
        Self {
            pressures: vec![0.0; rows.len()],
            flows: vec![0.0; ends.len()],
            losses: Vec::with_capacity(ends.len()),
            changes: vec![0.0; ends.len()],
            matrix: vec![0.0; row * row],
            right: vec![0.0; row],
            ends,
            rows,
        }
    }

    /// Starts from the last solution of `old`, if that has the same shape. The
    /// flows of another shape would not conserve mass here.
    pub fn start_from(&mut self, old: &Self) {
        if self.ends == old.ends && self.rows == old.rows {
            self.pressures.clone_from(&old.pressures);
            self.flows.clone_from(&old.flows);
        }
    }

    /// The pressure in each junction, in Pa.
    pub fn pressures(&self) -> &[f64] {
        &self.pressures
    }

    /// The flow in each branch, in kg/s.
    pub fn flows(&self) -> &[f64] {
        &self.flows
    }

    /// Starts from the last solution. `loss` tells what a branch does at a flow.
    pub fn solve(&mut self, loss: impl Fn(usize, f64) -> Loss) -> Outcome {
        let mut rounds = 0;
        loop {
            self.losses.clear();
            let flows = self.flows.iter().enumerate();
            self.losses.extend(flows.map(|(it, flow)| loss(it, *flow)));
            let error = self.error();
            if error <= TOLERANCE || rounds == MAX_ROUNDS {
                return Outcome { rounds, error };
            }
            rounds += 1;
            self.find_pressures();
            self.change_flows(&loss);
        }
    }

    fn error(&self) -> f64 {
        let branches = self.losses.iter().zip(&self.ends);
        let errors = branches.map(|(loss, ends)| (loss.pressure - self.difference(*ends)).abs());
        errors.fold(0.0, f64::max)
    }

    fn difference(&self, (from, to): (usize, usize)) -> f64 {
        self.pressures[from] - self.pressures[to]
    }

    /// Finds the pressures at which mass is conserved in every junction, with each
    /// branch as a straight line.
    fn find_pressures(&mut self) {
        let size = self.right.len();
        self.matrix.fill(0.0);
        self.right.fill(0.0);
        for ((ends, loss), flow) in self.ends.iter().zip(&self.losses).zip(&self.flows) {
            let conductance = 1.0 / loss.slope;
            // The flow when the pressures at both ends are the same.
            let flow = flow - loss.pressure * conductance;
            let rows = (self.rows[ends.0], self.rows[ends.1]);
            if let Some(from) = rows.0 {
                self.matrix[from * size + from] += conductance;
                self.right[from] -= flow;
            }
            if let Some(to) = rows.1 {
                self.matrix[to * size + to] += conductance;
                self.right[to] += flow;
            }
            if let (Some(from), Some(to)) = rows {
                self.matrix[from * size + to] -= conductance;
                self.matrix[to * size + from] -= conductance;
            }
        }
        solve_symmetric(&mut self.matrix, &mut self.right);
        for (pressure, row) in self.pressures.iter_mut().zip(&self.rows) {
            *pressure = row.map_or(0.0, |row| self.right[row]);
        }
    }

    /// Moves the flows to where the straight lines say, or a part of the way when
    /// that is too far.
    ///
    /// Both the old and the new flows conserve mass, so everything between them
    /// does too.
    fn change_flows(&mut self, loss: &impl Fn(usize, f64) -> Loss) {
        for (index, loss) in self.losses.iter().enumerate() {
            let missing = self.difference(self.ends[index]) - loss.pressure;
            self.changes[index] = missing / loss.slope;
        }

        // The solution is the lowest point of a bowl. This is how steep the bowl is
        // after a share of the way. It starts below zero and only rises. The
        // differences in pressure cancel out in the sum. They are there because
        // without them, rounding would hide the last small steps.
        let steepness = |share: f64| -> f64 {
            let branches = self.flows.iter().zip(&self.changes).enumerate();
            let parts = branches.map(|(index, (flow, change))| {
                let loss = loss(index, flow + share * change).pressure;
                (loss - self.difference(self.ends[index])) * change
            });
            parts.sum()
        };
        let enough = 0.5 * steepness(0.0).abs();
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
    }
}

/// `fixed`, with one more junction wherever none can be reached.
fn with_a_reference(ends: &[(usize, usize)], fixed: &[bool]) -> Vec<bool> {
    // Each junction points to another that it is joined with, or to itself.
    fn first_of(group: &[usize], mut junction: usize) -> usize {
        while group[junction] != junction {
            junction = group[junction];
        }
        junction
    }

    let mut group: Vec<_> = (0..fixed.len()).collect();
    for (from, to) in ends {
        let (from, to) = (first_of(&group, *from), first_of(&group, *to));
        group[from.max(to)] = from.min(to);
    }
    let mut has_fixed = vec![false; fixed.len()];
    for junction in (0..fixed.len()).filter(|it| fixed[*it]) {
        has_fixed[first_of(&group, junction)] = true;
    }
    let junctions = fixed.iter().enumerate();
    junctions
        .map(|(junction, fixed)| *fixed || (group[junction] == junction && !has_fixed[junction]))
        .collect()
}

/// Solves `matrix` · x = `right` and leaves x in `right` (Cholesky's method).
/// Only for a symmetric matrix with a solution, as a network with a fixed
/// pressure has. Reads the matrix below and on its diagonal.
fn solve_symmetric(matrix: &mut [f64], right: &mut [f64]) {
    let size = right.len();
    for row in 0..size {
        let (above, below) = matrix.split_at_mut(row * size);
        let this = &mut below[..size];
        for column in 0..row {
            let other = &above[column * size..][..=column];
            let known: f64 = dot(&this[..column], &other[..column]);
            this[column] = (this[column] - known) / other[column];
        }
        let known = dot(&this[..row], &this[..row]);
        this[row] = (this[row] - known).sqrt();
        right[row] = (right[row] - dot(&this[..row], &right[..row])) / this[row];
    }
    for row in (0..size).rev() {
        let this = &matrix[row * size..][..=row];
        right[row] /= this[row];
        let found = right[row];
        for (other, factor) in right[..row].iter_mut().zip(this) {
            *other -= factor * found;
        }
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
