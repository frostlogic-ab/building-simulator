//! The refrigerant circuits of a building, and the refrigerants that they can have.
//!
//! Parts in one piece of equipment and pipes between several make a circuit together.
//! Its receiver says which refrigerant it has.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use schemars::JsonSchema;
use serde::Deserialize;

use super::parts::PartId;
use crate::model::Building;
use crate::model::connection::{Connection, End, Medium};
use crate::model::moment::{Restoring, SavedMoment};
use crate::model::values::Value;
use crate::physics::balance::{HeatReport, Side};
use crate::physics::frost::{Frost, Section, Surface};
use crate::physics::heater::ElectricHeater;
use crate::physics::media::Air;
use crate::physics::network::Branch;
use crate::physics::refrigerant::{
    BranchId, Circuit, Compressor, CompressorSize, ExpansionValve, HeatExchanger,
    HeatExchangerSize, Part, Pipe, Place, Receiver, Refrigerant, SECTIONS, SafetyValve, State,
    Stream, Width,
};
use crate::physics::water_network::WaterNetwork;

/// The air outside a pipe, in Pa. Pressure sensors count from there.
const ATMOSPHERE: f64 = 101_325.0;

/// What a pressure sensor shows, in bar above the air outside, when the pressure is `pascal`.
pub fn gauge(pascal: f64) -> f64 {
    (pascal - ATMOSPHERE) / 100_000.0
}

/// The pressure in Pa when a sensor shows `gauge` bar.
pub fn absolute(gauge: f64) -> f64 {
    gauge * 100_000.0 + ATMOSPHERE
}

/// A refrigerant that this program has a table of. To add one, see CONTRIBUTING.md.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum RefrigerantName {
    /// R290.
    Propane,
    /// R744.
    CarbonDioxide,
}

impl RefrigerantName {
    pub fn table(self) -> Arc<Refrigerant> {
        static PROPANE: LazyLock<Arc<Refrigerant>> =
            LazyLock::new(|| built_in(include_str!("../../data/refrigerants/propane.json")));
        static CARBON_DIOXIDE: LazyLock<Arc<Refrigerant>> =
            LazyLock::new(|| built_in(include_str!("../../data/refrigerants/carbon-dioxide.json")));
        match self {
            Self::Propane => Arc::clone(&PROPANE),
            Self::CarbonDioxide => Arc::clone(&CARBON_DIOXIDE),
        }
    }
}

/// # Panics
/// If the table has a mistake, which a test would have found.
fn built_in(table: &str) -> Arc<Refrigerant> {
    let table = Refrigerant::read(table);
    Arc::new(table.unwrap_or_else(|error| panic!("built-in refrigerant: {error}")))
}

/// What a part does to the refrigerant, before it is known which one that is.
#[derive(Clone)]
pub enum Sized {
    Compressor(CompressorSize),
    ExpansionValve(Width),
    HeatExchanger(HeatExchangerSize),
    Receiver(Receiver, RefrigerantName),
    GasOutlet,
    SafetyValve(SafetyValve),
    Pipe(Pipe),
}

/// All refrigerant circuits of a building.
#[derive(Default)]
pub struct Refrigeration {
    circuits: Vec<Circuit>,
    exchangers: Vec<ExchangerAtWork>,
}

/// An evaporator or a condenser.
pub struct ExchangerAtWork {
    pub refrigerant: BranchId,
    /// Its other side in the water network. `None` when that is air.
    pub water: Option<BranchId>,
    /// What the water in the air does to it. Only an evaporator that cools air has this.
    pub coil: Option<ColdCoil>,
}

/// Where an evaporator has its air from, by its place in the lists of the plant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Space {
    Room(usize),
    /// A display case.
    Case(usize),
}

/// An evaporator in air, with what settles on it.
pub struct ColdCoil {
    pub id: PartId,
    /// The way of the air through it, in the air network.
    pub air: BranchId,
    /// Between two fins, in m.
    pub fin_spacing: f64,
    /// Whose air it cools.
    pub space: Option<Space>,
    /// What melts the frost, if there is anything.
    pub heater: Option<(PartId, ElectricHeater)>,
    /// `None` until the circuits are put together.
    frost: Option<Frost>,
    /// Of the air in its space, in °C.
    around: f64,
    last: CoilHeat,
}

