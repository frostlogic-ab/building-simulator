//! All equipment of a building at work, joined with the rooms, the outdoors and
//! the heating water.
//!
//! Nothing here knows a type of equipment. It knows only the parts that the types
//! are made of.

use super::air::{AirHeat, CoilAtWork, Passes, WheelAtWork};
use super::description::{Measures, Sensor};
use super::parts::{Built, PartType, Valve, Works, build};
use super::points;
use super::water::{self, PartId};
use crate::model::connection::End;
use crate::model::equipment::Equipment;
use crate::model::file::EQUIPMENT;
use crate::model::room as model;
use crate::model::values::Value;
use crate::model::{Building, Id, OUTDOOR, Problem};
use crate::physics::air_network::{AirNetwork, Branch, BranchId, LITRE_PER_SECOND, Part};
use crate::physics::balance::{HeatReport, Side};
use crate::physics::heat_source::HeatSource;
use crate::physics::heater::ElectricHeater;
use crate::physics::media::Water;
use crate::physics::room::{Gains, Inputs, Outdoor, Room};
use crate::physics::valve::FlowCoefficient;
use crate::points::{PointId, Points};

/// The temperature of everything at first, in °C, where the building does not say
/// another.
const START_TEMPERATURE: f64 = 20.0;

/// The setting of a room that it starts at.
const HEAT_TO: &str = "heat-to";

/// Everything in a building that the physics moves.
pub struct Plant {
    air: AirNetwork,
    air_heat: AirHeat,
    /// The number of the outdoors in `air_heat`. `None` when no duct ends there.
    outdoors: Option<usize>,
    rooms: Vec<RoomAtWork>,
    wheels: Vec<WheelAtWork>,
    coils: Vec<CoilAtWork>,
    valves: Vec<ValveAtWork>,
    circuits: Vec<CircuitAtWork>,
    heaters: Vec<HeaterAtWork>,
    actuators: Vec<ActuatorAtWork>,
    sensors: Vec<(PointId, Feels)>,
}

struct RoomAtWork {
    id: Id,
    room: Room,
    /// Its number in the air. `None` when no duct ends there.
    air: Option<usize>,
}

struct ValveAtWork {
    id: PartId,
    valve: Valve,
    /// From 0 to 1.
    opening: f64,
}

struct CircuitAtWork {
    id: PartId,
    source: HeatSource,
    /// The resistances from supply to return, as places in the other lists.
    valves: Vec<usize>,
    /// In the order of the water, with how easily it passes.
    coils: Vec<(usize, FlowCoefficient)>,
    is_closed: bool,
}

struct HeaterAtWork {
    id: PartId,
    heater: ElectricHeater,
    /// The room that it stands in, by its place in the list of the plant.
    room: usize,
}

struct ActuatorAtWork {
    point: PointId,
    moves: Vec<Moves>,
}

/// What an actuator moves, by its place in the lists of the plant.
enum Moves {
    InAir(BranchId),
    Wheel(usize),
    Valve(usize),
    Heater(usize),
}

/// What a sensor feels, by its place in the lists of the plant.
enum Feels {
    AirTemperature(usize),
    WaterTemperature(WaterAt),
    AirFlow(BranchId),
    PressureDrop(BranchId),
    RoomTemperature(usize),
    HeaterPower(usize),
    /// Water that no heat source is joined with.
    Nothing,
}

/// Where water got its temperature.
#[derive(Clone, Copy)]
enum WaterAt {
    Source(usize),
    Coil(usize),
}

/// A part of a piece of equipment with what it became.
struct PartInPlace<'a> {
    id: PartId,
    part: &'a super::description::Part,
    built: Built,
    /// The place in the building's list of the room that it stands in.
    room: Option<usize>,
}

/// Every part that cannot exist, although each of its sizes is in range.
pub fn impossible_parts(building: &Building) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (index, equipment) in building.equipment().iter().enumerate() {
        for part in &building.type_of(equipment).body {
            if let Err(message) = build(part, equipment, START_TEMPERATURE) {
                problems.push(Problem::new(
                    EQUIPMENT,
                    format!("equipment[{index}].sizes"),
                    format!("the part \"{}\" is impossible: {message}", part.id),
                ));
            }
        }
    }
    problems
}

