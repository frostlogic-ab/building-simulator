//! The electrical network of a building at work: its supply, cables and breakers, and
//! what each piece of equipment uses.
//!
//! It is there in a building with an electricity supply. In one without, nobody knows
//! where the electricity comes from, and all equipment has power.
//!
//! Equipment that waits for a pipe or a duct is in it too, because its controller works
//! as soon as it has power.

use std::collections::BTreeMap;

use super::description::{EquipmentType, Part, PhaseName, Phases};
use super::parts::{PartId, PartType, Works, build};
use crate::model::connection::{Connection, End, Medium};
use crate::model::equipment::Equipment;
use crate::model::file::{CONNECTIONS, EQUIPMENT};
use crate::model::moment::{Restoring, SavedMoment};
use crate::model::values::Value;
use crate::model::{Building, Id, Problem};
use crate::physics::balance::{HeatReport, Side};
use crate::physics::electric_network::{
    self, Branch, BreakerState, Cable, ElectricNetwork, Load, LoadAt, Machine, Phase, Supply,
    Wiring,
};
use crate::points::{PointId, Points};

/// The name of the network in the heat reports. No id has a space.
const NETWORK: &str = "electrical network";

/// The equipment that brings electricity to a building, with the part that does so.
pub fn supplies_of(building: &Building) -> impl Iterator<Item = (usize, &Equipment, &Part)> {
    let equipment = building.equipment().iter().enumerate();
    equipment.flat_map(|(index, equipment)| {
        let body = building.type_of(equipment).body.iter();
        let supplies = body.filter(|it| it.part_type == PartType::ElectricitySupply);
        supplies.map(move |part| (index, equipment, part))
    })
}

/// Everything electric in a building with an electricity supply.
pub struct Electricity {
    network: ElectricNetwork,
    consumers: Vec<Consumer>,
    /// The place of each piece of equipment in `consumers`.
    places: BTreeMap<Id, usize>,
    /// Each with the point that says where its handle stands.
    breakers: Vec<(PointId, electric_network::PartId)>,
    /// What passed in the last step before a change of the building. The network only knows
    /// that again after the next step.
    passed: Option<BTreeMap<electric_network::PartId, electric_network::Flow>>,
}

/// A piece of equipment that needs electricity.
pub struct Consumer {
    pub equipment: Id,
    load: electric_network::PartId,
    /// Where it takes the electricity.
    at: End,
    /// What its electronics use as soon as there is power, in W.
    standby: f64,
    /// The room that it stands in, by its place in the list of the plant.
    pub room: Option<usize>,
    /// Whether there was power in the last step.
    has_power: bool,
}

impl Consumer {
    /// What its electronics use now, which becomes heat where it stands, in W.
    pub fn electronics(&self) -> f64 {
        if self.has_power { self.standby } else { 0.0 }
    }
}

impl Electricity {
    /// `None` in a building without an electricity supply. `room_of` gives the place of the
    /// room of a piece of equipment in the list of the plant.
    ///
    /// # Errors
    /// What is wrong with the building.
    pub fn of(
        building: &Building,
        room_of: impl Fn(&Equipment) -> Option<usize>,
    ) -> Result<Option<Self>, Problem> {
        let mut supplies = supplies_of(building);
        let Some((_, source, part)) = supplies.next() else {
            return Ok(None);
        };
        if let Some((index, _, _)) = supplies.next() {
            let field = format!("equipment[{index}].type");
            let message = format!(
                "a building can have one electricity supply, and \"{}\" is there already",
                source.id
            );
            return Err(Problem::new(EQUIPMENT, field, message));
        }
        let Ok(built) = build(part, source, 0.0) else {
            unreachable!("a supply of any voltage is possible");
        };
        let Works::ElectricitySupply(voltage) = built.works else {
            unreachable!("it is a supply");
        };
        let supply = Supply {
            at: place(source, &part.paths["electricity"].to),
            voltage,
        };

        let (mut branches, mut breakers) = (Vec::new(), Vec::new());
        for equipment in building.equipment() {
            let equipment_type = building.type_of(equipment);
            let is_inside = |it: &&Part| {
                let paths = it.part_type.paths().iter();
                let is_electric = paths.clone().any(|(_, it)| *it == Medium::Electricity);
                is_electric && it.part_type != PartType::ElectricitySupply
            };
            for part in equipment_type.body.iter().filter(is_inside) {
                let built = build(part, equipment, 0.0).expect("each size is in its range");
                for (path, it) in built.electricity {
                    let path = &part.paths[path];
                    branches.push(Branch {
                        id: id_in(equipment, &part.id),
                        from: place(equipment, &path.from),
                        to: place(equipment, &path.to),
                        part: it,
                    });
                }
            }
            breakers.extend(breakers_in(equipment, equipment_type));
        }
        let cables = building.connections().iter();
        let cables = cables.filter(|it| it.medium == Medium::Electricity);
        branches.extend(cables.map(|it| cable(building, it)));

        let equipment = building.equipment().iter();
        let (consumers, loads): (Vec<_>, Vec<_>) = equipment
            .filter_map(|it| consumer(it, building.type_of(it), room_of(it)))
            .unzip();
        let network = ElectricNetwork::new(supply, branches, loads);
        let network = network.map_err(|error| {
            let field = match &error.part {
                electric_network::PartId::Cable(id) => {
                    let mut all = building.connections().iter();
                    all.position(|it| it.id == *id)
                        .map(|index| (CONNECTIONS, format!("connections[{index}]")))
                }
                electric_network::PartId::Inside { equipment, .. }
                | electric_network::PartId::Load(equipment) => {
                    let mut all = building.equipment().iter();
                    all.position(|it| it.id == *equipment)
                        .map(|index| (EQUIPMENT, format!("equipment[{index}]")))
                }
            };
            let (file, field) = field.expect("the part is from the building");
            Problem::new(file, field, error.to_string())
        })?;
        let places = consumers.iter().enumerate();
        let places = places.map(|(index, it): (_, &Consumer)| (it.equipment.clone(), index));
        Ok(Some(Self {
            network,
            places: places.collect(),
            consumers,
            breakers,
            passed: None,
        }))
    }