/// The heat that a coil passed on in the last step, in W.
#[derive(Clone, Copy, Default)]
struct CoilHeat {
    from_heater: f64,
    from_moisture: f64,
    to_metal: f64,
    to_space: f64,
}

/// Air behind an evaporator or a condenser.
pub struct AirPassed {
    /// °C.
    pub temperature: f64,
    /// kg for each kg of air.
    pub water: f64,
}

/// How much of what a coil moves with its fan it moves without, because warm air rises from
/// it and cold air sinks. Assumption: about 2 W/(m²·K), and 25 with the fan.
const WITHOUT_FAN: f64 = 0.08;

/// From this share of the usual air flow on, that no longer counts.
const HARDLY_MOVES: f64 = 0.1;

impl ColdCoil {
    pub fn new(
        id: PartId,
        air: BranchId,
        fin_spacing: f64,
        space: Option<Space>,
        heater: Option<(PartId, ElectricHeater)>,
    ) -> Self {
        Self {
            id,
            air,
            fin_spacing,
            space,
            heater,
            frost: None,
            around: 0.0,
            last: CoilHeat::default(),
        }
    }

    pub fn frost(&self) -> &Frost {
        self.frost.as_ref().expect("the circuits are together")
    }

    /// The heat that it gave to its space while its fan stood still, in W. Below zero, it
    /// cooled that.
    pub fn heat_to_space(&self) -> f64 {
        self.last.to_space
    }

    /// Of the air in its space, in °C, for the next step.
    pub fn set_around(&mut self, temperature: f64) {
        self.around = temperature;
    }

    /// The name of its frost in a saved moment.
    fn name(&self) -> String {
        format!("frost on {}", self.id.part)
    }

    /// Lets `air` pass the evaporator `refrigerant` in `circuit`, with `water` in each kg.
    fn pass(
        &mut self,
        circuit: &mut Circuit,
        refrigerant: &BranchId,
        air: Air,
        water: f64,
    ) -> AirPassed {
        let frost = self.frost.as_mut().expect("the circuits are together");
        let covers = std::array::from_fn(|it| frost.resistance(it));
        let stream = Stream {
            capacity_flow: air.capacity_flow(),
            temperature: air.temperature,
        };
        let temperature = circuit.pass_covered(refrigerant, stream, &covers);
        let Some(Part::HeatExchanger(exchanger)) = circuit.branch(refrigerant).map(|it| &it.part)
        else {
            unreachable!("it is an evaporator");
        };
        let metal = *exchanger.metal();
        let conductance = exchanger.clean_conductance(stream.capacity_flow);
        let built = exchanger.built_conductance() / SECTIONS as f64;
        let sections: [_; SECTIONS] = std::array::from_fn(|it| {
            let index = SECTIONS - 1 - it;
            let section = Section {
                metal: metal[index],
                heat: exchanger.heat_from_outside()[index],
                conductance,
                heat_capacity: exchanger.heat_capacity(),
            };
            (index, section)
        });
        let mut heat = [0.0; SECTIONS];
        let water = frost.step(air.flow, water, &sections, &mut heat);

        let from_heater = self.heater.as_ref().map_or(0.0, |(_, it)| it.power());
        let moves = (conductance / built / HARDLY_MOVES).min(1.0);
        let still = self
            .space
            .map_or(0.0, |_| WITHOUT_FAN * built * (1.0 - moves));
        let mut to_space = 0.0;
        for (heat, metal) in heat.iter_mut().zip(metal) {
            let rises = still * (metal - self.around);
            *heat += from_heater / SECTIONS as f64 - rises;
            to_space += rises;
        }
        circuit.warm(refrigerant, &heat);
        self.last = CoilHeat {
            from_heater,
            from_moisture: frost.heat_from_moisture(),
            to_metal: heat.iter().sum(),
            to_space,
        };
        AirPassed { temperature, water }
    }