/// What the air passes inside the equipment of `building`, without any ducts.
/// Everything stands still, and dampers are open.
pub fn air_parts(building: &Building) -> AirNetwork {
    network_of(&parts_in(building))
}

fn parts_in(building: &Building) -> Vec<PartInPlace<'_>> {
    let mut parts = Vec::new();
    for equipment in building.equipment() {
        for part in &building.type_of(equipment).body {
            parts.push(PartInPlace {
                id: PartId {
                    equipment: equipment.id.clone(),
                    part: part.id.clone(),
                },
                part,
                built: build(part, equipment, START_TEMPERATURE).expect("the building is checked"),
                room: room_of(building, equipment),
            });
        }
    }
    parts
}

fn room_of(building: &Building, equipment: &Equipment) -> Option<usize> {
    let room = equipment.room.as_ref()?;
    building.rooms().iter().position(|it| it.id == *room)
}

fn network_of(parts: &[PartInPlace]) -> AirNetwork {
    let mut branches = Vec::new();
    for PartInPlace {
        id, part, built, ..
    } in parts
    {
        for (path, air) in &built.air {
            let (path_id, path) = part
                .paths
                .get_key_value(*path)
                .expect("the type is checked");
            branches.push(Branch {
                id: branch_id(id, path_id),
                from: end(&id.equipment, &path.from),
                to: end(&id.equipment, &path.to),
                part: air.clone(),
            });
        }
    }
    AirNetwork::new(branches)
}

fn branch_id(id: &PartId, path: &Id) -> BranchId {
    BranchId::Inside {
        equipment: id.equipment.clone(),
        part: id.part.clone(),
        path: path.clone(),
    }
}

fn end(equipment: &Id, place: &Id) -> End {
    End {
        id: equipment.clone(),
        port: place.clone(),
    }
}

impl Plant {
    /// Puts the building together, and adds the points of its equipment.
    ///
    /// Everything stands still. A room starts at the temperature it is heated to,
    /// and `outdoor` is the temperature outdoors, in °C.
    pub fn new(building: &Building, outdoor: f64, points: &mut Points) -> Self {
        Self::put_together(building, None, outdoor, points)
    }

    /// Puts the building together again after a change, as [`Self::new`] does.
    ///
    /// Everything that was there keeps its temperatures and flows, also when it has
    /// another size now. It is found by its id. What is new starts as in a new
    /// building. Speeds and positions follow from the points in every step.
    pub fn rebuilt(&self, building: &Building, outdoor: f64, points: &mut Points) -> Self {
        Self::put_together(building, Some(self), outdoor, points)
    }

