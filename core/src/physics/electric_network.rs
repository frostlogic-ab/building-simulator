//! Voltage, current and power, solved from the supply down to each load in every
//! step.
//!
//! The current passes branches that meet in junctions: cables, breakers and meters.
//! A junction is a port of a piece of equipment, such as a switchboard. The network
//! is a tree, as in nearly all buildings: there is one way from the supply to each
//! load.
//!
//! Three phases and neutral are calculated each on their own. An uneven load gives
//! different currents in the phases and a current in the neutral, which moves the
//! voltage of the other phases too.
//!
//! In each step, set what the loads ask for, call [`ElectricNetwork::step`], and read
//! the flows. Voltages and currents are root mean squares (RMS) at 50 Hz. What is
//! faster than a step is not simulated: short circuits, harmonics, and the high
//! current of a motor that starts.

mod loads;
mod parts;
mod solver;

use std::collections::{BTreeMap, VecDeque};
use std::f64::consts::TAU;
use std::fmt;

use num_complex::Complex64;

pub use loads::{
    LOWEST_VOLTAGE, Lighting, Load, Machine, Motor, MotorSize, Phase, Sockets, Wiring,
};
pub use parts::{Breaker, BreakerState, Cable, Curve, Meter, Part};
pub use solver::Outcome;

use super::balance::{HeatReport, Side};
use crate::model::Id;
use crate::model::connection::End;
use crate::model::moment::{Keep, Owner, Restoring, SavedMoment, stored};
use solver::{Conductors, DEAD, Link, NEUTRAL, Solver};

/// Between a phase and neutral, in V. Between two phases it is 400 V.
pub const NOMINAL_VOLTAGE: f64 = 230.0;

/// The whole electrical network of a building.
#[derive(Clone, Debug)]
pub struct ElectricNetwork {
    supply: Supply,
    /// In the order of their ids, and so are the loads.
    branches: Vec<Branch>,
    loads: Vec<LoadAt>,
    /// The junctions that the supply reaches, by their number in the solver.
    junctions: BTreeMap<End, usize>,
    /// The junctions before and behind each branch, as seen from the supply. `None`
    /// where the supply does not reach.
    ways: Vec<Option<(usize, usize)>>,
    /// The junction of each load.
    places: Vec<Option<usize>>,
    /// The voltage of each load in the last step, and the current that it took.
    taken: Vec<(Conductors, Conductors)>,
    /// The cables in each room, by their place in `branches`. No part can move to another room.
    cables: BTreeMap<Id, Vec<usize>>,
    /// The branch that leads to each junction. That of the supply is not used.
    feeders: Vec<usize>,
    solver: Solver,
}

/// Where the electricity comes into the building. Its voltage does not depend on the
/// load.
#[derive(Clone, Debug, PartialEq)]
pub struct Supply {
    pub at: End,
    /// Between each phase and neutral, in V. Zero is a power cut.
    pub voltage: f64,
}

/// A part between two junctions. Either end can be the one that is nearer to the
/// supply.
#[derive(Clone, Debug)]
pub struct Branch {
    pub id: PartId,
    pub from: End,
    pub to: End,
    pub part: Part,
}

/// A load in a junction.
#[derive(Clone, Debug)]
pub struct LoadAt {
    pub id: PartId,
    pub at: End,
    pub wiring: Wiring,
    pub load: Load,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PartId {
    /// The id of a connection.
    Cable(Id),
    Inside {
        equipment: Id,
        part: Id,
    },
    /// All that a piece of equipment uses. No part of its body can have the same id.
    Load(Id),
}

/// There are two ways to a junction, also when a breaker on one of them is off.
#[derive(Clone, Debug, PartialEq)]
pub struct NotATree {
    /// A part of the second way.
    pub part: PartId,
}

/// The name that the voltages have in a saved moment.
const NAME: &str = "electricity";

/// The last voltages, as they are saved. The next solution starts there.
struct Solution {
    /// The junctions that the supply reaches, in the order of the voltages.
    junctions: Vec<String>,
    /// The real and the imaginary part for each conductor.
    voltages: Vec<[[f64; 2]; 4]>,
}

stored!(Solution: junctions, voltages);

impl<'a> From<&'a PartId> for Owner<'a> {
    fn from(id: &'a PartId) -> Self {
        match id {
            PartId::Cable(id) => Self::Connection(id),
            PartId::Inside { equipment, .. } | PartId::Load(equipment) => Self::Place(equipment),
        }
    }
}