    /// Continues from `old`, the network before a change of the building.
    pub fn continue_from(&mut self, old: &Self) {
        self.network.continue_from(&old.network);
        self.passed = Some(old.passing().map(|(id, it)| (id.clone(), it)).collect());
    }

    pub fn save_in(&self, moment: &mut SavedMoment) {
        self.network.save_in(moment);
    }

    pub fn restore_from(&mut self, saved: &mut Restoring) {
        self.network.restore_from(saved);
    }

    pub fn consumers(&self) -> &[Consumer] {
        &self.consumers
    }

    /// Switches every breaker as its handle stands.
    pub fn follow_handles(&mut self, points: &Points) {
        for (point, id) in &self.breakers {
            let is_on = is_on(points, point);
            let Some(electric_network::Part::Breaker(breaker)) = self.network.part_mut(id) else {
                unreachable!("{id} is a breaker");
            };
            if is_on && breaker.state() != BreakerState::On {
                breaker.switch_on();
            } else if !is_on && breaker.state() == BreakerState::On {
                breaker.switch_off();
            }
        }
    }

    /// The handles that still stand at On, although the breaker has switched itself off.
    pub fn just_tripped<'a>(&'a self, points: &'a Points) -> impl Iterator<Item = &'a PointId> {
        self.tripped().filter(|point| is_on(points, point))
    }

    /// The handles of the breakers that switched themselves off, and that nobody has
    /// switched on since.
    pub fn tripped(&self) -> impl Iterator<Item = &PointId> {
        let tripped = self.breakers.iter().filter(|(_, id)| {
            matches!(
                self.network.part(id),
                Some(electric_network::Part::Breaker(it)) if it.state() == BreakerState::Tripped
            )
        });
        tripped.map(|(point, _)| point)
    }

    /// What passed every cable, breaker and meter in the last step.
    pub fn passing(
        &self,
    ) -> impl Iterator<Item = (&electric_network::PartId, electric_network::Flow)> {
        let flows = self.network.flows();
        flows.map(|(id, now)| match &self.passed {
            Some(passed) => (id, passed.get(id).copied().unwrap_or_default()),
            None => (id, now),
        })
    }

    /// Whether this equipment has power in the next step. Equipment that needs none has.
    pub fn has_power(&self, equipment: &Id) -> bool {
        let place = self.places.get(equipment);
        place.is_none_or(|it| self.network.has_power(&self.consumers[*it].at))
    }

    /// Finds out who has power in this step.
    pub fn begin_step(&mut self) {
        for it in &mut self.consumers {
            it.has_power = self.network.has_power(&it.at);
        }
    }

    /// Moves the network one step. `parts` says what the parts of each consumer use, in W,
    /// besides its electronics.
    pub fn step(&mut self, parts: impl Fn(usize) -> f64) {
        for (index, it) in self.consumers.iter().enumerate() {
            let power = it.electronics() + parts(index);
            match self.network.load_mut(&it.load) {
                Some(Load::Machine(machine)) => machine.set_power(power),
                other => unreachable!("{other:?} is not what a consumer has"),
            }
        }
        self.passed = None;
        let outcome = self.network.step();
        debug_assert!(outcome.is_solved(), "{outcome:?}");
    }

    /// The heat that the cables in a room give to it, in W.
    pub fn heat_from_cables(&self, room: &Id) -> f64 {
        self.network.heat_to(room)
    }

    /// The power that enters a part, in kW.
    pub fn power(&self, part: &PartId) -> f64 {
        self.flow(part).power / 1000.0
    }

    /// The current that enters a part, in A.
    pub fn current(&self, part: &PartId, phase: PhaseName) -> f64 {
        self.flow(part).currents[phase as usize]
    }

