//! Refrigerant circuits: pressure, flow and heat, solved for each whole circuit.
//!
//! A [`Circuit`] is made of [`Branch`]es that meet in places, as the air network is.
//! Any number of compressors, evaporators and condensers can be joined in any way. The
//! refrigerant is only a table, so every kind works that has one.
//!
//! # Method
//!
//! The circuit is divided into cells: one for each place where parts meet, one for each
//! receiver, and one for each section of a heat exchanger. A cell has a fixed volume, and
//! a mass and a heat that change only by what flows in and out. Nothing is therefore lost
//! or made, however rough the rest is.
//!
//! Pressures in a circuit change within milliseconds and temperatures within minutes. So
//! each step of 0.5 s is cut into smaller ones, and in each of these:
//!
//! 1. **Pressures.** All of them are found together, so that the refrigerant in each cell
//!    fills its volume after the flows between the cells. A small error is left, because
//!    the equations are straight lines. The next small step takes it away.
//! 2. **Heat.** The enthalpies are found together too, with the flows that follow from the
//!    pressures. Each flow carries the enthalpy of the cell that it leaves.
//!
//! If a small step would lead out of the table, empty a cell or fill it badly, it is taken
//! in halves.
//!
//! In each step, set the speed of the compressors and the opening of the valves, let the
//! air and the water [`pass`](Circuit::pass) the heat exchangers, and then call
//! [`Circuit::step`].
//!
//! A [`Part::SafetyValve`] is the only way out. What leaves there is lost, with its heat.
//!
//! Not included: the height of the pipes, oil, and heat through the walls of pipes,
//! receivers and compressors.

mod compressor;
mod equations;
mod heat_exchanger;
mod passage;
mod receiver;
mod table;

use std::collections::BTreeSet;
use std::sync::Arc;

pub use compressor::{Compressor, CompressorSize};
pub use heat_exchanger::{
    Around, HeatExchanger, HeatExchangerSize, ImpossibleHeatExchanger, SECTIONS, Stream,
};
pub use passage::{ExpansionValve, Pipe, SafetyValve, Width};
pub use receiver::{Overfilled, Receiver};
pub use table::{Critical, KELVIN, Phase, Refrigerant, Saturation, State};

use super::balance::{HeatReport, Side};
pub use super::network::BranchId;
use super::network::{self, state_name};
use crate::clock::STEP;
use crate::model::connection::End;
use crate::model::moment::{Owner, Restoring, SavedMoment, stored};
use compressor::Pumped;
use equations::{Equations, Pair};

/// A step is cut into this many small ones.
const SMALL_STEPS: u32 = 10;

/// A small step is halved this many times at most.
const HALVINGS: u32 = 6;

/// A small step is halved if a cell is off by more than this after it, as a share of its
/// volume, and by more than before.
const LARGEST_ERROR: f64 = 0.05;

/// The volume where parts meet, besides that of the pipes, in m³. Assumption: that of
/// the fittings.
const FITTINGS: f64 = 2e-5;

/// Below this pressure drop, in Pa, a flow rises evenly with it. A square root would be
/// infinitely steep at zero.
const EVEN_BELOW: f64 = 10.0;

/// The least that a cell gives way, as a share of its volume for each Pa. It is far less
/// than any liquid does. Between two rows of the table, the slopes are not exact.
const STIFFEST: f64 = 1e-10;

/// See `Circuit::find_pressures`. As a share of the volume that a kg has in the cell.
const LEAST_ROOM: f64 = 0.1;

/// A part between two places.
pub type Branch = network::Branch<Part>;

#[derive(Clone, Debug)]
pub enum Part {
    Compressor(Compressor),
    ExpansionValve(ExpansionValve),
    HeatExchanger(Box<HeatExchanger>),
    Receiver(Receiver),
    /// An outlet for gas at the top of the receiver that begins where this branch begins. It
    /// is as wide as the other openings of the receiver.
    GasOutlet,
    /// It ends outdoors, where the refrigerant is lost. No other part may end there.
    SafetyValve(SafetyValve),
    Pipe(Pipe),
}

/// Where a part of the refrigerant is.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Place {
    /// Where parts meet.
    Between(End),
    /// In a heat exchanger or a receiver. A heat exchanger has [`SECTIONS`] such places,
    /// counted from 0 in the normal direction of the refrigerant.
    Inside(BranchId, usize),
}

impl Place {
    /// Whose state the refrigerant there is, and what its name is in a saved moment. With
    /// another refrigerant, it is another state.
    fn in_moment(&self, designation: &str) -> (Owner<'_>, String) {
        match self {
            Self::Between(end) => (end.into(), format!("{designation} at {}", end.port)),
            Self::Inside(branch, section) => {
                let name = format!("{designation} in {} {section}", state_name(branch));
                (branch.into(), name)
            }
        }
    }
}

/// A cell in a saved moment.
struct SavedCell {
    /// The volume that it had, in m³.
    room: f64,
    mass: f64,
    state: State,
}

stored!(SavedCell: room, mass, state);

