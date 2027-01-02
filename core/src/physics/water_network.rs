//! Pressure, flow and temperature of the water, solved across the whole building in
//! every step.
//!
//! Water flows in branches that meet in junctions. The pipes come from the water
//! connections of the building, and the parts inside the equipment from the
//! equipment itself. Circuits that nothing joins can be in one network: each has a
//! solution of its own.
//!
//! A circuit goes round, and a network of tap water is open: water comes in from a
//! [`WaterMain`] in the street, and runs out through [`Outlet`]s.
//!
//! In each step, set the speed of the pumps and the opening of the valves. Then:
//!
//! 1. [`WaterNetwork::begin_step`] finds the flows, and brings water to every part
//!    that gives heat to something else, such as a coil.
//! 2. Read what is [`entering`](WaterNetwork::entering) each of those parts, and say
//!    how warm it is [`leaving`](WaterNetwork::set_leaving).
//! 3. [`WaterNetwork::end_step`] brings the water on.
//!
//! Water weighs the same at all temperatures here, so warm water does not rise by
//! itself. Only an expansion vessel feels that it takes more room.

mod heat;
mod open;
mod parts;
mod pipe;

pub use super::network::losses::Drive;
pub use super::network::{BranchId, Outcome};
pub use open::{Outlet, WaterMain};
pub use parts::{
    Exchanger, ExpansionVessel, ImpossibleVessel, Part, Pump, PumpSize, Valve, ValveKind,
    VesselSize,
};
pub use pipe::Pipe;

use std::collections::BTreeSet;

use super::balance::{HeatReport, Side};
use super::media::{WATER_DENSITY, Water};
use super::network::{self, Network, Passing, state_name};
use crate::model::Building;
use crate::model::connection::{Connection, End, Medium};
use crate::model::moment::{Owner, Restoring, SavedMoment};
use crate::model::values::Value;
use heat::Heat;

/// A flow of 1 l/s, in kg/s.
pub const LITRE_PER_SECOND: f64 = WATER_DENSITY / 1000.0;

/// A part between two junctions.
pub type Branch = network::Branch<Part>;

/// What a pipe or a pump loses heat to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surroundings {
    /// °C.
    pub temperature: f64,
    /// Whether that is a part of the building, which must report the same heat.
    pub side: Side,
}

impl Default for Surroundings {
    /// A place outside the modelled rooms. Assumption: it has 20 °C, whatever is
    /// lost there.
    fn default() -> Self {
        Self {
            temperature: 20.0,
            side: Side::Outside,
        }
    }
}

/// All water in the building that is joined, or that can be.
#[derive(Clone, Debug)]
pub struct WaterNetwork {
    network: Network<Part>,
    heat: Heat,
    /// Of new water, in °C.
    temperature: f64,
}

impl WaterNetwork {
    /// The parts inside the equipment, without any pipes between them. The water
    /// stands still and has `temperature`, in °C.
    ///
    /// # Panics
    /// If two parts have the same id, or if one has the id of a pipe.
    pub fn new(inside: Vec<Branch>, temperature: f64) -> Self {
        let open = open_ends(&inside);
        let network = Network::new(inside, |it| open.contains(it));
        Self {
            heat: Heat::new(&network, temperature),
            network,
            temperature,
        }
    }

    /// Joins the parts with the water connections of `building`, instead of those
    /// there were before. The parts inside the equipment stay as they are.
    pub fn connect(&mut self, building: &Building) {
        let connections = building.connections().iter();
        let pipes = connections.filter(|it| it.medium == Medium::Water);
        let pipes = pipes.map(|it| pipe(it, self.temperature)).collect();
        let places = self.network.junctions().to_vec();
        let open = open_ends(self.network.branches());
        self.network.connect(pipes, |it| open.contains(it));
        let old = std::mem::replace(&mut self.heat, Heat::new(&self.network, self.temperature));
        self.heat.continue_from(&self.network, &old, &places);
    }