    fn put_together(
        building: &Building,
        before: Option<&Self>,
        outdoor: f64,
        points: &mut Points,
    ) -> Self {
        let parts = parts_in(building);
        let mut air = network_of(&parts);
        air.connect(building);
        if let Some(before) = before {
            air.continue_from(&before.air);
        }

        let mut lists = Lists::default();
        let mut moved = Vec::new();
        for PartInPlace {
            id,
            part,
            built,
            room,
        } in parts
        {
            let moves = lists.add(&id, part.part_type, built, room);
            moved.push((id, moves));
        }
        if let Some(before) = before {
            lists.continue_from(before);
        }
        let circuits = lists.circuits(building);
        let Lists {
            wheels,
            coils,
            valves,
            heaters,
            ..
        } = lists;

        let is_space = |place: &End| {
            place.id.as_str() == OUTDOOR || building.rooms().iter().any(|it| it.id == place.id)
        };
        let passes = |id: &BranchId| match moved.iter().find_map(|(part, moves)| {
            let BranchId::Inside {
                equipment,
                part: id,
                ..
            } = id
            else {
                return None;
            };
            (part.equipment == *equipment && part.part == *id).then_some(moves)
        }) {
            Some(InBody::Wheel(wheel)) => match id {
                BranchId::Inside { path, .. } if path.as_str() == "extract" => {
                    Passes::WheelExtract(*wheel)
                }
                _ => Passes::WheelSupply(*wheel),
            },
            Some(InBody::Coil(coil)) => Passes::Coil(*coil),
            Some(InBody::Fan) => Passes::Fan,
            Some(InBody::Damper | InBody::Valve(_) | InBody::Heater(_) | InBody::Other) | None => {
                Passes::Nothing
            }
        };
        let mut air_heat = AirHeat::new(&air, START_TEMPERATURE, is_space, passes);

        let air_of = |id: &str| {
            air_heat.find(&End {
                id: Id::try_from(id.to_owned()).expect("a valid id"),
                port: Id::try_from("air".to_owned()).expect("a valid id"),
            })
        };
        let outdoors = air_of(OUTDOOR);
        let rooms = building.rooms().iter().map(|room| {
            let air = air_of(room.id.as_str());
            let mut old = before.iter().flat_map(|it| &it.rooms);
            let old = old.find(|it| it.id == room.id);
            RoomAtWork {
                id: room.id.clone(),
                room: old.map_or_else(
                    || Room::new(building, room, start_temperature(room)),
                    |it| it.room.clone(),
                ),
                air,
            }
        });
        let rooms: Vec<_> = rooms.collect();
        for RoomAtWork { room, air, .. } in &rooms {
            if let Some(air) = air {
                air_heat.set_temperature(*air, room.air_temperature());
            }
        }
        if let Some(outdoors) = outdoors {
            air_heat.set_temperature(outdoors, outdoor);
        }
        air_heat.settle_ducts();
        if let Some(before) = before {
            air_heat.continue_from(&before.air_heat);
        }

        let mut plant = Self {
            air,
            air_heat,
            outdoors,
            rooms,
            wheels,
            coils,
            valves,
            circuits: circuits.0,
            heaters,
            actuators: Vec::new(),
            sensors: Vec::new(),
        };
        plant.add_points(building, &moved, &circuits.1, points);
        plant
    }

    fn add_points(
        &mut self,
        building: &Building,
        moved: &[(PartId, InBody)],
        water: &[(End, WaterAt)],
        points: &mut Points,
    ) {
        for equipment in building.equipment() {
            let equipment_type = building.type_of(equipment);
            let point = |id: &Id| PointId::new(equipment.id.clone(), id.clone());
            let feels = |sensor: &Sensor| self.feels(building, equipment, sensor, water);
            points::add(
                equipment,
                equipment_type,
                |sensor| self.felt(&feels(sensor)).unwrap_or(START_TEMPERATURE),
                points,
            );
            let sensors = equipment_type.sensors.iter();
            let sensors: Vec<_> = sensors.map(|it| (point(&it.id), feels(it))).collect();
            self.sensors.extend(sensors);
            for actuator in &equipment_type.actuators {
                let moves = actuator.moves.iter().map(|part| {
                    let id = PartId {
                        equipment: equipment.id.clone(),
                        part: part.clone(),
                    };
                    let (_, moves) = moved.iter().find(|(it, _)| *it == id).expect("checked");
                    match moves {
                        InBody::Wheel(wheel) => Moves::Wheel(*wheel),
                        InBody::Valve(valve) => Moves::Valve(*valve),
                        InBody::Heater(heater) => Moves::Heater(*heater),
                        InBody::Fan | InBody::Damper => {
                            let path = Id::try_from("air".to_owned()).expect("a valid id");
                            Moves::InAir(branch_id(&id, &path))
                        }
                        InBody::Coil(_) | InBody::Other => unreachable!("the type is checked"),
                    }
                });
                self.actuators.push(ActuatorAtWork {
                    point: point(&actuator.id),
                    moves: moves.collect(),
                });
            }
        }
    }