impl fmt::Display for PartId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cable(id) => write!(f, "{id}"),
            Self::Inside { equipment, part } => write!(f, "{equipment}/{part}"),
            Self::Load(equipment) => write!(f, "{equipment}"),
        }
    }
}

impl fmt::Display for NotATree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.part)?;
        f.write_str(" closes a loop: electricity must have only one way to each place")
    }
}

impl std::error::Error for NotATree {}

/// The electricity that enters a branch or a load.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flow {
    /// Between each phase and neutral, in V.
    pub voltages: [f64; 3],
    /// In each phase, in A.
    pub currents: [f64; 3],
    /// In A.
    pub neutral_current: f64,
    /// Of all phases, in W.
    pub power: f64,
    /// In var. Above zero for an inductive load.
    pub reactive_power: f64,
}

impl Flow {
    fn new(voltage: &Conductors, current: &Conductors) -> Self {
        let pairs = voltage.iter().zip(current);
        let power: Complex64 = pairs
            .map(|(voltage, current)| voltage * current.conj())
            .sum();
        Self {
            voltages: phase_voltages(voltage),
            currents: phases(current),
            neutral_current: current[NEUTRAL].norm(),
            power: power.re,
            reactive_power: power.im,
        }
    }

    /// In VA.
    pub fn apparent_power(&self) -> f64 {
        self.power.hypot(self.reactive_power)
    }

    /// The share of the apparent power that is power. It is 1 when nothing flows.
    pub fn power_factor(&self) -> f64 {
        let apparent = self.apparent_power();
        if apparent > 0.0 {
            self.power / apparent
        } else {
            1.0
        }
    }
}

impl ElectricNetwork {
    /// A network without voltage until its first step. What the supply does not reach
    /// never has any.
    ///
    /// # Panics
    /// If two parts have the same id.
    pub fn new(
        supply: Supply,
        mut branches: Vec<Branch>,
        mut loads: Vec<LoadAt>,
    ) -> Result<Self, NotATree> {
        branches.sort_by(|a, b| a.id.cmp(&b.id));
        loads.sort_by(|a, b| a.id.cmp(&b.id));
        let ids = branches.iter().map(|it| &it.id);
        let mut ids: Vec<_> = ids.chain(loads.iter().map(|it| &it.id)).collect();
        ids.sort();
        for pair in ids.windows(2) {
            assert!(pair[0] != pair[1], "{:?} exists twice", pair[0]);
        }

        let mut touching: BTreeMap<&End, Vec<usize>> = BTreeMap::new();
        for (index, branch) in branches.iter().enumerate() {
            touching.entry(&branch.from).or_default().push(index);
            touching.entry(&branch.to).or_default().push(index);
        }
        let mut junctions = BTreeMap::from([(supply.at.clone(), 0)]);
        let mut ways = vec![None; branches.len()];
        let (mut before, mut feeders) = (vec![0], vec![0]);
        let mut next = VecDeque::from([&supply.at]);
        while let Some(end) = next.pop_front() {
            let near = junctions[end];
            for &index in touching.get(end).into_iter().flatten() {
                if ways[index].is_some() {
                    continue;
                }
                let Branch { id, from, to, .. } = &branches[index];
                let other = if from == end { to } else { from };
                let far = before.len();
                if junctions.contains_key(other) {
                    return Err(NotATree { part: id.clone() });
                }
                junctions.insert(other.clone(), far);
                ways[index] = Some((near, far));
                before.push(near);
                feeders.push(index);
                next.push_back(other);
            }
        }
        let places = loads.iter().map(|it| junctions.get(&it.at).copied());
        let mut cables: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
        for (index, branch) in branches.iter().enumerate() {
            if let Some(room) = branch.part.room() {
                cables.entry(room.clone()).or_default().push(index);
            }
        }
        Ok(Self {
            places: places.collect(),
            taken: vec![(DEAD, DEAD); loads.len()],
            cables,
            supply,
            branches,
            loads,
            junctions,
            ways,
            feeders,
            solver: Solver::new(before),
        })
    }

