//! Finds the voltages and currents in a tree of cables, with the supply as its root.
//!
//! Every load is an admittance: how much current it takes for its voltage. That of a
//! load that keeps its power depends on the voltage, so the solver goes in rounds. In
//! each round it
//!
//! 1. takes the admittance of every load at the last voltages,
//! 2. goes from the loads to the supply, and adds up what each junction takes
//!    together with all that is behind it,
//! 3. goes back from the supply to the loads, with the voltages and currents.
//!
//! A round is exact for its admittances, so current and power are conserved after
//! every round, not only at the end. The time of a round grows in a straight line
//! with the number of junctions.
//!
//! The rounds come closer to the solution by twice the share of the voltage that is
//! lost on the way. That is always enough here, because a load gives up keeping its
//! power at a much smaller loss than half: see [`LOWEST_VOLTAGE`].
//!
//! Most loads ask for the same as in the step before. What a junction takes, seen through its
//! cable, is therefore only worked out again when one of the two is another number.
//!
//! [`LOWEST_VOLTAGE`]: super::loads::LOWEST_VOLTAGE

use std::ops::AddAssign;

use num_complex::Complex64;

/// A solution is good enough when no voltage moves more than this in a round, in V.
pub const TOLERANCE: f64 = 1e-6;

/// Far more than any network needs.
const MAX_ROUNDS: usize = 100;

/// L1, L2, L3 and neutral.
pub const CONDUCTORS: usize = 4;
pub const NEUTRAL: usize = 3;

const ZERO: Complex64 = Complex64::ZERO;

/// The voltage or the current of each conductor.
pub type Conductors = [Complex64; CONDUCTORS];

pub const DEAD: Conductors = [ZERO; CONDUCTORS];

/// How much current each conductor takes for the voltage of each conductor, in A/V.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Admittance([[Complex64; CONDUCTORS]; CONDUCTORS]);

impl Admittance {
    /// Something that takes `size` for each volt between two conductors.
    pub fn between(one: usize, other: usize, size: Complex64) -> Self {
        let mut admittance = Self::default();
        admittance.0[one][one] = size;
        admittance.0[other][other] = size;
        admittance.0[one][other] = -size;
        admittance.0[other][one] = -size;
        admittance
    }

    /// Three times `size`, from each phase to one point that is joined with nothing
    /// else, as in a three-phase motor.
    pub fn without_neutral(size: Complex64) -> Self {
        Self(std::array::from_fn(|row| {
            std::array::from_fn(|column| match (row, column) {
                (NEUTRAL, _) | (_, NEUTRAL) => ZERO,
                _ if row == column => size * (2.0 / 3.0),
                _ => size * (-1.0 / 3.0),
            })
        }))
    }

    pub fn current(&self, voltage: &Conductors) -> Conductors {
        self.0.map(|row| {
            let parts = row.iter().zip(voltage);
            parts
                .map(|(admittance, voltage)| admittance * voltage)
                .sum()
        })
    }

    /// The same as seen through a cable, with `impedance` in each conductor.
    fn through(&self, impedance: Complex64) -> Self {
        if impedance == ZERO {
            return *self;
        }
        // The current I through the cable is what is taken at the voltage behind it:
        // I = Y (V - Z I), so (1 + Y Z) I = Y V. Gaussian elimination needs no change
        // of rows, because nothing here gives power.
        let mut left = self.0.map(|row| row.map(|it| it * impedance));
        for (index, row) in left.iter_mut().enumerate() {
            row[index] += 1.0;
        }
        let mut right = self.0;
        for pivot in 0..CONDUCTORS {
            let inverse = left[pivot][pivot].inv();
            for row in pivot + 1..CONDUCTORS {
                let factor = left[row][pivot] * inverse;
                if factor == ZERO {
                    continue;
                }
                for column in pivot + 1..CONDUCTORS {
                    let above = left[pivot][column];
                    left[row][column] -= factor * above;
                }
                for column in 0..CONDUCTORS {
                    let above = right[pivot][column];
                    right[row][column] -= factor * above;
                }
            }
        }
        for row in (0..CONDUCTORS).rev() {
            let inverse = left[row][row].inv();
            for column in 0..CONDUCTORS {
                let mut sum = right[row][column];
                for below in row + 1..CONDUCTORS {
                    sum -= left[row][below] * right[below][column];
                }
                right[row][column] = sum * inverse;
            }
        }
        Self(right)
    }
}

impl AddAssign for Admittance {
    fn add_assign(&mut self, other: Self) {
        for (row, other) in self.0.iter_mut().zip(other.0) {
            for (one, other) in row.iter_mut().zip(other) {
                *one += other;
            }
        }
    }
}

/// What joins a junction with the one before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    /// The impedance of each conductor, in Ω.
    Closed(Complex64),
    Open,
}