    fn feels(
        &self,
        building: &Building,
        equipment: &Equipment,
        sensor: &Sensor,
        water: &[(End, WaterAt)],
    ) -> Feels {
        let id = |part: &Id| PartId {
            equipment: equipment.id.clone(),
            part: part.clone(),
        };
        let branch = |part: &Id, path: &Id| branch_id(&id(part), path);
        match &sensor.measures {
            Measures::Temperature { place } => {
                let place = end(&equipment.id, place);
                if let Some(junction) = self.air_heat.find(&place) {
                    return Feels::AirTemperature(junction);
                }
                let water = water.iter().find(|(it, _)| *it == place);
                water.map_or(Feels::Nothing, |(_, at)| Feels::WaterTemperature(*at))
            }
            Measures::AirFlow { part, path } => Feels::AirFlow(branch(part, path)),
            Measures::PressureDrop { part, path } => Feels::PressureDrop(branch(part, path)),
            Measures::RoomTemperature => {
                Feels::RoomTemperature(room_of(building, equipment).expect("checked"))
            }
            Measures::Power { part } => {
                let id = id(part);
                let heater = self.heaters.iter().position(|it| it.id == id);
                Feels::HeaterPower(heater.expect("checked"))
            }
        }
    }

    /// The true value now, in the unit of the sensor.
    fn felt(&self, feels: &Feels) -> Option<f64> {
        match feels {
            Feels::AirTemperature(junction) => Some(self.air_heat.temperature(*junction)),
            Feels::WaterTemperature(at) => Some(self.water_temperature(*at)),
            Feels::AirFlow(branch) => self.air.flow(branch).map(|it| it / LITRE_PER_SECOND),
            Feels::PressureDrop(branch) => self.air.pressure_drop(branch),
            Feels::RoomTemperature(room) => Some(self.rooms[*room].room.air_temperature()),
            Feels::HeaterPower(heater) => Some(self.heaters[*heater].heater.power() / 1000.0),
            Feels::Nothing => None,
        }
    }

    fn water_temperature(&self, at: WaterAt) -> f64 {
        match at {
            WaterAt::Source(circuit) => self.circuits[circuit].source.supply_temperature,
            WaterAt::Coil(coil) => self.coils[coil].water_out.temperature,
        }
    }

    /// Moves everything one step, from where the actuators are. Then it sets what
    /// the sensors feel. `outdoor` is the temperature outdoors, in °C.
    pub fn step(&mut self, outdoor: f64, points: &mut Points) {
        self.follow_actuators(points);
        let outcome = self.air.step();
        debug_assert!(outcome.is_solved(), "{outcome:?}");
        self.send_water();
        if let Some(outdoors) = self.outdoors {
            self.air_heat.set_temperature(outdoors, outdoor);
        }
        self.air_heat
            .step(&mut self.air, &mut self.wheels, &mut self.coils);
        for circuit in &mut self.circuits {
            if let Some((last, _)) = circuit.coils.last() {
                circuit.source.take_back(self.coils[*last].water_out);
            }
        }
        for (index, RoomAtWork { room, air, .. }) in self.rooms.iter_mut().enumerate() {
            let heaters = self.heaters.iter().filter(|it| it.room == index);
            let supply = air.map(|it| self.air_heat.arrived(it));
            room.step(&Inputs {
                outdoor: Outdoor {
                    temperature: outdoor,
                },
                supply: supply.unwrap_or_default(),
                gains: Gains {
                    heaters: heaters.map(|it| it.heater.power()).sum(),
                    ..Gains::default()
                },
            });
            if let Some(air) = air {
                self.air_heat.set_temperature(*air, room.air_temperature());
            }
        }
        for (point, feels) in &self.sensors {
            if let Some(value) = self.felt(feels) {
                points.set_true(point, Value::Number(value));
            }
        }
    }