/// Everything that is joined and has the same refrigerant.
#[derive(Clone, Debug)]
pub struct Circuit {
    refrigerant: Arc<Refrigerant>,
    /// In the order of their ids.
    branches: Vec<Branch>,
    /// In the order of their places.
    cells: Vec<Cell>,
    links: Vec<Link>,
    equations: Equations,
    /// The heat that came with new refrigerant and metal since the last step, in J.
    brought: f64,
    /// What air and water carried since the last step, in W.
    passed: Passed,
    last: Last,
}

#[derive(Clone, Debug)]
struct Cell {
    place: Place,
    /// m³.
    volume: f64,
    kind: CellKind,
    /// kg.
    mass: f64,
    /// The mass times its enthalpy, in J.
    heat: f64,
    /// Pa.
    pressure: f64,
    /// The state at that pressure and enthalpy.
    state: State,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CellKind {
    Plain,
    /// By the number of its branch.
    Receiver(usize),
    /// By the number of its branch, and which section it is.
    Section(usize, usize),
    /// It stays as it is, whatever flows in and out.
    Held,
}

/// A way for refrigerant between two cells.
#[derive(Clone, Debug)]
struct Link {
    from: usize,
    to: usize,
    pair: Pair,
    /// Of the part that it belongs to.
    branch: usize,
    /// kg/s, on average over the last step.
    flow: f64,
    /// The electricity, in W on average over the last step.
    power: f64,

    // The present small step.
    now: Flow,
}

/// A flow as a straight line: `constant * (from - to)` for a passage and
/// `constant * from` for a compressor, with the pressures at both ends.
#[derive(Clone, Copy, Debug, Default)]
struct Flow {
    constant: f64,
    is_pumped: bool,
    /// J/kg.
    work: f64,
    /// kg/s.
    flow: f64,
    /// How much of what leaves has the enthalpy of its cell, and what the rest has.
    own_share: f64,
    other: f64,
}

/// What air and water carry to and from the heat exchangers, in W.
#[derive(Clone, Copy, Debug, Default)]
struct Passed {
    entering: f64,
    leaving: f64,
}

/// The last step.
#[derive(Clone, Copy, Debug, Default)]
struct Last {
    passed: Passed,
    /// With what was held, in W.
    held: f64,
    brought: f64,
    small_steps: SmallSteps,
}

/// What a step was cut into.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SmallSteps {
    pub taken: u32,
    /// These were too large, and were taken again in halves.
    pub refused: u32,
}

impl Circuit {
    /// Joins the parts. Everything is at rest, and has `temperature` in °C if the
    /// refrigerant can boil then. The receivers have their charge, and everything else is
    /// full of gas.
    ///
    /// # Panics
    /// If two branches have the same id, if a branch ends where it starts, or if a gas outlet
    /// does not begin where exactly one receiver begins.
    pub fn new(refrigerant: Arc<Refrigerant>, mut branches: Vec<Branch>, temperature: f64) -> Self {
        branches.sort_by(|a, b| a.id.cmp(&b.id));
        for pair in branches.windows(2) {
            assert!(pair[0].id != pair[1].id, "{:?} exists twice", pair[0].id);
        }

        let mut volumes: Vec<(Place, f64, CellKind)> = Vec::new();
        let ends = branches.iter().flat_map(|it| [&it.from, &it.to]);
        for end in ends.collect::<BTreeSet<_>>() {
            let pipes = branches.iter().filter_map(|it| match &it.part {
                Part::Pipe(pipe) if it.from == *end || it.to == *end => Some(pipe.volume() / 2.0),
                _ => None,
            });
            let volume = FITTINGS + pipes.sum::<f64>();
            let is_outdoors =
                |it: &Branch| matches!(it.part, Part::SafetyValve(_)) && it.to == *end;
            let kind = if branches.iter().any(is_outdoors) {
                CellKind::Held
            } else {
                CellKind::Plain
            };
            volumes.push((Place::Between(end.clone()), volume, kind));
        }
        for (index, branch) in branches.iter().enumerate() {
            let inside = |it| Place::Inside(branch.id.clone(), it);
            match &branch.part {
                Part::Receiver(receiver) => {
                    volumes.push((inside(0), receiver.volume, CellKind::Receiver(index)));
                }
                Part::HeatExchanger(exchanger) => volumes.extend((0..SECTIONS).map(|section| {
                    let kind = CellKind::Section(index, section);
                    (inside(section), exchanger.section_volume(), kind)
                })),
                Part::Compressor(_)
                | Part::ExpansionValve(_)
                | Part::GasOutlet
                | Part::SafetyValve(_)
                | Part::Pipe(_) => {}
            }
        }
        // Already in the order of their places: the ends first, and then the branches.
        let find = |place: &Place| {
            volumes
                .binary_search_by(|(it, ..)| it.cmp(place))
                .expect("every place is there")
        };

        let mut ways = Vec::new();
        for (index, branch) in branches.iter().enumerate() {
            assert!(branch.from != branch.to, "{:?} goes nowhere", branch.id);
            let mut at = match branch.part {
                Part::GasOutlet => find(&Place::Inside(receiver_at(&branches, &branch.from), 0)),
                _ => find(&Place::Between(branch.from.clone())),
            };
            let inside = match branch.part {
                Part::Receiver(_) => 1,
                Part::HeatExchanger(_) => SECTIONS,
                Part::Compressor(_)
                | Part::ExpansionValve(_)
                | Part::GasOutlet
                | Part::SafetyValve(_)
                | Part::Pipe(_) => 0,
            };
            for inside in 0..inside {
                let next = find(&Place::Inside(branch.id.clone(), inside));
                ways.push((at, next, index));
                at = next;
            }
            ways.push((at, find(&Place::Between(branch.to.clone())), index));
        }
        let pairs: Vec<_> = ways.iter().map(|(from, to, _)| (*from, *to)).collect();
        let equations = Equations::new(volumes.len(), &pairs);
        let links = ways.into_iter().map(|(from, to, branch)| Link {
            from,
            to,
            pair: equations.pair(from, to),
            branch,
            flow: 0.0,
            power: 0.0,
            now: Flow::default(),
        });
        let links = links.collect();

        let pressure = refrigerant.boiling_pressure(temperature);
        let pressure = pressure.unwrap_or_else(|| {
            let (lowest, _) = refrigerant.pressures();
            let is_cold = temperature < refrigerant.critical().temperature;
            let highest = refrigerant.critical().pressure;
            if is_cold { lowest } else { highest }
        });
        let gas_at = |pressure: f64| {
            refrigerant.state(pressure, refrigerant.saturation(pressure).gas_enthalpy)
        };
        let gas = gas_at(pressure);
        // The table does not reach down to the pressure outdoors. What leaves is lost all the
        // same.
        let outdoors = gas_at(refrigerant.pressures().0);
        let cells = volumes.into_iter().map(|(place, volume, kind)| {
            let mut cell = Cell {
                place,
                volume,
                kind,
                mass: 0.0,
                heat: 0.0,
                pressure,
                state: gas,
            };
            cell.fill(if kind == CellKind::Held {
                outdoors
            } else {
                gas
            });
            cell
        });
        let mut circuit = Self {
            cells: cells.collect(),
            refrigerant,
            branches,
            links,
            equations,
            brought: 0.0,
            passed: Passed::default(),
            last: Last::default(),
        };
        for index in 0..circuit.cells.len() {
            if let Some(charge) = circuit.charge_of(index) {
                circuit.fill_with(index, charge);
            }
        }
        circuit
    }

