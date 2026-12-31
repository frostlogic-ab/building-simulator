//! The temperature of the water on its way through the network.
//!
//! In each step the water is followed in the direction that it flows. Where flows
//! meet, they mix. A junction holds no water, so what arrives leaves in the same
//! step.
//!
//! Every circuit goes round, so there is no first place to begin at. But what leaves
//! a pipe was in it before, and what leaves a heat source has the temperature of
//! that, as has what comes from the street. The water is followed from there. What
//! leaves an exchanger is known only
//! after the heat in it has been calculated, in the middle of the step.
//!
//! There are two ways round without a pipe, for example inside one piece of
//! equipment. They need a temperature from the step before:
//!
//! - **From an exchanger to itself or the next.** The next step gets the water that
//!   left in this one.
//! - **Through valves and pumps only.** One junction keeps its temperature for a
//!   step longer.

use super::parts::Part;
use crate::model::connection::End;
use crate::model::moment::{Owner, Restoring, SavedMoment};
use crate::physics::media::{WATER_DENSITY, Water, water_expansion};
use crate::physics::network::Network;

/// A flow below this carries no heat, in kg/s. It is what rounding leaves in a
/// branch where nothing flows, and less than 0.001 W.
const NOTHING: f64 = 1e-9;
/// Water that flows slower than this stands still, in kg/s: about 3 l in a year.
const STILL: f64 = 1e-7;

/// The water in every junction, in the order of the network.
#[derive(Clone, Debug)]
pub struct Heat {
    junctions: Vec<Junction>,
    /// The present step for each branch.
    ways: Vec<Way>,
    /// Junctions whose water has yet to be followed on.
    ready: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Junction {
    /// In °C.
    temperature: f64,
    /// The branches that start or end here.
    touching: Vec<usize>,
    /// The first junction that it can ever be joined with.
    circuit: usize,

    // The present step.
    is_known: bool,
    /// How many branches have yet to bring their water here.
    waiting: usize,
    /// kg/s.
    arrived: f64,
    /// kg/s · °C.
    heat: f64,
}

#[derive(Clone, Copy, Debug)]
struct Way {
    from: usize,
    to: usize,
    /// kg/s.
    flow: f64,
    /// Whether its water has arrived at the outlet.
    is_done: bool,
}

impl Way {
    fn inlet(&self) -> usize {
        if self.flow < 0.0 { self.to } else { self.from }
    }

    fn outlet(&self) -> usize {
        if self.flow < 0.0 { self.from } else { self.to }
    }

    fn has_flow(&self) -> bool {
        self.flow != 0.0
    }

    fn is_left(&self) -> bool {
        self.has_flow() && !self.is_done
    }
}

/// Of the water in a junction, in a saved moment.
fn name_of(place: &End) -> String {
    format!("water at {}", place.port)
}

impl Heat {
    pub fn new(network: &Network<Part>, temperature: f64) -> Self {
        let ends = network.solver().ends();
        let mut junctions: Vec<_> = (0..network.junctions().len())
            .map(|index| Junction {
                temperature,
                touching: Vec::new(),
                circuit: index,
                is_known: false,
                waiting: 0,
                arrived: 0.0,
                heat: 0.0,
            })
            .collect();
        for (index, (from, to)) in ends.iter().enumerate() {
            junctions[*from].touching.push(index);
            if to != from {
                junctions[*to].touching.push(index);
            }
        }
        for first in 0..junctions.len() {
            let mut joined = vec![first];
            while let Some(junction) = joined.pop() {
                for index in junctions[junction].touching.clone() {
                    let (from, to) = ends[index];
                    let other = if from == junction { to } else { from };
                    if junctions[other].circuit > first {
                        junctions[other].circuit = first;
                        joined.push(other);
                    }
                }
            }
        }
        let ways = ends.iter().map(|(from, to)| Way {
            from: *from,
            to: *to,
            flow: 0.0,
            is_done: false,
        });
        Self {
            junctions,
            ways: ways.collect(),
            ready: Vec::new(),
        }
    }

    /// The water in each junction that was there keeps its temperature. `places`
    /// are the junctions of `old`.
    pub fn continue_from(&mut self, network: &Network<Part>, old: &Self, places: &[End]) {
        for (junction, place) in self.junctions.iter_mut().zip(network.junctions()) {
            if let Ok(index) = places.binary_search(place) {
                junction.temperature = old.junctions[index].temperature;
            }
        }
    }

    pub fn save_in(&self, network: &Network<Part>, moment: &mut SavedMoment) {
        for (junction, place) in self.junctions.iter().zip(network.junctions()) {
            moment.put_value(place.into(), name_of(place), &junction.temperature);
        }
    }