    /// Between a phase and neutral, in V. Zero where no cable comes.
    pub fn voltage(&self, place: &End, phase: PhaseName) -> f64 {
        let voltages = self.network.voltages(place);
        voltages.map_or(0.0, |it| it[phase as usize])
    }

    /// What a meter has counted, in kWh.
    pub fn energy(&self, part: &PartId) -> f64 {
        match self.network.part(&electric(part)) {
            Some(electric_network::Part::Meter(it)) => it.energy(),
            other => unreachable!("{part} is {other:?}, not a meter"),
        }
    }

    /// What the whole building takes, in W.
    pub fn supplied(&self) -> f64 {
        self.network.supplied().power
    }

    fn flow(&self, part: &PartId) -> electric_network::Flow {
        self.network.flow(&electric(part)).unwrap_or_default()
    }

    /// That of the cables, and one for the electronics of each piece of equipment. What the
    /// other parts use, they report themselves.
    pub fn heat_reports(&self) -> impl Iterator<Item = HeatReport> {
        let electronics = self.consumers.iter().map(|it| {
            let heat = it.electronics();
            let around = match it.room {
                Some(_) => Side::Part,
                None => Side::Outside,
            };
            HeatReport::new(format!("{} electronics", it.equipment), 0.0)
                .heat_in(Side::Part, heat)
                .heat_out(around, heat)
        });
        std::iter::once(self.network.heat_report(NETWORK)).chain(electronics)
    }
}

/// Every breaker of `equipment`, with its handle.
fn breakers_in(
    equipment: &Equipment,
    equipment_type: &EquipmentType,
) -> impl Iterator<Item = (PointId, electric_network::PartId)> {
    let is_breaker = |id: &&Id| {
        let mut body = equipment_type.body.iter();
        body.any(|it| it.id == **id && it.part_type == PartType::Breaker)
    };
    equipment_type.actuators.iter().flat_map(move |actuator| {
        let breakers = actuator.moves.iter().filter(is_breaker);
        breakers.map(|part| {
            let point = PointId::new(equipment.id.clone(), actuator.id.clone());
            (point, id_in(equipment, part))
        })
    })
}

fn consumer(
    equipment: &Equipment,
    equipment_type: &EquipmentType,
    room: Option<usize>,
) -> Option<(Consumer, LoadAt)> {
    let power = equipment_type.power.as_ref()?;
    let load = electric_network::PartId::Load(equipment.id.clone());
    let at = place(equipment, &power.from);
    let wiring = match power.phases {
        Phases::One => Wiring::Single(phase_of(&equipment.id)),
        Phases::Three => Wiring::Three,
    };
    let consumer = Consumer {
        equipment: equipment.id.clone(),
        load: load.clone(),
        at: at.clone(),
        standby: power.standby_w,
        room,
        has_power: false,
    };
    let load = LoadAt {
        id: load,
        at,
        wiring,
        load: Load::Machine(Machine::new(power.power_factor)),
    };
    Some((consumer, load))
}

/// Always the same for the same id, whatever else there is in the building.
fn phase_of(equipment: &Id) -> Phase {
    let sum: usize = equipment.as_str().bytes().map(usize::from).sum();
    [Phase::L1, Phase::L2, Phase::L3][sum % 3]
}

/// A cable is in a room when both its ends are, as a pipe is.
fn cable(building: &Building, connection: &Connection) -> Branch {
    let size = |id: &str| match connection.sizes[id].value {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the building is checked"),
    };
    let room_at = |end: &End| {
        let mut equipment = building.equipment().iter();
        equipment.find(|it| it.id == end.id)?.room.clone()
    };
    let cable = Cable::new(size("length"), size("cross-section"));
    let room = room_at(&connection.from).filter(|it| room_at(&connection.to).as_ref() == Some(it));
    let cable = match room {
        Some(room) => cable.in_room(room),
        None => cable,
    };
    Branch {
        id: electric_network::PartId::Cable(connection.id.clone()),
        from: connection.from.clone(),
        to: connection.to.clone(),
        part: electric_network::Part::Cable(cable),
    }
}

fn is_on(points: &Points, breaker: &PointId) -> bool {
    match points.values(breaker).and_then(|it| it.true_value) {
        Some(Value::Switch(is_on)) => is_on,
        other => unreachable!("{breaker} is {other:?}, and not on or off"),
    }
}

fn place(equipment: &Equipment, place: &Id) -> End {
    End {
        id: equipment.id.clone(),
        port: place.clone(),
    }
}

fn id_in(equipment: &Equipment, part: &Id) -> electric_network::PartId {
    electric_network::PartId::Inside {
        equipment: equipment.id.clone(),
        part: part.clone(),
    }
}

fn electric(PartId { equipment, part }: &PartId) -> electric_network::PartId {
    electric_network::PartId::Inside {
        equipment: equipment.clone(),
        part: part.clone(),
    }
}