    /// Continues from `old`, the network before a change of the building. What was
    /// there keeps its temperature, and a pump its speed, also with another size.
    pub fn continue_from(&mut self, old: &Self) {
        for branch in self.network.branches_mut() {
            match (&mut branch.part, old.part(&branch.id)) {
                (Part::Pump(it), Some(Part::Pump(old))) => it.replace(old),
                (Part::Pipe(it), Some(Part::Pipe(old))) => it.replace(old),
                (Part::Exchanger(it), Some(Part::Exchanger(old))) => it.replace(old),
                (Part::Valve(it), Some(Part::Valve(old))) => it.set_opening(old.opening()),
                _ => {}
            }
        }
        self.network.start_from(&old.network);
        self.heat
            .continue_from(&self.network, &old.heat, old.network.junctions());
        for (index, branch) in self.network.branches().iter().enumerate() {
            if let Some(before) = old.network.find(&branch.id) {
                self.heat.keep_flow(index, old.heat.flow(before));
            }
        }
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for branch in self.network.branches() {
            if let Some(part) = branch.part.state() {
                moment.put(Owner::from(&branch.id), state_name(&branch.id), part);
            }
        }
        self.network.save_in("water", moment);
        self.heat.save_in(&self.network, moment);
    }

    /// What the pipes and pumps lose heat to is not in it. See
    /// [`Self::set_surroundings`].
    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for branch in self.network.branches_mut() {
            if let Some(part) = branch.part.state_mut() {
                saved.restore(Owner::from(&branch.id), &state_name(&branch.id), part);
            }
        }
        self.network.restore_from("water", saved);
        self.heat.restore_from(&self.network, saved);
    }

    /// Finds the pressures and flows for the present speeds and openings, starting
    /// from the last ones, or from still water after a change of the network. Then
    /// brings water to every [`Exchanger`].
    pub fn begin_step(&mut self) -> Outcome {
        let outcome = self.network.solve(Part::is_shut, Part::loss);
        self.heat.begin(&mut self.network);
        outcome
    }

    /// The water that enters an exchanger in this step, whichever way it flows.
    pub fn entering(&self, id: &BranchId) -> Option<Water> {
        match self.part(id)? {
            Part::Exchanger(it) => Some(it.entering),
            _ => None,
        }
    }

    /// Says how warm the water is that leaves an exchanger in this step, in °C.
    /// Without this, it leaves as warm as it entered.
    ///
    /// # Panics
    /// If there is no exchanger with this id.
    pub fn set_leaving(&mut self, id: &BranchId, temperature: f64) {
        match self.network.part_for_heat(id) {
            Some(Part::Exchanger(it)) => it.given = Some(temperature),
            other => panic!("{id:?} is {other:?}"),
        }
    }

    /// Brings the water on from the exchangers, and lets it cool on its way.
    pub fn end_step(&mut self) {
        self.heat.end(&mut self.network);
    }

    /// Every branch with its flow from start to end, in kg/s. Below zero, the water
    /// flows the other way.
    pub fn flows(&self) -> impl Iterator<Item = (&Branch, f64)> {
        self.network.flows()
    }

    /// The flow in one branch, in kg/s.
    pub fn flow(&self, id: &BranchId) -> Option<f64> {
        self.network.flow(id)
    }

    /// What passed through every branch in the last step, also if the building has
    /// changed since. The temperatures are those of the water in the branch, also where
    /// it stands still.
    pub fn passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        let ends = self.network.solver().ends().iter();
        let branches = self.network.branches().iter().zip(ends).enumerate();
        branches.map(|(index, (branch, (from, to)))| {
            let flow = self.heat.flow(index);
            let is_still = flow == 0.0;
            let (start, end) = match &branch.part {
                Part::Pipe(it) => (it.temperature_at(false), it.temperature_at(true)),
                Part::Exchanger(it) if is_still => (it.leaving, it.leaving),
                // It holds next to no water, so nothing has reached the other side.
                Part::Valve(_) if is_still => (self.temperature(*from), self.temperature(*from)),
                // One of their ends is in the open air.
                Part::WaterMain(_) => (self.temperature(*to), self.temperature(*to)),
                Part::Outlet(_) => (self.temperature(*from), self.temperature(*from)),
                _ => (self.temperature(*from), self.temperature(*to)),
            };
            (&branch.id, Passing { flow, start, end })
        })
    }

    /// The pressure in a junction, in Pa above the air outside the pipes. Without an
    /// open way to an expansion vessel or the street, only differences between pressures
    /// mean something. With several, the first one decides.
    pub fn pressure(&self, junction: &End) -> Option<f64> {
        let index = self.network.find_junction(junction)?;
        let solver = self.network.solver();
        let pressures = solver.pressures();
        let branches = self.network.branches().iter().zip(solver.ends());
        for (branch, (at, inside)) in branches {
            if let Part::ExpansionVessel(vessel) = &branch.part {
                if index == *inside {
                    return Some(vessel.pressure());
                }
                if solver.are_joined(index, *at) {
                    return Some(pressures[index] - pressures[*at] + vessel.pressure());
                }
            }
        }
        Some(pressures[index])
    }

    /// The pressure that is lost from the start of a branch to its end, in Pa.
    /// Below zero, it is a pump that gives pressure.
    pub fn pressure_drop(&self, id: &BranchId) -> Option<f64> {
        self.network.pressure_drop(id)
    }

    /// The number of a junction, for [`Self::temperature`].
    pub fn find(&self, junction: &End) -> Option<usize> {
        self.network.find_junction(junction)
    }

    /// Of the water in a junction, in °C. Where it stands still, it is that of the
    /// coil or the pipe beside it.
    pub fn temperature(&self, junction: usize) -> f64 {
        self.heat.temperature(junction)
    }

    pub fn part(&self, id: &BranchId) -> Option<&Part> {
        self.network.part(id)
    }

    /// To set a speed or an opening.
    pub fn part_mut(&mut self, id: &BranchId) -> Option<&mut Part> {
        self.network.part_mut(id)
    }

    /// Says what a pipe or a pump loses heat to from now on. All others lose none.
    pub fn set_surroundings(&mut self, id: &BranchId, surroundings: Surroundings) {
        match self.network.part_for_heat(id) {
            Some(Part::Pipe(it)) => it.surroundings = surroundings,
            Some(Part::Pump(it)) => it.surroundings = surroundings,
            _ => {}
        }
    }

    /// The heat that a pipe or a pump gave to its surroundings in the last step, in
    /// W.
    pub fn heat_lost(&self, id: &BranchId) -> f64 {
        match self.part(id) {
            Some(Part::Pipe(it)) => it.heat_lost(),
            Some(Part::Pump(it)) => it.heat_lost(),
            _ => 0.0,
        }
    }

    /// One report for each pipe, pump, heat source, water main and side of a tap. Whoever calculates the heat
    /// of an exchanger reports it.
    pub fn heat_reports(&self) -> impl Iterator<Item = HeatReport> {
        self.network.branches().iter().filter_map(|branch| {
            let name = match &branch.id {
                BranchId::Connection(id) => format!("pipe {id}"),
                BranchId::Inside {
                    equipment, part, ..
                } => format!("{equipment}/{part}"),
                BranchId::Opening { .. } => unreachable!("only air passes an opening"),
            };
            match &branch.part {
                Part::Pump(it) => Some(it.heat_report(name)),
                Part::Pipe(it) => Some(it.heat_report(name)),
                Part::HeatSource(it) => Some(it.heat_report(name)),
                Part::WaterMain(it) => Some(it.heat_report(name)),
                Part::Outlet(it) => Some(it.heat_report(branch.id.to_string())),
                Part::Valve(_) | Part::ExpansionVessel(_) | Part::Exchanger(_) => None,
            }
        })
    }
}

/// Every place in the open air, where the pressure is always zero.
fn open_ends(branches: &[Branch]) -> BTreeSet<End> {
    let ends = branches.iter().filter_map(|it| match it.part {
        Part::WaterMain(_) => Some(it.from.clone()),
        Part::Outlet(_) => Some(it.to.clone()),
        _ => None,
    });
    ends.collect()
}

/// The pipe of a water connection.
fn pipe(connection: &Connection, temperature: f64) -> Branch {
    let metres = |size: &str| match connection.sizes[size].value {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the building is checked"),
    };
    let pipe = Pipe::new(metres("length"), metres("diameter") / 1000.0, temperature);
    Branch {
        id: BranchId::Connection(connection.id.clone()),
        from: connection.from.clone(),
        to: connection.to.clone(),
        part: Part::Pipe(pipe),
    }
}