/// How the solver ended.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use = "it says whether the solution is good enough"]
pub struct Outcome {
    /// How many times it went through the whole network.
    pub rounds: usize,
    /// How far a voltage moved in the last round, in V.
    pub error: f64,
}

impl Outcome {
    pub fn is_solved(&self) -> bool {
        self.error <= TOLERANCE
    }
}

/// The shape of a network, with its last solution. Junction 0 is the supply.
#[derive(Clone, Debug, Default)]
pub struct Solver {
    /// The junction before each one. It has a lower number. That of the supply is
    /// not used.
    before: Vec<usize>,
    voltages: Vec<Conductors>,
    /// What flows into each junction, for itself and for all behind it.
    currents: Vec<Conductors>,

    // Used within a round, and kept to save memory allocations.
    taken: Vec<Admittance>,
    links: Vec<Link>,
    /// What is seen of each junction through its link, and what it was worked out from.
    seen: Vec<Seen>,
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    link: Link,
    taken: Admittance,
    seen: Admittance,
}

impl Seen {
    /// Nothing is behind an open link.
    const NOTHING: Self = Self {
        link: Link::Open,
        taken: Admittance([[ZERO; CONDUCTORS]; CONDUCTORS]),
        seen: Admittance([[ZERO; CONDUCTORS]; CONDUCTORS]),
    };

    fn of(link: Link, taken: Admittance) -> Self {
        let seen = match link {
            Link::Closed(impedance) => taken.through(impedance),
            Link::Open => Admittance::default(),
        };
        Self { link, taken, seen }
    }
}

impl Solver {
    /// A network without voltage.
    ///
    /// # Panics
    /// If a junction does not come after the one before it.
    pub fn new(before: Vec<usize>) -> Self {
        let mut junctions = before.iter().enumerate().skip(1);
        assert!(junctions.all(|(junction, before)| *before < junction));
        let size = before.len();
        Self {
            before,
            voltages: vec![DEAD; size],
            currents: vec![DEAD; size],
            taken: vec![Admittance::default(); size],
            seen: vec![Seen::NOTHING; size],
            links: Vec::with_capacity(size),
        }
    }

    /// Lets the next solution start from these voltages, one for each junction.
    ///
    /// # Panics
    /// If there are more or fewer of them than junctions.
    pub fn start_from(&mut self, voltages: Vec<Conductors>) {
        assert_eq!(voltages.len(), self.voltages.len());
        self.voltages = voltages;
    }

    /// Of each junction, to the earth at the supply, in V.
    pub fn voltages(&self) -> &[Conductors] {
        &self.voltages
    }

    /// Into each junction, in A.
    pub fn currents(&self) -> &[Conductors] {
        &self.currents
    }

    /// Starts from the last solution. `link` tells what joins a junction with the one
    /// before it. `load` adds what the loads take at the given voltages, by junction.
    pub fn solve(
        &mut self,
        supply: Conductors,
        link: impl Fn(usize) -> Link,
        load: impl Fn(&[Conductors], &mut [Admittance]),
    ) -> Outcome {
        let size = self.before.len();
        self.links.clear();
        self.links.push(Link::Closed(ZERO));
        self.links.extend((1..size).map(link));
        self.voltages[0] = supply;
        let mut rounds = 0;
        loop {
            rounds += 1;
            self.taken.fill(Admittance::default());
            load(&self.voltages, &mut self.taken);
            for junction in (1..size).rev() {
                let (link, taken) = (self.links[junction], self.taken[junction]);
                let seen = &mut self.seen[junction];
                if seen.link != link || seen.taken != taken {
                    *seen = Seen::of(link, taken);
                }
                self.taken[self.before[junction]] += seen.seen;
            }
            self.currents[0] = self.taken[0].current(&supply);
            // The largest move of a voltage. Its square is enough to find it.
            let (mut largest, mut square) = (ZERO, 0.0);
            for junction in 1..size {
                let before = self.voltages[self.before[junction]];
                let current = self.seen[junction].seen.current(&before);
                let mut voltage = DEAD;
                if let Link::Closed(impedance) = self.links[junction] {
                    for (conductor, voltage) in voltage.iter_mut().enumerate() {
                        *voltage = before[conductor] - impedance * current[conductor];
                    }
                }
                for (new, old) in voltage.iter().zip(self.voltages[junction]) {
                    let moved = new - old;
                    if moved.norm_sqr() > square {
                        (largest, square) = (moved, moved.norm_sqr());
                    }
                }
                self.voltages[junction] = voltage;
                self.currents[junction] = current;
            }
            let error = largest.norm();
            if error <= TOLERANCE || rounds == MAX_ROUNDS {
                return Outcome { rounds, error };
            }
        }
    }
}