    fn follow_actuators(&mut self, points: &Points) {
        for ActuatorAtWork { point, moves } in &self.actuators {
            let share = match points.values(point).and_then(|it| it.true_value) {
                Some(Value::Number(percent)) => percent / 100.0,
                Some(Value::Switch(is_open)) => f64::from(u8::from(is_open)),
                None => unreachable!("the plant has added the point"),
            };
            for moves in moves {
                match moves {
                    Moves::Wheel(wheel) => self.wheels[*wheel].speed = share,
                    Moves::Valve(valve) => self.valves[*valve].opening = share,
                    Moves::Heater(heater) => self.heaters[*heater].heater.set_level(share),
                    Moves::InAir(branch) => match self.air.part_mut(branch) {
                        Some(Part::Fan(fan)) => fan.set_speed(share),
                        Some(Part::Damper(damper)) => damper.set_position(share),
                        other => unreachable!("{other:?} cannot move"),
                    },
                }
            }
        }
    }

    /// Finds how much water flows in each circuit, and what enters each coil. A
    /// coil behind another gets the water that left that one in the step before.
    fn send_water(&mut self) {
        for circuit in &mut self.circuits {
            let valves = circuit.valves.iter().map(|it| &self.valves[*it]);
            let valves = valves.map(|it| it.valve.at(it.opening));
            let coils = circuit.coils.iter().map(|(_, path)| *path);
            let path = valves.chain(coils).reduce(FlowCoefficient::then);
            // Without a coil the water would only go round.
            let has_use = circuit.is_closed && !circuit.coils.is_empty();
            let Some(path) = path.filter(|_| has_use) else {
                continue;
            };
            let mut water = circuit.source.send(path);
            for (coil, _) in &circuit.coils {
                let coil = &mut self.coils[*coil];
                coil.water_in = water;
                water.temperature = coil.water_out.temperature;
            }
        }
    }

    /// One report for each part that holds or moves heat, and one for the air that
    /// enters and leaves the building.
    pub fn heat_reports(&self) -> Vec<HeatReport> {
        let mut reports: Vec<_> = self.rooms.iter().map(|it| it.room.heat_report()).collect();
        let wheels = self.wheels.iter();
        reports.extend(wheels.map(|it| it.wheel.heat_report(it.id.to_string())));
        let coils = self.coils.iter();
        reports.extend(coils.map(|it| it.coil.heat_report(it.id.to_string())));
        let circuits = self.circuits.iter();
        reports.extend(circuits.map(|it| it.source.heat_report(it.id.to_string())));
        let heaters = self.heaters.iter();
        reports.extend(heaters.map(|it| it.heater.heat_report(it.id.to_string())));
        for (branch, _) in self.air.flows() {
            if let (
                Part::Fan(fan),
                BranchId::Inside {
                    equipment, part, ..
                },
            ) = (&branch.part, &branch.id)
            {
                reports.push(fan.heat_report(format!("{equipment}/{part}")));
            }
        }
        if let Some(outdoors) = self.outdoors {
            let taken_in = self.air_heat.left(outdoors).heat();
            let sent_out = self.air_heat.arrived(outdoors).heat();
            let report = HeatReport::new(format!("{OUTDOOR}/air"), 0.0)
                .heat_in(Side::Outside, taken_in)
                .heat_out(Side::Part, taken_in)
                .heat_in(Side::Part, sent_out)
                .heat_out(Side::Outside, sent_out);
            reports.push(report);
        }
        reports
    }
}

fn start_temperature(room: &model::Room) -> f64 {
    match room.settings.get(HEAT_TO).map(|it| it.value) {
        Some(Value::Number(temperature)) => temperature,
        _ => START_TEMPERATURE,
    }
}

/// What became of a part of a body, by its place in the lists of the plant.
enum InBody {
    Fan,
    Damper,
    Wheel(usize),
    Coil(usize),
    Valve(usize),
    Heater(usize),
    Other,
}

#[derive(Default)]
struct Lists {
    wheels: Vec<WheelAtWork>,
    coils: Vec<CoilAtWork>,
    /// How easily water passes each coil.
    coil_paths: Vec<FlowCoefficient>,
    valves: Vec<ValveAtWork>,
    sources: Vec<(PartId, HeatSource)>,
    heaters: Vec<HeaterAtWork>,
}

