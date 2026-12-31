//! The linear equations of a network: which potential each node must have, so that
//! what flows into it flows out of it.
//!
//! A pipe network has hundreds of nodes, but each is joined with only a few others.
//! Nodes are therefore taken out one at a time, those with the fewest links first.
//! The neighbours of a node that is taken out get links that let through as much as
//! the way over it did (star-mesh transform). This adds few links, so the work grows
//! about as fast as the network.
//!
//! Only positive numbers are added, multiplied and divided. A nearly shut valve
//! next to a wide pipe therefore loses no digits.

use std::collections::BTreeSet;

/// Equations for a fixed set of links. The numbers in them change in every round.
#[derive(Clone, Debug, Default)]
pub struct Equations {
    /// When each node is taken out.
    turns: Vec<usize>,
    /// Where the links of each turn start in `others`. One more at the end.
    starts: Vec<usize>,
    /// The turns of the nodes at the other end, which all come later.
    others: Vec<usize>,
    /// For each pair of links of a turn, in order: the link between their other ends.
    between: Vec<usize>,

    /// How much each link lets through for each unit of potential.
    links: Vec<f64>,
    /// The same to the ground, where the potential is zero.
    grounds: Vec<f64>,
    /// What flows into the node from outside, and in the end its potential.
    values: Vec<f64>,
    /// Everything that leads away from each node when its turn comes.
    totals: Vec<f64>,
}

impl Equations {
    /// `pairs` are the nodes, counted from zero, that are ever linked.
    pub fn new(size: usize, pairs: impl IntoIterator<Item = (usize, usize)>) -> Self {
        let mut linked = vec![BTreeSet::new(); size];
        for (a, b) in pairs {
            if a != b {
                linked[a].insert(b);
                linked[b].insert(a);
            }
        }
        let mut turns = vec![0; size];
        let mut left: BTreeSet<_> = (0..size).collect();
        let mut neighbours = Vec::with_capacity(size);
        for turn in 0..size {
            let fewest = left.iter().min_by_key(|it| linked[**it].len());
            let node = *fewest.expect("one is left for each turn");
            left.remove(&node);
            turns[node] = turn;
            let around = std::mem::take(&mut linked[node]);
            for one in &around {
                linked[*one].remove(&node);
                linked[*one].extend(around.iter().filter(|it| *it != one));
            }
            neighbours.push(around);
        }

        let mut starts = vec![0];
        let mut others = Vec::new();
        for around in neighbours {
            let mut around: Vec<_> = around.into_iter().map(|it| turns[it]).collect();
            around.sort_unstable();
            others.extend(around);
            starts.push(others.len());
        }
        let mut equations = Self {
            links: vec![0.0; others.len()],
            grounds: vec![0.0; size],
            values: vec![0.0; size],
            totals: vec![0.0; size],
            between: Vec::new(),
            turns,
            starts,
            others,
        };
        for turn in 0..size {
            let around = equations.around(turn);
            for (index, first) in around.clone().enumerate() {
                for second in around.clone().skip(index + 1) {
                    let (first, second) = (equations.others[first], equations.others[second]);
                    let link = equations.link_of_turns(first, second);
                    equations.between.push(link);
                }
            }
        }
        equations
    }

    fn around(&self, turn: usize) -> std::ops::Range<usize> {
        self.starts[turn]..self.starts[turn + 1]
    }

    fn link_of_turns(&self, first: usize, second: usize) -> usize {
        let around = self.around(first);
        let place = self.others[around.clone()].binary_search(&second);
        around.start + place.expect("the two are linked")
    }

    /// The number of the link between two nodes, which must be one of the pairs.
    pub fn link(&self, a: usize, b: usize) -> usize {
        let (a, b) = (self.turns[a], self.turns[b]);
        self.link_of_turns(a.min(b), a.max(b))
    }

    /// Starts anew, with no links and nothing that flows.
    pub fn clear(&mut self) {
        self.links.fill(0.0);
        self.grounds.fill(0.0);
        self.values.fill(0.0);
    }