    /// Continues from `old`, the circuits before a change of the building. What was there
    /// keeps its pressures and temperatures, also with another size.
    ///
    /// Someone who opens a circuit fills it again to its charge. The receivers therefore
    /// get what is missing, or lose what is too much. The next report counts the heat of
    /// that, and of new metal, as heat from outside the building. `is_same` says whether
    /// an old circuit reported its heat under the same name.
    pub fn continue_from(&mut self, old: &[Self], is_same: impl Fn(&Self) -> bool) {
        let old: Vec<_> = old
            .iter()
            .filter(|it| it.refrigerant.designation() == self.refrigerant.designation())
            .collect();
        let charge = self.mass();
        let mut is_changed = false;
        let mut is_new = Vec::with_capacity(self.cells.len());
        for cell in &mut self.cells {
            let before = old.iter().find_map(|it| it.cell(&cell.place));
            is_new.push(before.is_none());
            let Some(before) = before else {
                is_changed = true;
                continue;
            };
            if cell.volume == before.volume && cell.kind_is_like(before) {
                (cell.mass, cell.heat) = (before.mass, before.heat);
                (cell.pressure, cell.state) = (before.pressure, before.state);
            } else {
                is_changed = true;
                cell.fill(before.state);
            }
        }
        let is_known = |part: &Part, before: &Part| match (part, before) {
            (Part::Receiver(new), Part::Receiver(old)) => new.charge == old.charge,
            _ => true,
        };
        for branch in &mut self.branches {
            let Some(before) = old.iter().find_map(|it| it.branch(&branch.id)) else {
                continue;
            };
            is_changed |= !is_known(&branch.part, &before.part);
            if let (Part::HeatExchanger(new), Part::HeatExchanger(old)) =
                (&mut branch.part, &before.part)
            {
                new.metal = old.metal;
                new.conductances = old.conductances;
            }
        }
        for link in &mut self.links {
            let id = &self.branches[link.branch].id;
            let before = old.iter().find_map(|it| it.flow(id));
            link.flow = before.unwrap_or_default();
            let before = old.iter().find_map(|it| it.power_of(id));
            link.power = before.unwrap_or_default();
        }

        if is_changed {
            self.fill_again(&is_new, charge);
        }
        if let Some(before) = old.into_iter().find(|it| is_same(it)) {
            self.brought = before.brought + self.stored() - before.stored();
            self.last = before.last;
        }
    }