    fn heat_reports(&self) -> impl Iterator<Item = HeatReport> {
        let CoilHeat {
            from_heater,
            from_moisture,
            to_metal,
            to_space,
        } = self.last;
        let own = HeatReport::new(self.id.to_string(), self.frost().stored())
            .heat_in(Side::Part, from_heater)
            .heat_in(Side::Outside, from_moisture)
            .heat_out(Side::Part, to_metal)
            .heat_out(Side::Part, to_space);
        let heater = self.heater.iter();
        let heater = heater.map(|(id, heater)| heater.heat_report(id.to_string()));
        heater.chain([own])
    }
}

/// Something that cannot be, and the part where it is.
pub struct Impossible {
    pub part: BranchId,
    pub message: String,
}

impl Refrigeration {
    /// Joins the parts inside the equipment with the refrigerant pipes of `building`.
    /// Everything has `temperature`, in °C.
    ///
    /// # Errors
    /// Why some circuits cannot be.
    pub fn new(
        building: &Building,
        parts: Vec<Branch<Sized>>,
        mut exchangers: Vec<ExchangerAtWork>,
        temperature: f64,
    ) -> Result<Self, Vec<Impossible>> {
        let mut problems = Vec::new();
        let connections = building.connections().iter();
        let pipes = connections.filter(|it| it.medium == Medium::Refrigerant);
        let branches = parts.into_iter().chain(pipes.map(pipe)).collect();
        let circuits = joined(branches).into_iter().filter_map(|branches| {
            circuit(branches, temperature)
                .map_err(|problem| problems.push(*problem))
                .ok()
        });
        let circuits: Vec<Circuit> = circuits.collect();
        if problems.is_empty() {
            for it in &mut exchangers {
                let Some(coil) = &mut it.coil else {
                    continue;
                };
                let mut found = circuits
                    .iter()
                    .filter_map(|all| all.branch(&it.refrigerant));
                let Some(Part::HeatExchanger(exchanger)) = found.next().map(|it| &it.part) else {
                    unreachable!("every exchanger is in a circuit");
                };
                let surface = Surface::of_coil(exchanger.built_conductance(), coil.fin_spacing);
                coil.frost = Some(Frost::new(surface, SECTIONS));
            }
            Ok(Self {
                circuits,
                exchangers,
            })
        } else {
            Err(problems)
        }
    }

    /// Continues from `old`, the circuits before a change of the building.
    pub fn continue_from(&mut self, old: &Self) {
        for circuit in &mut self.circuits {
            let name = name_of(circuit);
            circuit.continue_from(&old.circuits, |it| name_of(it) == name);
        }
        for it in &mut self.exchangers {
            let mut before = old.exchangers.iter();
            let before = before.find(|old| old.refrigerant == it.refrigerant);
            if let Some(coil) = &mut it.coil
                && let Some(before) = before.and_then(|it| it.coil.as_ref())
                && let Some(frost) = &mut coil.frost
            {
                frost.replace(before.frost());
                coil.last = before.last;
            }
        }
    }

    /// Every evaporator that cools air, by its place in the list of the exchangers.
    pub fn coils(&self) -> impl Iterator<Item = &ColdCoil> {
        self.exchangers.iter().filter_map(|it| it.coil.as_ref())
    }

    pub fn coils_mut(&mut self) -> impl Iterator<Item = &mut ColdCoil> {
        self.exchangers.iter_mut().filter_map(|it| it.coil.as_mut())
    }

    /// What melts the frost on an evaporator, by the id of that heater.
    pub fn defrost_heater(&self, id: &PartId) -> Option<&ElectricHeater> {
        let mut heaters = self.coils().filter_map(|it| it.heater.as_ref());
        heaters.find(|(it, _)| it == id).map(|(_, heater)| heater)
    }

    pub fn defrost_heater_mut(&mut self, id: &PartId) -> Option<&mut ElectricHeater> {
        let mut heaters = self.coils_mut().filter_map(|it| it.heater.as_mut());
        heaters.find(|(it, _)| it == id).map(|(_, heater)| heater)
    }