    pub fn restore_from(&mut self, network: &Network<Part>, saved: &mut Restoring) {
        for (junction, place) in self.junctions.iter_mut().zip(network.junctions()) {
            if let Some(temperature) = saved.read(Owner::from(place), &name_of(place)) {
                junction.temperature = temperature;
            }
        }
    }

    /// The flow through a branch in the last step, in kg/s. It is exactly zero where
    /// nothing flows.
    pub fn flow(&self, branch: usize) -> f64 {
        self.ways[branch].flow
    }

    /// Lets a branch keep the flow of the last step, until the next one has found it
    /// anew. The heat does not depend on it.
    pub fn keep_flow(&mut self, branch: usize, flow: f64) {
        self.ways[branch].flow = flow;
    }

    /// In °C.
    pub fn temperature(&self, junction: usize) -> f64 {
        self.junctions[junction].temperature
    }

    /// Follows the water until it is known what enters every exchanger.
    pub fn begin(&mut self, network: &mut Network<Part>) {
        for junction in &mut self.junctions {
            junction.waiting = 0;
            junction.arrived = 0.0;
            junction.heat = 0.0;
        }
        for (way, flow) in self.ways.iter_mut().zip(network.solver().flows()) {
            way.flow = if flow.abs() < NOTHING { 0.0 } else { *flow };
            way.is_done = false;
            if way.has_flow() {
                self.junctions[way.outlet()].waiting += 1;
            }
        }
        self.ready.clear();
        for (index, junction) in self.junctions.iter_mut().enumerate() {
            junction.is_known = junction.waiting == 0;
            if junction.is_known {
                self.ready.push(index);
            }
        }

        for index in 0..self.ways.len() {
            let flow = self.ways[index].flow;
            let leaving = match &mut network.branches_for_heat()[index].part {
                Part::Exchanger(it) => {
                    it.entering.flow = flow.abs();
                    it.given = None;
                    None
                }
                _ if flow == 0.0 => None,
                Part::Pipe(it) if it.holds(flow) => Some(it.draw(flow)),
                Part::HeatSource(it) => Some(it.send_flow(flow.abs()).temperature),
                Part::WaterMain(it) if flow > 0.0 => Some(it.temperature),
                _ => None,
            };
            if let Some(temperature) = leaving {
                self.arrive(index, temperature);
            }
        }
        self.follow(network);
        for index in 0..self.ways.len() {
            if !matches!(network.branches()[index].part, Part::Exchanger(_)) {
                continue;
            }
            let inlet = self.ways[index].inlet();
            // Without a flow, the last known temperature is good enough.
            while self.ways[index].has_flow() && !self.junctions[inlet].is_known {
                if !self.repeat_an_exchanger(network, inlet) {
                    self.repeat(inlet);
                }
                self.follow(network);
            }
            if let Part::Exchanger(it) = &mut network.branches_for_heat()[index].part {
                it.entering.temperature = self.junctions[inlet].temperature;
            }
        }
    }

    /// Follows the water from the exchangers, and ends the step for every part.
    pub fn end(&mut self, network: &mut Network<Part>) {
        for index in 0..self.ways.len() {
            let Part::Exchanger(it) = &mut network.branches_for_heat()[index].part else {
                continue;
            };
            it.leaving = it.given.take().unwrap_or(it.entering.temperature);
            let leaving = it.leaving;
            if self.ways[index].is_left() {
                self.arrive(index, leaving);
            }
        }
        self.follow(network);
        for index in 0..self.ways.len() {
            if self.ways[index].is_left() {
                self.repeat(self.ways[index].inlet());
                self.follow(network);
            }
        }

        for (way, branch) in self.ways.iter().zip(network.branches_for_heat()) {
            let entering = Water {
                flow: way.flow.abs(),
                temperature: self.junctions[way.inlet()].temperature,
            };
            match &mut branch.part {
                Part::Pipe(it) => {
                    if it.has_drawn() {
                        it.fill(way.flow, entering.temperature);
                    }
                    it.cool(way.has_flow());
                }
                Part::Pump(it) if !way.has_flow() => {
                    it.step(0.0, entering.temperature);
                }
                Part::HeatSource(it) => {
                    if !way.has_flow() {
                        it.send_flow(0.0);
                    }
                    it.take_back(entering);
                }
                Part::WaterMain(it) => {
                    let is_from_street = way.flow > 0.0;
                    let entering = entering.temperature;
                    let temperature = if is_from_street {
                        it.temperature
                    } else {
                        entering
                    };
                    it.pass(way.flow, temperature);
                }
                Part::Outlet(it) => it.pour(way.flow, entering.temperature),
                _ => {}
            }
        }
        self.settle(network);
        self.expand(network);
    }