impl Lists {
    fn add(
        &mut self,
        id: &PartId,
        part_type: PartType,
        built: Built,
        room: Option<usize>,
    ) -> InBody {
        let id = id.clone();
        match built.works {
            Works::OnlyAir => match part_type {
                PartType::Fan => InBody::Fan,
                PartType::Damper => InBody::Damper,
                _ => InBody::Other,
            },
            Works::Wheel(wheel) => {
                self.wheels.push(WheelAtWork {
                    id,
                    wheel,
                    speed: 0.0,
                });
                InBody::Wheel(self.wheels.len() - 1)
            }
            Works::Coil(coil, path) => {
                let still = Water {
                    flow: 0.0,
                    temperature: START_TEMPERATURE,
                };
                self.coils.push(CoilAtWork {
                    id,
                    coil,
                    water_in: still,
                    water_out: still,
                });
                self.coil_paths.push(path);
                InBody::Coil(self.coils.len() - 1)
            }
            Works::Valve(valve) => {
                self.valves.push(ValveAtWork {
                    id,
                    valve,
                    opening: 0.0,
                });
                InBody::Valve(self.valves.len() - 1)
            }
            Works::HeatSource(source) => {
                self.sources.push((id, source));
                InBody::Other
            }
            Works::Heater(heater) => {
                let room = room.expect("the building is checked");
                self.heaters.push(HeaterAtWork { id, heater, room });
                InBody::Heater(self.heaters.len() - 1)
            }
        }
    }

    /// Gives each part the temperatures that it had in `before`.
    fn continue_from(&mut self, before: &Plant) {
        for it in &mut self.wheels {
            if let Some(old) = before.wheels.iter().find(|old| old.id == it.id) {
                it.wheel.replace(&old.wheel);
            }
        }
        for it in &mut self.coils {
            if let Some(old) = before.coils.iter().find(|old| old.id == it.id) {
                it.coil.replace(&old.coil);
                it.water_out = old.water_out;
                // The circuit may be open now. If not, it sends its water in the
                // next step.
                it.water_in.temperature = old.water_in.temperature;
            }
        }
    }

    /// The circuits, and what water is in each place that they pass.
    fn circuits(&self, building: &Building) -> (Vec<CircuitAtWork>, Vec<(End, WaterAt)>) {
        let mut places = Vec::new();
        let mut circuits = Vec::new();
        for (index, circuit) in water::circuits(building).into_iter().enumerate() {
            let circuit = circuit.expect("the building is checked");
            let mut sources = self.sources.iter();
            let source = sources.find(|(id, _)| *id == circuit.source);
            let (_, source) = source.expect("every heat source is in the list");
            let mut water = WaterAt::Source(index);
            let mut valves = Vec::new();
            let mut coils = Vec::new();
            places.push((circuit.start, water));
            for passed in circuit.passes {
                if let Some(id) = &passed.part {
                    if let Some(valve) = self.valves.iter().position(|it| it.id == *id) {
                        valves.push(valve);
                    }
                    if let Some(coil) = self.coils.iter().position(|it| it.id == *id) {
                        coils.push((coil, self.coil_paths[coil]));
                        water = WaterAt::Coil(coil);
                    }
                }
                places.push((passed.reaches, water));
            }
            circuits.push(CircuitAtWork {
                id: circuit.source,
                source: *source,
                valves,
                coils,
                is_closed: circuit.is_closed,
            });
        }
        // Coils that no heat source is joined with still have water in them.
        for equipment in building.equipment() {
            for part in &building.type_of(equipment).body {
                let mut coils = self.coils.iter();
                let coil =
                    coils.position(|it| it.id.equipment == equipment.id && it.id.part == part.id);
                if let (Some(coil), Some(path)) = (coil, part.paths.get("water")) {
                    places.push((end(&equipment.id, &path.from), WaterAt::Coil(coil)));
                    places.push((end(&equipment.id, &path.to), WaterAt::Coil(coil)));
                }
            }
        }
        (circuits, places)
    }
}