    /// Fills a circuit that has been opened, until it has `charge` in all. `is_new` says of
    /// each cell whether it was not there before.
    fn fill_again(&mut self, is_new: &[bool], charge: f64) {
        if is_new.contains(&false) {
            // New parts are filled from the side with the lowest pressure.
            let known = self.cells.iter().zip(is_new).filter(|(_, new)| !**new);
            let lowest = known.map(|(it, _)| it.pressure).fold(f64::MAX, f64::min);
            let gas = self.refrigerant.saturation(lowest).gas_enthalpy;
            let gas = self.refrigerant.state(lowest, gas);
            for (cell, is_new) in self.cells.iter_mut().zip(is_new) {
                if *is_new && cell.kind != CellKind::Held {
                    cell.fill(gas);
                }
            }
            let all: f64 = self.receivers().map(|it| self.cells[it].mass).sum();
            let wanted = all + charge - self.mass();
            let shares: Vec<_> = self
                .receivers()
                .map(|it| (it, self.charge_of(it).unwrap_or_default()))
                .collect();
            let charges: f64 = shares.iter().map(|(_, charge)| charge).sum();
            for (receiver, charge) in shares {
                self.fill_with(receiver, wanted * charge / charges);
            }
        }
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        let designation = self.refrigerant.designation();
        for cell in &self.cells {
            let (owner, name) = cell.place.in_moment(designation);
            let saved = SavedCell {
                room: cell.volume,
                mass: cell.mass,
                state: cell.state,
            };
            moment.put_value(owner, name, &saved);
        }
        for branch in &self.branches {
            let (owner, name) = (Owner::from(&branch.id), state_name(&branch.id));
            match &branch.part {
                Part::HeatExchanger(exchanger) => moment.put(owner, name, &**exchanger),
                Part::Receiver(receiver) => moment.put_value(owner, name, &receiver.charge),
                _ => {}
            }
        }
    }