    /// Lets more through a link. `conductance` must not be below zero.
    pub fn add_to_link(&mut self, link: usize, conductance: f64) {
        self.links[link] += conductance;
    }

    /// Lets more through from a node to the ground.
    pub fn add_to_ground(&mut self, node: usize, conductance: f64) {
        self.grounds[self.turns[node]] += conductance;
    }

    /// Lets `flow` into a node from outside.
    pub fn add_flow(&mut self, node: usize, flow: f64) {
        self.values[self.turns[node]] += flow;
    }

    /// Finds the potentials. From every node there must be a way to the ground.
    pub fn solve(&mut self) {
        let mut between = self.between.iter();
        for turn in 0..self.values.len() {
            let around = self.around(turn);
            let total = self.grounds[turn] + self.links[around.clone()].iter().sum::<f64>();
            self.totals[turn] = total;
            for first in around.clone() {
                let share = self.links[first] / total;
                let other = self.others[first];
                self.grounds[other] += share * self.grounds[turn];
                self.values[other] += share * self.values[turn];
                for second in first + 1..around.end {
                    let link = between.next().expect("every pair has a link");
                    self.links[*link] += share * self.links[second];
                }
            }
        }
        for turn in (0..self.values.len()).rev() {
            let around = self.around(turn);
            let flows = around.map(|it| self.links[it] * self.values[self.others[it]]);
            let flow = self.values[turn] + flows.sum::<f64>();
            self.values[turn] = flow / self.totals[turn];
        }
    }

    /// The potential of a node, after [`Self::solve`].
    pub fn potential(&self, node: usize) -> f64 {
        self.values[self.turns[node]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring with some chords. Every node must give away what flows into it.
    #[test]
    fn what_flows_in_flows_out() {
        const SIZE: usize = 40;
        let pairs: Vec<_> = (0..SIZE)
            .map(|it| (it, (it + 1) % SIZE))
            .chain((0..SIZE / 4).map(|it| (it, SIZE - 1 - 3 * it)))
            .collect();
        let mut equations = Equations::new(SIZE, pairs.iter().copied());
        // Far apart, as an open and a nearly shut valve.
        let conductances: Vec<_> = (0..pairs.len())
            .map(|it| 10_f64.powi((it * 7 % 13) as i32 - 9))
            .collect();
        let flow_into = |node: usize| (node * 5 % 11) as f64 - 5.0;
        // Twice, because the second time must not see anything of the first.
        for _ in 0..2 {
            equations.clear();
            for ((a, b), conductance) in pairs.iter().zip(&conductances) {
                equations.add_to_link(equations.link(*a, *b), *conductance);
            }
            equations.add_to_ground(7, 1.0);
            for node in 0..SIZE {
                equations.add_flow(node, flow_into(node));
            }
            equations.solve();
        }
        // All of it leaves at the ground.
        let total: f64 = (0..SIZE).map(flow_into).sum();
        assert!((equations.potential(7) - total).abs() < 1e-9);
        for node in 0..SIZE {
            let mut left = flow_into(node);
            let mut passed = left.abs();
            for ((a, b), conductance) in pairs.iter().zip(&conductances) {
                let flow = conductance * (equations.potential(*a) - equations.potential(*b));
                if *a == node {
                    left -= flow;
                }
                if *b == node {
                    left += flow;
                }
                passed += flow.abs();
            }
            if node == 7 {
                left -= equations.potential(7);
            }
            assert!(
                left.abs() < 1e-6 * passed,
                "node {node}: {left} of {passed}"
            );
        }
    }

    /// The reason for the order: a tree gets no links that it did not have.
    #[test]
    fn a_tree_gets_no_new_links() {
        let parents = (1..200).map(|node| (node, node / 3));
        let equations = Equations::new(200, parents);
        assert_eq!(equations.links.len(), 199);
    }
}