    fn arrive(&mut self, way: usize, temperature: f64) {
        let way = &mut self.ways[way];
        way.is_done = true;
        let index = way.outlet();
        let junction = &mut self.junctions[index];
        junction.arrived += way.flow.abs();
        junction.heat += way.flow.abs() * temperature;
        junction.waiting -= 1;
        if junction.waiting == 0 {
            junction.temperature = junction.heat / junction.arrived;
            if !junction.is_known {
                junction.is_known = true;
                self.ready.push(index);
            }
        }
    }

    /// Follows the water on from every junction where it is known, except through
    /// exchangers.
    fn follow(&mut self, network: &mut Network<Part>) {
        while let Some(junction) = self.ready.pop() {
            let temperature = self.junctions[junction].temperature;
            for touching in 0..self.junctions[junction].touching.len() {
                let index = self.junctions[junction].touching[touching];
                let way = self.ways[index];
                if !way.is_left() || way.inlet() != junction {
                    continue;
                }
                let leaving = match &mut network.branches_for_heat()[index].part {
                    Part::Exchanger(_) => continue,
                    Part::Pump(it) => it.step(way.flow, temperature),
                    Part::Pipe(it) => it.flush(way.flow, temperature),
                    Part::Valve(_) | Part::WaterMain(_) | Part::Outlet(_) => temperature,
                    Part::HeatSource(_) | Part::ExpansionVessel(_) => {
                        unreachable!("its water has arrived, or there is none")
                    }
                };
                self.arrive(index, leaving);
            }
        }
    }

    /// Lets a junction keep its temperature from the step before.
    fn repeat(&mut self, junction: usize) {
        self.junctions[junction].is_known = true;
        self.ready.push(junction);
    }

    /// Finds an exchanger whose water flows to `junction`, and lets as warm water
    /// leave it as in the step before. False when there is none.
    fn repeat_an_exchanger(&mut self, network: &Network<Part>, junction: usize) -> bool {
        let mut has_seen = vec![false; self.junctions.len()];
        has_seen[junction] = true;
        let mut upstream = vec![junction];
        while let Some(junction) = upstream.pop() {
            for index in self.junctions[junction].touching.clone() {
                let way = self.ways[index];
                if !way.is_left() || way.outlet() != junction {
                    continue;
                }
                if let Part::Exchanger(it) = &network.branches()[index].part {
                    self.arrive(index, it.leaving);
                    return true;
                }
                if !std::mem::replace(&mut has_seen[way.inlet()], true) {
                    upstream.push(way.inlet());
                }
            }
        }
        false
    }

    /// Water that stands still in a junction gets the temperature of the exchanger
    /// that it comes from, or else of the pipes that end there.
    fn settle(&mut self, network: &Network<Part>) {
        for (index, junction) in self.junctions.iter_mut().enumerate() {
            if junction.arrived >= STILL {
                continue;
            }
            let (mut pipes, mut sum) = (0, 0.0);
            let mut exchanger = None;
            for touching in &junction.touching {
                let is_end = self.ways[*touching].to == index;
                match &network.branches()[*touching].part {
                    Part::Exchanger(it) if is_end => exchanger = Some(it.leaving),
                    Part::Pipe(it) => {
                        sum += it.temperature_at(is_end);
                        pipes += 1;
                    }
                    _ => {}
                }
            }
            if let Some(temperature) = exchanger {
                junction.temperature = temperature;
            } else if pipes > 0 {
                junction.temperature = sum / f64::from(pipes);
            }
        }
    }

    /// Gives each expansion vessel what the water of its circuit has expanded.
    fn expand(&self, network: &mut Network<Part>) {
        for index in 0..self.ways.len() {
            if !matches!(network.branches()[index].part, Part::ExpansionVessel(_)) {
                continue;
            }
            let circuit = |index: usize| self.junctions[self.ways[index].from].circuit;
            let branches = network.branches().iter().enumerate();
            let same = branches.filter(|(it, _)| circuit(*it) == circuit(index));
            let expansions = same.map(|(_, it)| match &it.part {
                Part::Pipe(it) => it.mass() * water_expansion(it.temperature()),
                Part::Exchanger(it) => it.mass * water_expansion(it.leaving),
                _ => 0.0,
            });
            let expansion = expansions.sum::<f64>() / WATER_DENSITY;
            if let Part::ExpansionVessel(it) = &mut network.branches_for_heat()[index].part {
                it.take(expansion);
            }
        }
    }
}