    /// Continues from `old`, the network before a change of the building. A breaker
    /// that was there keeps its state and its heat, also with another rating, and a
    /// meter keeps its energy.
    pub fn continue_from(&mut self, old: &Self) {
        if self.junctions == old.junctions {
            self.solver.start_from(old.solver.voltages().to_vec());
        }
        for branch in &mut self.branches {
            if let Some(old) = old.part(&branch.id) {
                branch.part.continue_from(old);
            }
        }
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for branch in &self.branches {
            if let Some(part) = state_of(&branch.part) {
                moment.put((&branch.id).into(), state_name(&branch.id), part);
            }
        }
        moment.put_value(Owner::Networks, NAME.to_owned(), &self.solution());
    }

    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for branch in &mut self.branches {
            let name = state_name(&branch.id);
            let part: &mut dyn Keep = match &mut branch.part {
                Part::Breaker(it) => it,
                Part::Meter(it) => it,
                Part::Cable(_) | Part::Joint => continue,
            };
            saved.restore((&branch.id).into(), &name, part);
        }
        let Some(solution) = saved.read::<Solution>(Owner::Networks, NAME) else {
            return;
        };
        // Those of another network are no better than none. The file may say anything.
        let numbers = solution.voltages.iter().flatten().flatten();
        let fits = solution.junctions == self.solution().junctions
            && solution.voltages.len() == solution.junctions.len()
            && numbers.clone().all(|it| it.is_finite());
        if fits {
            let voltages = solution.voltages.into_iter();
            let voltages = voltages.map(|it| it.map(|[re, im]| Complex64::new(re, im)));
            self.solver.start_from(voltages.collect());
        }
    }

    fn solution(&self) -> Solution {
        let mut junctions = vec![String::new(); self.junctions.len()];
        for (End { id, port }, number) in &self.junctions {
            junctions[*number] = format!("{id}/{port}");
        }
        let voltages = self.solver.voltages().iter();
        Solution {
            junctions,
            voltages: voltages.map(|it| it.map(|it| [it.re, it.im])).collect(),
        }
    }

    /// Whether loads in this junction get what they ask for in the next step: every
    /// breaker on the way there is on, and the voltage is high enough. A junction that
    /// had no voltage in the last step has power as soon as its breakers are on.
    pub fn has_power(&self, junction: &End) -> bool {
        let Some(&here) = self.junctions.get(junction) else {
            return false;
        };
        let mut voltages = phase_voltages(&self.solver.voltages()[here]).into_iter();
        if voltages.any(|it| it > 0.0 && it < LOWEST_VOLTAGE) {
            return false;
        }
        let mut at = here;
        while at != 0 {
            let feeder = self.feeders[at];
            if matches!(self.branches[feeder].part.link(), Link::Open) {
                return false;
            }
            at = self.ways[feeder].expect("the supply reaches it").0;
        }
        self.supply.voltage >= LOWEST_VOLTAGE
    }

    /// Finds the voltages and currents for what the loads ask for now. The breakers
    /// then warm, and one that trips has cut the current in the next step. The meters
    /// count the energy.
    pub fn step(&mut self) -> Outcome {
        let phase = |number: f64| Complex64::from_polar(self.supply.voltage, -number * TAU / 3.0);
        let supply = [phase(0.0), phase(1.0), phase(2.0), Complex64::ZERO];
        let (branches, feeders) = (&self.branches, &self.feeders);
        let (loads, places) = (&self.loads, &self.places);
        let outcome = self.solver.solve(
            supply,
            |junction| branches[feeders[junction]].part.link(),
            |voltages, taken| {
                for (load, place) in loads.iter().zip(places) {
                    if let Some(place) = *place {
                        taken[place] += load.load.admittance(load.wiring, &voltages[place]);
                    }
                }
            },
        );
        for ((load, place), taken) in loads.iter().zip(places).zip(&mut self.taken) {
            let voltage = place.map_or(DEAD, |it| self.solver.voltages()[it]);
            let admittance = load.load.admittance(load.wiring, &voltage);
            *taken = (voltage, admittance.current(&voltage));
        }
        for (index, branch) in self.branches.iter_mut().enumerate() {
            if branch.part.changes() {
                let flow = through(&self.solver, self.ways[index]);
                branch.part.step(flow.currents, flow.power);
            }
        }
        outcome
    }

    pub fn supply(&self) -> &Supply {
        &self.supply
    }

    /// Sets the voltage between each phase and neutral, in V. Zero is a power cut.
    ///
    /// # Panics
    /// If `voltage` is below zero.
    pub fn set_supply_voltage(&mut self, voltage: f64) {
        self.supply.voltage = parts::zero_or_more(voltage);
    }

    /// What the whole building takes.
    pub fn supplied(&self) -> Flow {
        Flow::new(&self.solver.voltages()[0], &self.solver.currents()[0])
    }

    /// What enters a branch from the side of the supply, or a load.
    pub fn flow(&self, id: &PartId) -> Option<Flow> {
        if let Some(index) = self.find(id) {
            return Some(through(&self.solver, self.ways[index]));
        }
        self.find_load(id).map(|index| self.taken_by(index))
    }

    /// What passes every cable, breaker and meter, from [`Branch::from`] to [`Branch::to`]:
    /// the power is below zero in one that is drawn towards the supply.
    pub fn flows(&self) -> impl Iterator<Item = (&PartId, Flow)> {
        let branches = self.branches.iter().zip(&self.ways);
        let parts = branches.filter(|(it, _)| !matches!(it.part, Part::Joint));
        parts.map(|(branch, way)| {
            let mut flow = through(&self.solver, *way);
            if way.is_some_and(|(near, _)| self.junctions[&branch.from] != near) {
                flow.power = -flow.power;
            }
            (&branch.id, flow)
        })
    }

    /// The voltage between each phase and neutral in a junction, in V. `None` when the
    /// supply does not reach it, also with every breaker on.
    pub fn voltages(&self, junction: &End) -> Option<[f64; 3]> {
        let number = *self.junctions.get(junction)?;
        Some(phase_voltages(&self.solver.voltages()[number]))
    }

    /// How much lower the voltage between each phase and neutral is behind a branch
    /// than before it, in V. With an uneven load it can be below zero in a phase.
    pub fn voltage_drop(&self, id: &PartId) -> Option<[f64; 3]> {
        let (near, far) = self.ways[self.find(id)?]?;
        let voltages = |it: usize| phase_voltages(&self.solver.voltages()[it]);
        let (near, far) = (voltages(near), voltages(far));
        Some(std::array::from_fn(|phase| near[phase] - far[phase]))
    }

    /// What a cable turns into heat, in W. Zero for all other branches.
    pub fn losses(&self, id: &PartId) -> Option<f64> {
        self.find(id).map(|index| self.losses_in(index))
    }

    /// The heat that the cables in a room give to it, in W.
    pub fn heat_to(&self, room: &Id) -> f64 {
        let cables = self.cables.get(room).into_iter().flatten();
        cables.map(|index| self.losses_in(*index)).sum()
    }

    /// The heat in the last step. The rooms must report what they get from the cables,
    /// and the loads what they use. A cable that is in no room warms the outdoors.
    /// `name` is a name that no other part has.
    pub fn heat_report(&self, name: impl Into<String>) -> HeatReport {
        let used = (0..self.taken.len()).map(|it| self.taken_by(it).power);
        HeatReport::new(name, 0.0)
            .heat_in(Side::Outside, self.supplied().power)
            .heat_out(Side::Part, used.sum())
            .heat_out(Side::Part, self.cable_heat(|room| room.is_some()))
            .heat_out(Side::Outside, self.cable_heat(|room| room.is_none()))
    }

    pub fn part(&self, id: &PartId) -> Option<&Part> {
        self.find(id).map(|index| &self.branches[index].part)
    }

    /// To switch a breaker, or to put in another size.
    pub fn part_mut(&mut self, id: &PartId) -> Option<&mut Part> {
        self.find(id).map(|index| &mut self.branches[index].part)
    }

    pub fn load(&self, id: &PartId) -> Option<&Load> {
        self.find_load(id).map(|index| &self.loads[index].load)
    }

    /// To set what a load asks for.
    pub fn load_mut(&mut self, id: &PartId) -> Option<&mut Load> {
        self.find_load(id).map(|index| &mut self.loads[index].load)
    }

    fn taken_by(&self, load: usize) -> Flow {
        let (voltage, current) = &self.taken[load];
        Flow::new(voltage, current)
    }

    fn cable_heat(&self, is_there: impl Fn(Option<&Id>) -> bool) -> f64 {
        let branches = self.branches.iter().enumerate();
        let cables = branches.filter(|(_, it)| match &it.part {
            Part::Cable(cable) => is_there(cable.room()),
            Part::Breaker(_) | Part::Meter(_) | Part::Joint => false,
        });
        cables.map(|(index, _)| self.losses_in(index)).sum()
    }

    fn losses_in(&self, index: usize) -> f64 {
        let Some((near, far)) = self.ways[index] else {
            return 0.0;
        };
        let (voltages, currents) = (self.solver.voltages(), &self.solver.currents()[far]);
        let drops = voltages[near].iter().zip(&voltages[far]);
        let parts = drops.zip(currents);
        parts
            .map(|((near, far), current)| ((near - far) * current.conj()).re)
            .sum()
    }

    fn find(&self, id: &PartId) -> Option<usize> {
        self.branches.binary_search_by(|it| it.id.cmp(id)).ok()
    }

    fn find_load(&self, id: &PartId) -> Option<usize> {
        self.loads.binary_search_by(|it| it.id.cmp(id)).ok()
    }
}

/// What a part has from step to step, for a saved moment.
fn state_of(part: &Part) -> Option<&dyn Keep> {
    match part {
        Part::Breaker(it) => Some(it),
        Part::Meter(it) => Some(it),
        Part::Cable(_) | Part::Joint => None,
    }
}

fn state_name(id: &PartId) -> String {
    match id {
        PartId::Inside { part, .. } => part.to_string(),
        PartId::Cable(_) | PartId::Load(_) => id.to_string(),
    }
}

/// What enters a branch between two junctions of the solver.
fn through(solver: &Solver, way: Option<(usize, usize)>) -> Flow {
    way.map_or_else(Flow::default, |(near, far)| {
        Flow::new(&solver.voltages()[near], &solver.currents()[far])
    })
}

fn phases(conductors: &Conductors) -> [f64; 3] {
    std::array::from_fn(|phase| conductors[phase].norm())
}

fn phase_voltages(voltage: &Conductors) -> [f64; 3] {
    std::array::from_fn(|phase| (voltage[phase] - voltage[NEUTRAL]).norm())
}