    /// As [`Self::continue_from`]: a circuit whose volume or charge has changed is filled
    /// again.
    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        let charge = self.mass();
        let designation = self.refrigerant.designation().to_owned();
        let mut is_changed = false;
        let mut is_new = Vec::with_capacity(self.cells.len());
        for cell in &mut self.cells {
            let (owner, name) = cell.place.in_moment(&designation);
            let before = saved.read::<SavedCell>(owner, &name);
            is_new.push(before.is_none());
            is_changed |= before.as_ref().is_none_or(|it| it.room != cell.volume);
            if let Some(SavedCell { room, mass, state }) = before {
                cell.fill(state);
                if room == cell.volume {
                    // It is never quite what fills the cell.
                    cell.mass = mass;
                    cell.heat = mass * state.enthalpy;
                }
            }
        }
        for branch in &mut self.branches {
            let (owner, name) = (Owner::from(&branch.id), state_name(&branch.id));
            match &mut branch.part {
                Part::HeatExchanger(exchanger) => saved.restore(owner, &name, &mut **exchanger),
                Part::Receiver(receiver) => {
                    let before = saved.read(owner, &name);
                    is_changed |= before != Some(receiver.charge);
                }
                _ => {}
            }
        }
        if is_changed {
            self.fill_again(&is_new, charge);
        }
    }

    /// Keeps the refrigerant at `place` as it is, whatever flows in and out. It is then
    /// the edge of what is simulated, and its flows cross the boundary of the building.
    ///
    /// # Panics
    /// If no parts meet there.
    pub fn hold(&mut self, place: &End, pressure: f64, enthalpy: f64) {
        let place = Place::Between(place.clone());
        let index = self.find(&place).expect("parts meet there");
        let state = self.refrigerant.state(pressure, enthalpy);
        let cell = &mut self.cells[index];
        cell.kind = CellKind::Held;
        cell.fill(state);
    }

    pub fn refrigerant(&self) -> &Refrigerant {
        &self.refrigerant
    }

    pub fn branches(&self) -> &[Branch] {
        &self.branches
    }

    pub fn branch(&self, id: &BranchId) -> Option<&Branch> {
        let index = self.branches.binary_search_by(|it| it.id.cmp(id)).ok()?;
        Some(&self.branches[index])
    }

    /// To set a speed or an opening.
    pub fn part_mut(&mut self, id: &BranchId) -> Option<&mut Part> {
        let index = self.branches.binary_search_by(|it| it.id.cmp(id)).ok()?;
        Some(&mut self.branches[index].part)
    }

    /// The state in every place, in the order of the places.
    pub fn states(&self) -> impl Iterator<Item = (&Place, &State)> {
        self.cells.iter().map(|it| (&it.place, &it.state))
    }

    pub fn state(&self, place: &Place) -> Option<&State> {
        self.cell(place).map(|it| &it.state)
    }

    /// What flows into a part from its normal start, in kg/s on average over the last
    /// step. Below zero, it flows the other way.
    pub fn flow(&self, id: &BranchId) -> Option<f64> {
        let mut links = self.links.iter();
        let link = links.find(|it| self.branches[it.branch].id == *id)?;
        Some(link.flow)
    }

    /// The electricity that all compressors used in the last step, in W.
    pub fn power(&self) -> f64 {
        self.links.iter().map(|it| it.power).sum()
    }

    /// The electricity that a compressor used in the last step, in W.
    pub fn power_of(&self, id: &BranchId) -> Option<f64> {
        let mut links = self.links.iter();
        let link = links.find(|it| self.branches[it.branch].id == *id)?;
        Some(link.power)
    }

    /// The refrigerant in it, in kg, without what is held. Only what a safety valve lets out,
    /// or what is held, makes it less or more.
    pub fn mass(&self) -> f64 {
        self.inside().map(|it| it.mass).sum()
    }

    /// How far the refrigerant is from filling exactly its volume: the largest share by
    /// which a cell is off. It shows how good the small steps are.
    pub fn error(&self) -> f64 {
        self.inside().map(Cell::error).fold(0.0, f64::max)
    }

    /// What the last step was cut into. It shows how much work the circuit is.
    pub fn small_steps(&self) -> SmallSteps {
        self.last.small_steps
    }

    /// Whether every state is in the table.
    pub fn is_in_table(&self) -> bool {
        let mut cells = self.inside();
        cells.all(|it| self.refrigerant.contains(it.pressure, it.heat / it.mass))
    }

    /// Lets air or water pass the heat exchanger `id` in this step, and returns the
    /// temperature at which it leaves.
    ///
    /// # Panics
    /// If there is no such heat exchanger.
    pub fn pass(&mut self, id: &BranchId, stream: Stream) -> f64 {
        self.pass_covered(id, stream, &[0.0; SECTIONS])
    }

    /// The same when something covers the metal: see [`HeatExchanger::pass_covered`].
    ///
    /// # Panics
    /// If there is no such heat exchanger.
    pub fn pass_covered(&mut self, id: &BranchId, stream: Stream, covers: &[f64; SECTIONS]) -> f64 {
        let Some(Part::HeatExchanger(exchanger)) = self.part_mut(id) else {
            panic!("{id:?} is not a heat exchanger");
        };
        let leaving = exchanger.pass_covered(stream, covers);
        self.passed.entering += stream.capacity_flow * stream.temperature;
        self.passed.leaving += stream.capacity_flow * leaving;
        leaving
    }

    /// Gives heat to the metal of each section of the heat exchanger `id` in this step, in
    /// W, besides that of the air or the water that [passes](Self::pass) it. It comes after
    /// that.
    ///
    /// # Panics
    /// If there is no such heat exchanger.
    pub fn warm(&mut self, id: &BranchId, heat: &[f64; SECTIONS]) {
        let Some(Part::HeatExchanger(exchanger)) = self.part_mut(id) else {
            panic!("{id:?} is not a heat exchanger");
        };
        for (section, heat) in exchanger.from_outside.iter_mut().zip(heat) {
            *section += heat;
        }
        self.passed.entering += heat.iter().sum::<f64>();
    }

    /// Moves one step.
    pub fn step(&mut self) {
        for link in &mut self.links {
            link.flow = 0.0;
            link.power = 0.0;
        }
        self.last = Last {
            passed: std::mem::take(&mut self.passed),
            brought: self.brought / STEP.as_secs_f64(),
            ..Last::default()
        };
        self.brought = 0.0;

        // The time is counted in the smallest parts, so that it adds up exactly.
        let whole = 1 << HALVINGS;
        let mut left = SMALL_STEPS * whole;
        let part = STEP.as_secs_f64() / f64::from(left);
        let mut next = whole;
        while left > 0 {
            let mut parts = next.min(left);
            while !self.small_step(f64::from(parts) * part, parts == 1) {
                parts = (parts / 2).max(1);
                self.last.small_steps.refused += 1;
            }
            self.last.small_steps.taken += 1;
            left -= parts;
            next = (2 * parts).min(whole);
        }

        for branch in &mut self.branches {
            if let Part::HeatExchanger(exchanger) = &mut branch.part {
                exchanger.from_outside = [0.0; SECTIONS];
            }
        }
    }

    /// Moves by `seconds`. If that is too much, it changes nothing and returns false,
    /// unless it `must`.
    fn small_step(&mut self, seconds: f64, must: bool) -> bool {
        self.find_flows();
        let dried = HeatExchanger::dried_in(seconds);
        let walls = self.cells.iter().map(|it| self.wall(it, seconds, dried));
        let walls: Vec<_> = walls.collect();
        self.find_pressures(seconds, &walls);

        let (lowest, highest) = self.refrigerant.pressures();
        let changes = self.equations.right.clone();
        let mut pressures = Vec::with_capacity(self.cells.len());
        for (cell, change) in self.cells.iter().zip(&changes) {
            let pressure = cell.pressure + change;
            if !must && !(lowest..=highest).contains(&pressure) {
                return false;
            }
            pressures.push(pressure.clamp(lowest, highest));
        }
        let mut masses: Vec<_> = self.cells.iter().map(|it| it.mass).collect();
        for link in &mut self.links {
            let flow = &mut link.now;
            let (from, to) = (pressures[link.from], pressures[link.to]);
            let moves = flow.constant * if flow.is_pumped { from } else { from - to };
            if (moves < 0.0) != (flow.flow < 0.0) {
                // It comes from the other cell now.
                flow.own_share = 1.0;
            }
            flow.flow = moves;
            masses[link.from] -= flow.flow * seconds;
            masses[link.to] += flow.flow * seconds;
        }
        let is_empty = |(cell, mass): (&Cell, &f64)| cell.kind != CellKind::Held && *mass <= 0.0;
        if self.cells.iter().zip(&masses).any(is_empty) {
            if !must {
                return false;
            }
            masses = self.limit_flows(seconds);
        }

        self.find_enthalpies(seconds, &walls, &pressures, &masses);
        let mut states = Vec::with_capacity(self.cells.len());
        for (index, cell) in self.cells.iter().enumerate() {
            let (pressure, enthalpy) = (pressures[index], self.equations.right[index]);
            if cell.kind == CellKind::Held {
                states.push(cell.state);
                continue;
            }
            let state = if must {
                self.refrigerant.state(pressure, enthalpy)
            } else {
                match self.refrigerant.state_inside(pressure, enthalpy) {
                    Some(state) => state,
                    None => return false,
                }
            };
            let error = (masses[index] * state.volume / cell.volume - 1.0).abs();
            if !must && error > LARGEST_ERROR.max(cell.error()) {
                return false;
            }
            states.push(state);
        }
        self.accept(seconds, &walls, &masses, &states);
        true
    }

    /// Lets no cell lose more than half of what it has in `seconds`, and returns the masses
    /// that are left.
    fn limit_flows(&mut self, seconds: f64) -> Vec<f64> {
        let mut leaving = vec![0.0; self.cells.len()];
        for link in &self.links {
            leaving[link.ends().0] += link.now.flow.abs() * seconds;
        }
        let mut masses: Vec<_> = self.cells.iter().map(|it| it.mass).collect();
        for link in &mut self.links {
            let up = link.ends().0;
            if self.cells[up].kind != CellKind::Held {
                link.now.flow *= (0.5 * self.cells[up].mass / leaving[up]).min(1.0);
            }
            masses[link.from] -= link.now.flow * seconds;
            masses[link.to] += link.now.flow * seconds;
        }
        masses
    }

    fn accept(&mut self, seconds: f64, walls: &[Wall], masses: &[f64], states: &[State]) {
        let share = seconds / STEP.as_secs_f64();
        for link in &mut self.links {
            let Flow { flow, work, .. } = link.now;
            link.flow += flow * share;
            link.power += flow * work * share;
            let (up, _) = link.ends();
            let carried = flow * link.now.carried(states[up].enthalpy);
            if self.cells[link.from].kind == CellKind::Held {
                self.last.held += carried * share;
            }
            if self.cells[link.to].kind == CellKind::Held {
                self.last.held -= (carried + flow * work) * share;
            }
        }
        for (index, cell) in self.cells.iter_mut().enumerate() {
            if cell.kind == CellKind::Held {
                continue;
            }
            let (wall, state) = (&walls[index], states[index]);
            if let CellKind::Section(branch, section) = cell.kind {
                let Part::HeatExchanger(exchanger) = &mut self.branches[branch].part else {
                    unreachable!("the cell is a section");
                };
                let change = exchanger.from_outside[section]
                    - wall.heat(cell, state.pressure, state.enthalpy);
                exchanger.metal[section] += change * seconds / exchanger.heat_capacity();
                exchanger.conductances[section] = wall.full;
            }
            cell.mass = masses[index];
            cell.heat = masses[index] * state.enthalpy;
            cell.pressure = state.pressure;
            cell.state = state;
        }
    }

    /// How each flow depends on the pressures, from what the cells are now.
    fn find_flows(&mut self) {
        let cells = &self.cells;
        for link in &mut self.links {
            let (from, to) = (&cells[link.from], &cells[link.to]);
            let part = &self.branches[link.branch].part;
            let mut now = Flow {
                own_share: 1.0,
                ..Flow::default()
            };
            let width = match part {
                Part::Compressor(compressor) => {
                    let Pumped { flow, work } =
                        compressor.pump(&self.refrigerant, &from.state, to.pressure);
                    now.is_pumped = true;
                    now.constant = flow / from.pressure;
                    now.work = work;
                    now.flow = flow;
                    link.now = now;
                    continue;
                }
                Part::ExpansionValve(valve) => valve.width(),
                Part::HeatExchanger(exchanger) => exchanger.opening(),
                Part::Receiver(receiver) => receiver.opening(),
                Part::GasOutlet => {
                    let CellKind::Receiver(receiver) = from.kind else {
                        unreachable!("a gas outlet begins in a receiver");
                    };
                    match &self.branches[receiver].part {
                        Part::Receiver(receiver) => receiver.opening(),
                        _ => unreachable!("the cell is a receiver"),
                    }
                }
                Part::SafetyValve(valve) => valve.width(from.pressure),
                Part::Pipe(pipe) => pipe.width(),
            };
            let drop = from.pressure - to.pressure;
            let up = if drop >= 0.0 { from } else { to };
            let steepness = (drop * drop + EVEN_BELOW * EVEN_BELOW).powf(-0.25);
            now.constant = width.0 * up.state.volume.recip().sqrt() * steepness;
            now.flow = now.constant * drop;
            if matches!(up.kind, CellKind::Receiver(_)) {
                let (outlet, inlet) = Receiver::leaving(&self.refrigerant, &up.state);
                now.own_share = 0.0;
                let is_low = drop >= 0.0 && !matches!(part, Part::GasOutlet);
                now.other = if is_low { outlet } else { inlet };
            }
            link.now = now;
        }
    }

    /// Between the refrigerant and the metal of `cell`. `dried` is
    /// [`HeatExchanger::dried_in`] those seconds.
    fn wall(&self, cell: &Cell, seconds: f64, dried: f64) -> Wall {
        let CellKind::Section(branch, section) = cell.kind else {
            return Wall::default();
        };
        let Part::HeatExchanger(exchanger) = &self.branches[branch].part else {
            unreachable!("the cell is a section");
        };
        // The links of a branch follow each other.
        let first = self.links.partition_point(|it| it.branch < branch);
        let flow = self.links[first + section].now.flow;
        let conductance = exchanger.conductance(section, &cell.state, flow, dried);
        let capacity = exchanger.heat_capacity();
        // The metal moves towards the refrigerant in the same time.
        Wall {
            full: conductance,
            conductance: conductance / (1.0 + conductance * seconds / capacity),
            temperature: exchanger.metal[section]
                + exchanger.from_outside[section] * seconds / capacity,
        }
    }

    /// Puts in the equations how much each pressure changes, and solves them.
    fn find_pressures(&mut self, seconds: f64, walls: &[Wall]) {
        // The error that is left from before. A small step in halves takes away less of it,
        // or its flows would only get larger.
        let corrected = seconds * f64::from(SMALL_STEPS) / STEP.as_secs_f64();
        let equations = &mut self.equations;
        equations.clear();
        for (index, (cell, wall)) in self.cells.iter().zip(walls).enumerate() {
            if cell.kind == CellKind::Held {
                equations.add(index, 1.0);
                continue;
            }
            let slopes = &cell.state.slopes;
            let gives_way = -cell.mass * slopes.volume_with_pressure
                - cell.volume * slopes.volume_with_enthalpy;
            let with_heat = slopes.volume_with_enthalpy.max(0.0) * seconds * wall.conductance;
            equations.add(
                index,
                gives_way.max(STIFFEST * cell.volume)
                    + with_heat * slopes.temperature_with_pressure,
            );
            equations.right[index] += corrected * (cell.mass * cell.state.volume - cell.volume)
                + with_heat * (wall.temperature - cell.state.temperature);
        }
        for link in &self.links {
            let now = link.now;
            let (up, _) = link.ends();
            let carried = now.carried(self.cells[up].state.enthalpy);
            // The volume that a kg takes in the cell that it enters or leaves. Cold liquid
            // can make gas shrink by more than it takes itself. The equations could then
            // not be solved in any order, so they get a little too much.
            let room = |index: usize, enthalpy: f64| {
                let cell = &self.cells[index];
                if cell.kind == CellKind::Held {
                    return (0.0, 0.0);
                }
                let warms = cell.state.slopes.volume_with_enthalpy;
                let own = cell.state.volume;
                let room = own + warms * (enthalpy - cell.state.enthalpy);
                (room * seconds, room.max(LEAST_ROOM * own) * seconds)
            };
            let (from, from_at_least) = room(link.from, carried);
            let (to, to_at_least) = room(link.to, carried + now.work);
            equations.right[link.from] -= from * now.flow;
            equations.right[link.to] += to * now.flow;
            equations.add(link.from, from_at_least * now.constant);
            equations.add_to_second(link.pair, -to_at_least * now.constant);
            if !now.is_pumped {
                equations.add_to_first(link.pair, -from_at_least * now.constant);
                equations.add(link.to, to_at_least * now.constant);
            }
        }
        equations.solve();
    }

    /// Puts in the equations what the enthalpies are after the flows, and solves them.
    fn find_enthalpies(&mut self, seconds: f64, walls: &[Wall], pressures: &[f64], masses: &[f64]) {
        let equations = &mut self.equations;
        equations.clear();
        for (index, (cell, wall)) in self.cells.iter().zip(walls).enumerate() {
            if cell.kind == CellKind::Held {
                equations.add(index, 1.0);
                equations.right[index] = cell.state.enthalpy;
                continue;
            }
            // How the heat from the metal falls with the enthalpy.
            let falls = seconds * wall.conductance * cell.state.slopes.temperature_with_enthalpy;
            equations.add(index, masses[index] + falls);
            equations.right[index] = cell.heat
                + cell.volume * (pressures[index] - cell.pressure)
                + seconds * wall.heat(cell, pressures[index], 0.0);
        }
        for link in &self.links {
            let now = link.now;
            let (up, down) = link.ends();
            let moved = now.flow.abs() * seconds;
            let own = moved * now.own_share;
            let other = moved * (1.0 - now.own_share) * now.other;
            if self.cells[up].kind != CellKind::Held {
                equations.add(up, own);
                equations.right[up] -= other;
            }
            if self.cells[down].kind != CellKind::Held {
                equations.right[down] += other + moved * now.work;
                if down == link.to {
                    equations.add_to_second(link.pair, -own);
                } else {
                    equations.add_to_first(link.pair, -own);
                }
            }
        }
        equations.solve();
    }

    /// Air and water come from other parts and go to other parts.
    pub fn heat_report(&self, part: impl Into<String>) -> HeatReport {
        let Last {
            passed,
            held,
            brought,
            ..
        } = self.last;
        let report = self.links.iter().fold(
            HeatReport::new(part, self.stored()),
            |report, link| match &self.branches[link.branch].part {
                Part::Compressor(it) => report.electricity_in(it.powered_by().side(), link.power),
                _ => report,
            },
        );
        report
            .heat_in(Side::Part, passed.entering)
            .heat_out(Side::Part, passed.leaving)
            .heat_in(Side::Outside, held)
            .heat_in(Side::Outside, brought)
    }

    /// The heat in the refrigerant and the metal, in J.
    fn stored(&self) -> f64 {
        let refrigerant = self.inside().map(|it| it.heat - it.pressure * it.volume);
        let metal = self.branches.iter().map(|it| match &it.part {
            Part::HeatExchanger(exchanger) => exchanger.stored(),
            _ => 0.0,
        });
        refrigerant.sum::<f64>() + metal.sum::<f64>()
    }

    /// The cells that are simulated.
    fn inside(&self) -> impl Iterator<Item = &Cell> {
        self.cells.iter().filter(|it| it.kind != CellKind::Held)
    }

    fn receivers(&self) -> impl Iterator<Item = usize> {
        let is_receiver = |it: &usize| matches!(self.cells[*it].kind, CellKind::Receiver(_));
        (0..self.cells.len()).filter(is_receiver)
    }

    /// The charge of the receiver at `cell`.
    fn charge_of(&self, cell: usize) -> Option<f64> {
        let CellKind::Receiver(branch) = self.cells[cell].kind else {
            return None;
        };
        match &self.branches[branch].part {
            Part::Receiver(receiver) => Some(receiver.charge),
            _ => unreachable!("the cell is a receiver"),
        }
    }

    /// Fills the receiver at `cell` with `mass` kg, as liquid and gas at its pressure. If
    /// that is too little or too much, it is full of gas or of liquid.
    fn fill_with(&mut self, cell: usize, mass: f64) {
        let cell = &mut self.cells[cell];
        let near = self.refrigerant.saturation(cell.pressure);
        let volume = cell.volume / mass.max(f64::MIN_POSITIVE);
        let gas = (volume - near.liquid_volume) / (near.gas_volume - near.liquid_volume);
        let gas = if gas.is_finite() {
            gas.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let latent = near.gas_enthalpy - near.liquid_enthalpy;
        let enthalpy = near.liquid_enthalpy + gas * latent;
        cell.fill(self.refrigerant.state(cell.pressure, enthalpy));
    }

    fn cell(&self, place: &Place) -> Option<&Cell> {
        self.find(place).map(|it| &self.cells[it])
    }

    fn find(&self, place: &Place) -> Option<usize> {
        self.cells.binary_search_by(|it| it.place.cmp(place)).ok()
    }
}

