//! Linear equations for cells that each touch only a few others.
//!
//! The cells are taken out one after the other, the one with the fewest neighbours
//! first. Which places that fills is found once, when the circuit is put together. The
//! work then grows with the number of cells, and not with its cube.
//!
//! The equations are not turned around on the way. That is only right when the diagonal
//! outweighs the rest of its column or its row, as it does here: what leaves a cell
//! arrives in another one.

use std::collections::{BTreeMap, BTreeSet};

/// A place in the matrix.
#[derive(Clone, Copy, Debug)]
enum Place {
    Diagonal(usize),
    /// In the row of the cell that is taken out first.
    Upper(usize),
    /// In its column.
    Lower(usize),
}

#[derive(Clone, Debug)]
struct Pivot {
    cell: usize,
    /// The neighbours that it has when it is taken out.
    others: Vec<usize>,
    /// Where its first neighbour is in `upper` and `lower`.
    first: usize,
    /// What changes when it is taken out, for each pair of neighbours.
    fills: Vec<Place>,
}

/// The equations, for one set of joined cells.
#[derive(Clone, Debug)]
pub struct Equations {
    pivots: Vec<Pivot>,
    places: BTreeMap<(usize, usize), Place>,
    diagonal: Vec<f64>,
    upper: Vec<f64>,
    lower: Vec<f64>,
    pub right: Vec<f64>,
}

/// Where a pair of cells is in the equations.
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    /// In the row of the first cell.
    first: Place,
    /// In the row of the second one.
    second: Place,
}

impl Equations {
    /// For `count` cells that are joined by `pairs`.
    pub fn new(count: usize, pairs: &[(usize, usize)]) -> Self {
        let mut neighbours = vec![BTreeSet::new(); count];
        for (a, b) in pairs {
            if a != b {
                neighbours[*a].insert(*b);
                neighbours[*b].insert(*a);
            }
        }
        let mut order = vec![usize::MAX; count];
        let mut taken = Vec::with_capacity(count);
        for turn in 0..count {
            let left = (0..count).filter(|it| order[*it] == usize::MAX);
            let cell = left
                .min_by_key(|it| neighbours[*it].len())
                .expect("a cell is left");
            order[cell] = turn;
            let others: Vec<_> = neighbours[cell].iter().copied().collect();
            for a in &others {
                neighbours[*a].remove(&cell);
                neighbours[*a].extend(others.iter().filter(|it| *it != a));
            }
            taken.push((cell, others));
        }

        let mut places = BTreeMap::new();
        let mut first = 0;
        let mut pivots = Vec::with_capacity(count);
        for (cell, others) in taken {
            places.insert((cell, cell), Place::Diagonal(cell));
            for (index, other) in others.iter().enumerate() {
                places.insert((cell, *other), Place::Upper(first + index));
                places.insert((*other, cell), Place::Lower(first + index));
            }
            let start = first;
            first += others.len();
            pivots.push(Pivot {
                cell,
                others,
                first: start,
                fills: Vec::new(),
            });
        }
        for pivot in &mut pivots {
            for row in &pivot.others {
                let columns = pivot.others.iter();
                pivot
                    .fills
                    .extend(columns.map(|column| places[&(*row, *column)]));
            }
        }
        Self {
            pivots,
            places,
            diagonal: vec![0.0; count],
            upper: vec![0.0; first],
            lower: vec![0.0; first],
            right: vec![0.0; count],
        }
    }

    pub fn pair(&self, a: usize, b: usize) -> Pair {
        Pair {
            first: self.places[&(a, b)],
            second: self.places[&(b, a)],
        }
    }

    pub fn clear(&mut self) {
        for list in [
            &mut self.diagonal,
            &mut self.upper,
            &mut self.lower,
            &mut self.right,
        ] {
            list.fill(0.0);
        }
    }

    pub fn add(&mut self, cell: usize, value: f64) {
        self.diagonal[cell] += value;
    }

    /// Adds to the row of the first cell of `pair`, in the column of the second.
    pub fn add_to_first(&mut self, pair: Pair, value: f64) {
        *self.at(pair.first) += value;
    }

    /// Adds to the row of the second cell of `pair`, in the column of the first.
    pub fn add_to_second(&mut self, pair: Pair, value: f64) {
        *self.at(pair.second) += value;
    }

    fn at(&mut self, place: Place) -> &mut f64 {
        match place {
            Place::Diagonal(index) => &mut self.diagonal[index],
            Place::Upper(index) => &mut self.upper[index],
            Place::Lower(index) => &mut self.lower[index],
        }
    }

    /// Puts the solution in `right`.
    pub fn solve(&mut self) {
        let Self {
            pivots,
            diagonal,
            upper,
            lower,
            right,
            ..
        } = self;
        for pivot in pivots.iter() {
            let mut fills = pivot.fills.iter();
            for (index, row) in pivot.others.iter().enumerate() {
                let factor = lower[pivot.first + index] / diagonal[pivot.cell];
                right[*row] -= factor * right[pivot.cell];
                for column in 0..pivot.others.len() {
                    let change = factor * upper[pivot.first + column];
                    match fills.next().expect("one for each pair") {
                        Place::Diagonal(it) => diagonal[*it] -= change,
                        Place::Upper(it) => upper[*it] -= change,
                        Place::Lower(it) => lower[*it] -= change,
                    }
                }
            }
        }
        for pivot in pivots.iter().rev() {
            let others = pivot.others.iter().zip(&upper[pivot.first..]);
            let known: f64 = others.map(|(it, factor)| right[*it] * factor).sum();
            right[pivot.cell] = (right[pivot.cell] - known) / diagonal[pivot.cell];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_solution_fits_the_equations() {
        // A ring with a branch and a cell that touches nothing.
        let pairs = [(0, 1), (1, 2), (2, 3), (3, 0), (2, 4), (4, 5), (1, 0)];
        let mut equations = Equations::new(7, &pairs);
        let mut matrix = [[0.0; 7]; 7];
        for (cell, row) in matrix.iter_mut().enumerate() {
            row[cell] = 5.0 + cell as f64;
            equations.add(cell, row[cell]);
            equations.right[cell] = 1.0 - cell as f64;
        }
        for (index, (a, b)) in pairs.into_iter().enumerate() {
            let pair = equations.pair(a, b);
            let value = 0.5 + 0.1 * index as f64;
            matrix[a][b] -= value;
            matrix[b][a] -= 2.0 * value;
            equations.add_to_first(pair, -value);
            equations.add_to_second(pair, -2.0 * value);
        }
        equations.solve();
        for (cell, row) in matrix.iter().enumerate() {
            let sum: f64 = row.iter().zip(&equations.right).map(|(a, b)| a * b).sum();
            assert!((sum - (1.0 - cell as f64)).abs() < 1e-12, "{cell}: {sum}");
        }
    }
}