    /// The metal of an evaporator or a condenser where it is coldest, in °C.
    pub fn coldest_metal(&self, exchanger: &BranchId) -> Option<f64> {
        match self.part(exchanger)? {
            Part::HeatExchanger(it) => it.metal().iter().copied().reduce(f64::min),
            _ => None,
        }
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for circuit in &self.circuits {
            circuit.save_in(moment);
        }
        for coil in self.coils() {
            moment.put((&coil.id).into(), coil.name(), coil.frost());
        }
    }

    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for circuit in &mut self.circuits {
            circuit.restore_from(saved);
        }
        for coil in self.coils_mut() {
            let name = coil.name();
            // Moments from before there was frost have none, and the coil is then clean.
            if saved.has((&coil.id).into(), &name)
                && let Some(frost) = &mut coil.frost
            {
                saved.restore((&coil.id).into(), &name, frost);
            }
        }
    }

    pub fn circuits(&self) -> &[Circuit] {
        &self.circuits
    }

    pub fn part(&self, id: &BranchId) -> Option<&Part> {
        self.circuits
            .iter()
            .find_map(|it| Some(&it.branch(id)?.part))
    }

    pub fn part_mut(&mut self, id: &BranchId) -> Option<&mut Part> {
        self.circuits.iter_mut().find_map(|it| it.part_mut(id))
    }

    /// The state where parts meet.
    pub fn state(&self, place: &End) -> Option<&State> {
        let place = Place::Between(place.clone());
        self.circuits.iter().find_map(|it| it.state(&place))
    }

    /// What a pressure sensor shows there: bar above the air outside.
    pub fn pressure(&self, place: &End) -> Option<f64> {
        Some(gauge(self.state(place)?.pressure))
    }

    /// The electricity that a compressor uses, in W.
    pub fn power(&self, compressor: &BranchId) -> Option<f64> {
        let mut circuits = self.circuits.iter();
        circuits.find_map(|it| it.power_of(compressor))
    }

    /// Lets water, or air without its moisture, pass the exchanger with this place in the list, and returns the
    /// temperature at which it leaves.
    pub fn pass(&mut self, exchanger: usize, stream: Stream) -> f64 {
        let id = &self.exchangers[exchanger].refrigerant;
        let mut circuits = self.circuits.iter_mut();
        let circuit = circuits.find(|it| it.branch(id).is_some());
        circuit
            .expect("every exchanger is in a circuit")
            .pass(id, stream)
    }

    /// Lets air pass the exchanger with this place in the list, with `water` in each kg.
    pub fn pass_air(&mut self, exchanger: usize, air: Air, water: f64) -> AirPassed {
        let it = &mut self.exchangers[exchanger];
        if let Some(coil) = &mut it.coil {
            let mut circuits = self.circuits.iter_mut();
            let circuit = circuits.find(|all| all.branch(&it.refrigerant).is_some());
            let circuit = circuit.expect("every exchanger is in a circuit");
            return coil.pass(circuit, &it.refrigerant, air, water);
        }
        let stream = Stream {
            capacity_flow: air.capacity_flow(),
            temperature: air.temperature,
        };
        AirPassed {
            temperature: self.pass(exchanger, stream),
            water,
        }
    }

    /// Lets the water pass all exchangers that have it.
    pub fn pass_water(&mut self, water: &mut WaterNetwork) {
        for index in 0..self.exchangers.len() {
            let Some(id) = self.exchangers[index].water.clone() else {
                continue;
            };
            let entering = water.entering(&id).expect("the water knows it");
            let stream = Stream {
                capacity_flow: entering.capacity_flow(),
                temperature: entering.temperature,
            };
            water.set_leaving(&id, self.pass(index, stream));
        }
    }

    /// Moves the refrigerant one step, after air and water have passed.
    pub fn step(&mut self) {
        for circuit in &mut self.circuits {
            circuit.step();
        }
    }

    /// One for each circuit, under the name of its first receiver, and those of the frost on
    /// its evaporators and of what melts it.
    pub fn heat_reports(&self) -> impl Iterator<Item = HeatReport> {
        let circuits = self.circuits.iter();
        let circuits = circuits.map(|it| it.heat_report(name_of(it)));
        circuits.chain(self.coils().flat_map(ColdCoil::heat_reports))
    }
}