/// The receiver that begins at `place`.
fn receiver_at(branches: &[Branch], place: &End) -> BranchId {
    let mut receivers = branches
        .iter()
        .filter(|it| matches!(it.part, Part::Receiver(_)) && it.from == *place);
    match (receivers.next(), receivers.next()) {
        (Some(receiver), None) => receiver.id.clone(),
        _ => panic!("a gas outlet must begin where one receiver begins: {place:?}"),
    }
}

impl Cell {
    /// Fills it with refrigerant of this state.
    fn fill(&mut self, state: State) {
        self.mass = self.volume / state.volume;
        self.heat = self.mass * state.enthalpy;
        self.pressure = state.pressure;
        self.state = state;
    }

    /// The share by which the refrigerant is off from filling the volume.
    fn error(&self) -> f64 {
        (self.mass * self.state.volume / self.volume - 1.0).abs()
    }

    /// Whether it goes on as `old` did.
    fn kind_is_like(&self, old: &Self) -> bool {
        (self.kind == CellKind::Held) == (old.kind == CellKind::Held)
    }
}

impl Link {
    /// The cell that the flow leaves, and the one that it enters.
    fn ends(&self) -> (usize, usize) {
        if self.now.flow < 0.0 {
            (self.to, self.from)
        } else {
            (self.from, self.to)
        }
    }
}

impl Flow {
    /// The enthalpy of what leaves a cell that has `own`.
    fn carried(self, own: f64) -> f64 {
        self.own_share * own + (1.0 - self.own_share) * self.other
    }
}

/// The metal around a cell, for one small step.
#[derive(Clone, Copy, Debug, Default)]
struct Wall {
    /// W/K.
    full: f64,
    /// The same, less because the metal follows the refrigerant.
    conductance: f64,
    /// Where the metal would be without the refrigerant, in °C.
    temperature: f64,
}

impl Wall {
    /// The heat from the metal into the refrigerant of `cell`, in W, when that comes to
    /// this pressure and enthalpy.
    fn heat(self, cell: &Cell, pressure: f64, enthalpy: f64) -> f64 {
        let slopes = &cell.state.slopes;
        let refrigerant = cell.state.temperature
            + slopes.temperature_with_pressure * (pressure - cell.pressure)
            + slopes.temperature_with_enthalpy * (enthalpy - cell.state.enthalpy);
        self.conductance * (self.temperature - refrigerant)
    }
}