fn pipe(connection: &Connection) -> Branch<Sized> {
    let size = |id: &str| match connection.sizes[id].value {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the building is checked"),
    };
    Branch {
        id: BranchId::Connection(connection.id.clone()),
        from: connection.from.clone(),
        to: connection.to.clone(),
        part: Sized::Pipe(Pipe::new(size("length"), size("diameter") / 1000.0)),
    }
}

/// Divides `branches` into those that hang together.
fn joined(branches: Vec<Branch<Sized>>) -> Vec<Vec<Branch<Sized>>> {
    let mut groups: Vec<Vec<Branch<Sized>>> = Vec::new();
    // Which group has a place.
    let mut places: BTreeMap<End, usize> = BTreeMap::new();
    for branch in branches {
        let found = [&branch.from, &branch.to].map(|it| places.get(it).copied());
        let group = found[0].or(found[1]).unwrap_or_else(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        if let Some(other) = found[1].filter(|it| *it != group) {
            // The branch joins two groups. The other one stays empty.
            let moved = std::mem::take(&mut groups[other]);
            groups[group].extend(moved);
            for place in places.values_mut().filter(|it| **it == other) {
                *place = group;
            }
        }
        places.insert(branch.from.clone(), group);
        places.insert(branch.to.clone(), group);
        groups[group].push(branch);
    }
    groups.retain(|it| !it.is_empty());
    groups
}

/// Fills one circuit.
fn circuit(branches: Vec<Branch<Sized>>, temperature: f64) -> Result<Circuit, Box<Impossible>> {
    let problem = |part: &BranchId, message: String| {
        Box::new(Impossible {
            part: part.clone(),
            message,
        })
    };
    let mut receivers = branches.iter().filter_map(|it| match it.part {
        Sized::Receiver(_, name) => Some((&it.id, name)),
        _ => None,
    });
    let Some((_, name)) = receivers.next() else {
        let is_inside = |it: &&Branch<Sized>| matches!(it.id, BranchId::Inside { .. });
        let part = branches.iter().find(is_inside).unwrap_or(&branches[0]);
        let message = "its circuit has no receiver, and so no refrigerant";
        return Err(problem(&part.id, message.to_owned()));
    };
    if let Some((id, other)) = receivers.find(|(_, other)| *other != name) {
        let [own, first] = [other, name].map(|it| {
            let table = it.table();
            format!("{} ({})", table.name().to_lowercase(), table.designation())
        });
        let message = format!(
            "it is filled with {own}, but another receiver in its circuit has {first}. A circuit \
             can have only one refrigerant"
        );
        return Err(problem(id, message));
    }
    let refrigerant = name.table();
    let mut filled = Vec::with_capacity(branches.len());
    for branch in branches {
        let part = match branch.part {
            Sized::Compressor(size) => Part::Compressor(Compressor::new(size)),
            Sized::ExpansionValve(open) => Part::ExpansionValve(ExpansionValve::new(open)),
            Sized::HeatExchanger(size) => {
                let exchanger = HeatExchanger::new(size, &refrigerant, temperature)
                    .map_err(|error| problem(&branch.id, error.to_string()))?;
                Part::HeatExchanger(Box::new(exchanger))
            }
            Sized::Receiver(receiver, _) => {
                let fits = receiver.check(&refrigerant);
                fits.map_err(|error| problem(&branch.id, error.to_string()))?;
                Part::Receiver(receiver)
            }
            Sized::GasOutlet => Part::GasOutlet,
            Sized::SafetyValve(valve) => Part::SafetyValve(valve),
            Sized::Pipe(pipe) => Part::Pipe(pipe),
        };
        filled.push(Branch {
            id: branch.id,
            from: branch.from,
            to: branch.to,
            part,
        });
    }
    Ok(Circuit::new(refrigerant, filled, temperature))
}

/// The first receiver of a circuit, for example `chiller-1/receiver`.
fn name_of(circuit: &Circuit) -> String {
    let mut branches = circuit.branches().iter();
    let receiver = branches.find(|it| matches!(it.part, Part::Receiver(_)));
    match receiver.map(|it| &it.id) {
        Some(BranchId::Inside {
            equipment, part, ..
        }) => format!("{equipment}/{part}"),
        _ => unreachable!("every circuit has a receiver, inside equipment"),
    }
}
