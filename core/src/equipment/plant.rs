//! All equipment of a building at work, joined with the rooms, the outdoors, the
//! water, the refrigerant and the electricity.
//!
//! Nothing here knows a type of equipment. It knows only the parts that the types
//! are made of.

use super::air::{AirHeat, CoilAtWork, Passes, WheelAtWork};
use super::custom::{CustomAtWork, KILOWATT_HOUR, PartValues, Reaching};
use super::description::{EquipmentType, IN_ROOM, Measures, PhaseName, Sensor, WATT};
use super::electricity::{Consumer, Electricity};
use super::parts::{Built, PartId, PartType, UP, Works, build};
use super::points;
use super::refrigeration::{ColdCoil, ExchangerAtWork, Impossible, Refrigeration, Space};
use crate::clock::STEP;
use crate::model::connection::{End, Medium};
use crate::model::equipment::Equipment;
use crate::model::file::EQUIPMENT;
use crate::model::moment::{Owner, Restoring, SavedMoment};
use crate::model::occupancy::{InRoom, Occupancy};
use crate::model::room as model;
use crate::model::values::Value;
use crate::model::{Building, Id, Location, OUTDOOR, Problem};
use crate::physics::air_content::{Content, GivenOff, RoomAir};
use crate::physics::air_network::{AirNetwork, LITRE_PER_SECOND, Part};
use crate::physics::balance::{HeatReport, Side};
use crate::physics::borehole::Boreholes;
use crate::physics::chilled_beam::{Around, ChilledBeam};
use crate::physics::custom::Stream;
use crate::physics::display_case::{Aisle, Case, Cooled, Exchange};
use crate::physics::domain::Domain;
use crate::physics::electric_network;
use crate::physics::entrance::{Entrance, Sides};
use crate::physics::goods::{Goods, GoodsLimits, GoodsSize};
use crate::physics::heat_source::SupplyCurve;
use crate::physics::heater::ElectricHeater;
use crate::physics::media::{AIR_HEAT_CAPACITY, Water};
use crate::physics::network::{Branch, BranchId, Passing};
use crate::physics::plate_exchanger::PlateExchanger;
use crate::physics::powered::PoweredBy;
use crate::physics::radiator::{HeatToRoom, Radiator};
use crate::physics::refrigerant;
use crate::physics::room::{Doorway, Gains, Inputs, Outdoor, Passage, Room};
use crate::physics::sun::Sunshine;
use crate::physics::tank::{LayeredTank, Tank, Through};
use crate::physics::tap::Taps;
use crate::physics::water_network::{self, Surroundings, WaterNetwork};
use crate::physics::weather::Weather;
use crate::points::{PointId, Points};
use chrono::NaiveDateTime;

/// The temperature of everything at first, in °C, where the building does not say
/// another.
const START_TEMPERATURE: f64 = 20.0;

/// The settings of a room that it starts at: the first one that it has.
const STARTS_AT: [&str; 2] = ["heat-to", "cool-to"];

/// The name of the state of a room in a saved moment, besides that of its air in the ducts.
const ROOM: &str = "room";
/// The same for the moisture and CO₂ in it.
const ROOM_CONTENT: &str = "room content";
/// The same for the goods in it.
const GOODS: &str = "goods";
/// The same for the water on its surfaces, in kg. A room without any does not have it.
const SETTLED: &str = "water on surfaces";
/// The same for the water on a heat recovery wheel, in kg, and all that has run off a coil.
const ON_WHEEL: &str = "water on";
const OFF_COIL: &str = "water off";

/// Everything in a building that the physics moves.
pub struct Plant {
    air: AirNetwork,
    air_heat: AirHeat,
    water: WaterNetwork,
    refrigeration: Refrigeration,
    /// The number of the outdoors in `air_heat`. `None` when no duct ends there.
    outdoors: Option<usize>,
    /// Where the sun is seen from. Without it, there is no sun.
    location: Option<Location>,
    rooms: Vec<RoomAtWork>,
    /// The ways for heat from one room to the next.
    passages: Vec<Passage>,
    /// The ways for air from one room to the next.
    doorways: Vec<Doorway>,
    wheels: Vec<WheelAtWork>,
    coils: Vec<CoilAtWork>,
    plate_exchangers: Vec<PlateExchangerAtWork>,
    /// Heat sources that follow the weather.
    district_heating: Vec<(BranchId, SupplyCurve)>,
    radiators: Vec<RadiatorAtWork>,
    beams: Vec<BeamAtWork>,
    heaters: Vec<HeaterAtWork>,
    tanks: Vec<TankAtWork>,
    layered_tanks: Vec<LayeredTankAtWork>,
    boreholes: Vec<BoreholesAtWork>,
    taps: Vec<TapsAtWork>,
    /// Display cases, with the goods in them.
    cases: Vec<CaseAtWork>,
    /// The doors to the outdoors.
    entrances: Vec<EntranceAtWork>,
    /// Parts whose physics a program calculates.
    custom: Vec<CustomAtWork>,
    lamps: Vec<LampsAtWork>,
    /// `None` in a building without an electricity supply, where everything has power.
    electricity: Option<Electricity>,
    /// What uses the electricity of each consumer of the network, by its place in the list
    /// there.
    uses: Vec<Vec<Uses>>,
    /// Pipes and pumps in a room, with the place of the room in the list above.
    warm_water: Vec<(BranchId, usize)>,
    actuators: Vec<ActuatorAtWork>,
    sensors: Vec<(PointId, Feels)>,
    /// In the last step.
    weather: Weather,
    exchange: OutdoorExchange,
    /// All water that had run off cold coils before, in kg.
    drained_before: f64,
}

/// The air and the water that the building exchanged with what is outside it in the last step, all
/// in kg/s. The water in its air does not count as air.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OutdoorExchange {
    /// Through ducts, also those of a cooler on the roof, and through the doors of entrances.
    pub air_in: f64,
    pub air_out: f64,
    /// What that air carried.
    pub water_in: f64,
    pub water_out: f64,
    /// From people, cooking and washing.
    pub water_given_off: f64,
    /// From cold coils and wheels, as dew or melted frost.
    pub water_drained: f64,
}

struct RoomAtWork {
    id: Id,
    room: Room,
    /// The moisture and CO₂ in it.
    content: RoomAir,
    goods: Option<Goods>,
    occupancy: Occupancy,
    /// The point that says how many people work here.
    people: PointId,
    /// Its number in the air. `None` when no duct ends there.
    air: Option<usize>,
    /// In the last step.
    people_there: f64,
    heat_from_sun: f64,
}

impl RoomAtWork {
    /// How many people work here. They are not always there.
    fn people_working(&self, points: &Points) -> f64 {
        match points.values(&self.people).and_then(|it| it.true_value) {
            Some(Value::Number(people)) => people,
            _ => unreachable!("every room has the point"),
        }
    }
}

/// What is true in a room now. The network sees only what sensors measure.
#[derive(Clone, Copy, Debug)]
pub struct RoomState<'a> {
    pub id: &'a Id,
    /// Of the air, in °C.
    pub temperature: f64,
    /// ppm
    pub co2: f64,
    /// Relative, in %.
    pub humidity: f64,
    /// How many people are there.
    pub people: f64,
    /// The heat that the sun sends in through the windows, in W.
    pub heat_from_sun: f64,
    /// The air that enters through ducts, in l/s. As much leaves.
    pub air_flow: f64,
    /// The goods that lie in it, in °C. `None` without any.
    pub goods: Option<f64>,
    /// The water in its air and on its surfaces, in kg.
    pub water: f64,
    /// For its surfaces, and the heat through its walls.
    pub room: &'a Room,
}

/// An evaporator that cools air, as it is now.
#[derive(Clone, Copy, Debug)]
pub struct CoilState<'a> {
    pub id: &'a PartId,
    /// The frost on it, in kg.
    pub frost: f64,
    /// The share of the room between its fins that the frost takes, from 0 to 1.
    pub filled: f64,
    /// All water that has run off it so far, in kg.
    pub drained: f64,
    /// The water that runs off it now, in kg/s.
    pub draining: f64,
    /// The share of the way between its fins that is open, where it is narrowest.
    pub open: f64,
}

/// A chilled beam, as it is now.
#[derive(Clone, Copy, Debug)]
pub struct BeamState<'a> {
    pub id: &'a PartId,
    /// Of its surface where that is coldest, in °C.
    pub surface: f64,
    /// The heat that it takes from its room, in W.
    pub heat_from_room: f64,
    /// All water from the air that has settled on it so far, in kg.
    pub condensed: f64,
}

/// A display case, as it is now.
#[derive(Clone, Copy, Debug)]
pub struct CaseState<'a> {
    pub id: &'a PartId,
    /// Of its air, in °C.
    pub air: f64,
    /// Of its goods where they are warmest, in °C.
    pub goods: f64,
    pub limits: GoodsLimits,
    /// How many of its doors are open.
    pub doors_open: usize,
    /// How far down its night blind is, from 0 to 1.
    pub blind: f64,
    /// On the inside of its doors, in kg/m². `None` without doors.
    pub mist: Option<f64>,
    /// The water in its air and on its surfaces, in kg.
    pub water: f64,
    /// What it took from its room in the last step.
    pub taken: Exchange,
}

/// A door between two rooms, as it was in the last step.
#[derive(Clone, Copy, Debug)]
pub struct DoorState<'a> {
    /// The room that has the door, and the one that it leads to.
    pub rooms: [&'a Id; 2],
    pub is_open: bool,
    /// The air that passed in each direction, in kg/s.
    pub air_flow: f64,
    /// The water that it brought into the first room, less what it took away, in kg/s.
    pub water: f64,
}

/// An opening between two rooms of one hall, as it was in the last step.
#[derive(Clone, Copy, Debug)]
pub struct OpeningState<'a> {
    /// The room that says it, and the other one.
    pub rooms: [&'a Id; 2],
    /// The air that passed in each direction at once, in kg/s.
    pub air_flow: f64,
    /// The air that passed from the first room to the second besides that, in kg/s. Below zero, it
    /// went the other way.
    pub through: f64,
}

/// The doors of an entrance, as they were in the last step.
#[derive(Clone, Copy, Debug)]
pub struct EntranceState<'a> {
    pub id: &'a PartId,
    pub is_open: bool,
    /// How many people have passed so far.
    pub passed: f64,
    /// The outdoor air that came in, in kg/s. As much left.
    pub air_flow: f64,
    /// The heat that it brought into the room, in W. In winter it is below zero.
    pub heat: f64,
    /// The water that it brought, less what left, in kg/s.
    pub water: f64,
}

struct EntranceAtWork {
    id: PartId,
    entrance: Entrance,
    /// Its room, by its place in the list of the plant.
    room: usize,
    /// That room and all that are open to it, straight or through others. The people there use
    /// the doors.
    hall: Vec<usize>,
    /// How much of those people use this one, when the hall has several.
    share: f64,
    curtain: Option<CurtainAtWork>,
    /// In the last step, in W and kg/s.
    heat: f64,
    water: f64,
}

/// The air curtain before the doors of an entrance.
#[derive(Clone)]
struct CurtainAtWork {
    /// Its nozzle in the air network.
    air: BranchId,
    /// kg/s.
    air_flow: f64,
    /// The share of the air that it holds back with that flow.
    holds_back: f64,
}

struct PlateExchangerAtWork {
    id: PartId,
    primary: BranchId,
    secondary: BranchId,
    exchanger: PlateExchanger,
}

struct RadiatorAtWork {
    id: PartId,
    radiator: Radiator,
    /// Its water in the water network.
    water: BranchId,
    /// The room that it stands in, by its place in the list of the plant.
    room: usize,
}

struct BeamAtWork {
    id: PartId,
    beam: ChilledBeam,
    /// Its water in the water network, and its supply air in the air network.
    water: BranchId,
    air: BranchId,
    /// The room that it hangs in, by its place in the list of the plant.
    room: usize,
}

struct HeaterAtWork {
    id: PartId,
    heater: ElectricHeater,
    /// The room that it stands in, by its place in the list of the plant.
    room: usize,
}

struct TankAtWork {
    id: PartId,
    tank: Tank,
    /// Its ways in the water network.
    water: Vec<BranchId>,
    /// The room that it loses heat to, by its place in the list of the plant.
    room: Option<usize>,
}

struct LayeredTankAtWork {
    id: PartId,
    tank: LayeredTank,
    /// Its ways in the water network, each with whether it goes up.
    water: Vec<(BranchId, bool)>,
    /// The room that it loses heat to, by its place in the list of the plant.
    room: Option<usize>,
}

struct BoreholesAtWork {
    id: PartId,
    boreholes: Boreholes,
    /// Their way in the water network.
    water: BranchId,
}

struct TapsAtWork {
    id: PartId,
    taps: Taps,
    /// Cold, and hot if they have that, in the water network.
    water: Vec<BranchId>,
}

struct CaseAtWork {
    id: PartId,
    case: Case,
    /// Its air curtain in the air network, and the flow that it is built for, in kg/s.
    air: BranchId,
    air_flow: f64,
    /// The room in front of it, by its place in the list of the plant.
    room: usize,
}

impl CaseAtWork {
    /// The place inside it, where the air comes from the curtain.
    fn inside(&self, air: &AirNetwork) -> End {
        let ends = air.ends(&self.air);
        ends.expect("the air knows every case").1
    }
}

/// The lighting or the sockets of a room, or the share of them that one piece of equipment
/// has.
struct LampsAtWork {
    kind: Lamps,
    /// The room, by its place in the list of the plant.
    room: usize,
    powered_by: PoweredBy,
    /// In the last step, in W.
    power: f64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Lamps {
    Lighting,
    Sockets,
}

/// A part that uses electricity, by its place in the lists of the plant.
enum Uses {
    Fan(BranchId),
    Pump(BranchId),
    Compressor(BranchId),
    Heater(usize),
    DefrostHeater(PartId),
    Custom(usize),
    Lamps(usize),
    /// The lighting and the door frames of a display case.
    Case(usize),
}

struct ActuatorAtWork {
    point: PointId,
    moves: Vec<Moves>,
}

/// What an actuator moves, by its place in the lists of the plant.
enum Moves {
    InAir(BranchId),
    InWater(BranchId),
    InRefrigerant(BranchId),
    Wheel(usize),
    Heater(usize),
    DefrostHeater(PartId),
    Taps(usize),
    CaseDoors(usize),
    CaseLighting(usize),
    NightBlind(usize),
    Entrance(usize),
}

/// What a sensor feels, by its place in the lists of the plant.
enum Feels {
    AirTemperature(usize),
    WaterTemperature(usize),
    AirFlow(BranchId),
    WaterFlow(BranchId),
    WaterPressure(End),
    PressureDrop(BranchId),
    AirPressure(End),
    RoomTemperature(usize),
    RoomCo2(usize),
    RoomHumidity(usize),
    /// Of the chilled beams in a room.
    ChilledSurface(usize),
    FanPower(BranchId),
    /// A power in W, where the others are in kW.
    InWatts(Box<Feels>),
    GoodsTemperature(usize),
    /// By its place in the list of the display cases, as the next one.
    CaseGoodsTemperature(usize),
    CaseDoors(usize),
    RoomDoors(usize),
    /// By its place in the list of the entrances.
    EntranceDoors(usize),
    HeaterPower(usize),
    RefrigerantTemperature(End),
    RefrigerantPressure(End),
    CompressorPower(BranchId),
    CustomPower(usize),
    MeteredPower(PartId),
    Voltage(End, PhaseName),
    Current(PartId, PhaseName),
    /// With the number at which the meter starts again.
    Energy(PartId, f64),
    /// By its place in the list of the radiators.
    SurfaceTemperature(usize),
    /// By its place in the list of the chilled beams, as the next one.
    BeamTemperature(usize),
    HeatFromRoom(usize),
    /// Of an evaporator or a condenser in air.
    CoilTemperature(BranchId),
    HeatToRoom(usize),
    /// By its place in the list of the tanks with layers, and the share of the height.
    TankTemperature(usize, f64),
    /// By its place in the list of the fields of boreholes.
    RockTemperature(usize),
    OutdoorTemperature,
    OutdoorHumidity,
    WindSpeed,
    Sun,
    /// The same all the time: a setting, or what there is in equipment that is not connected.
    Always(f64),
}

/// What a sensor feels inside equipment that is not connected. `None` when it measures
/// something outside the equipment, which is there all the same.
fn nothing_of(sensor: &Sensor, equipment_type: &EquipmentType) -> Option<f64> {
    match &sensor.measures {
        Measures::Power { part } if is_meter(equipment_type, part) => None,
        Measures::Temperature { .. }
        | Measures::SurfaceTemperature { .. }
        | Measures::CaseGoodsTemperature { .. }
        | Measures::TankTemperature { .. }
        | Measures::RockTemperature { .. } => Some(START_TEMPERATURE),
        Measures::RefrigerantPressure { .. }
        | Measures::AirFlow { .. }
        | Measures::WaterFlow { .. }
        | Measures::WaterPressure { .. }
        | Measures::PressureDrop { .. }
        | Measures::AirPressure { .. }
        | Measures::HeatToRoom { .. }
        | Measures::CaseDoors { .. }
        | Measures::EntranceDoors { .. }
        | Measures::Power { .. } => Some(0.0),
        Measures::RoomTemperature
        | Measures::RoomCo2
        | Measures::RoomHumidity
        | Measures::ChilledSurfaceTemperature
        | Measures::GoodsTemperature
        | Measures::RoomDoors
        | Measures::OutdoorTemperature
        | Measures::OutdoorHumidity
        | Measures::WindSpeed
        | Measures::Sun
        | Measures::Setting { .. }
        | Measures::Voltage { .. }
        | Measures::Current { .. }
        | Measures::Energy { .. } => None,
    }
}

fn is_meter(equipment_type: &EquipmentType, part: &Id) -> bool {
    let mut body = equipment_type.body.iter();
    body.any(|it| it.id == *part && it.part_type == PartType::ElectricityMeter)
}

/// A part of a piece of equipment with what it became.
struct PartInPlace<'a> {
    id: PartId,
    part: &'a super::description::Part,
    built: Built,
    /// The place in the building's list of the room that it stands in.
    room: Option<usize>,
    /// The id of that room, for air that comes from there without a duct.
    room_id: Option<Id>,
}

/// Every part that cannot exist, although each of its sizes is in range.
pub fn impossible_parts(building: &Building) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut parts = Vec::new();
    let problem = |index: usize, part: &Id, message: String| {
        Problem::new(
            EQUIPMENT,
            format!("equipment[{index}].sizes"),
            format!("the part \"{part}\" is impossible: {message}"),
        )
    };
    for (index, equipment) in building.equipment().iter().enumerate() {
        for part in &building.type_of(equipment).body {
            match build(part, equipment, START_TEMPERATURE) {
                Ok(built) => parts.push(part_in_place(building, equipment, part, built)),
                Err(message) => problems.push(problem(index, &part.id, message)),
            }
        }
    }
    let joined = building.at_work();
    parts.retain(|it| joined.equipment().iter().any(|at| at.id == it.id.equipment));
    if problems.is_empty()
        && let Err(problem) = Electricity::of(building, |it| room_of(building, it))
    {
        problems.push(problem);
    }
    if problems.is_empty()
        && let Err(impossible) = refrigeration_of(&joined, &parts)
    {
        for it in impossible {
            let BranchId::Inside {
                equipment, part, ..
            } = it.part
            else {
                unreachable!("a pipe always ends at a part, and that is named");
            };
            let mut places = building.equipment().iter();
            let index = places.position(|it| it.id == equipment);
            problems.push(problem(index.expect("it exists"), &part, it.message));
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
            let built = build(part, equipment, START_TEMPERATURE).expect("the building is checked");
            parts.push(part_in_place(building, equipment, part, built));
        }
    }
    parts
}

fn part_in_place<'a>(
    building: &Building,
    equipment: &Equipment,
    part: &'a super::description::Part,
    built: Built,
) -> PartInPlace<'a> {
    PartInPlace {
        id: PartId {
            equipment: equipment.id.clone(),
            part: part.id.clone(),
        },
        part,
        built,
        room: room_of(building, equipment),
        room_id: equipment.room.clone(),
    }
}

fn room_of(building: &Building, equipment: &Equipment) -> Option<usize> {
    let room = equipment.room.as_ref()?;
    building.rooms().iter().position(|it| it.id == *room)
}

fn network_of(parts: &[PartInPlace]) -> AirNetwork {
    AirNetwork::new(branches(parts, |it| &it.air))
}

/// What the water passes inside the equipment, without any pipes.
fn water_of(parts: &[PartInPlace]) -> WaterNetwork {
    WaterNetwork::new(branches(parts, |it| &it.water), START_TEMPERATURE)
}

/// The refrigerant circuits, with the pipes between the equipment.
fn refrigeration_of(
    building: &Building,
    parts: &[PartInPlace],
) -> Result<Refrigeration, Vec<Impossible>> {
    let heater_of = |equipment: &Id| {
        let mut own = parts.iter().filter(|it| it.id.equipment == *equipment);
        own.find_map(|it| match &it.built.works {
            Works::DefrostHeater(heater) => Some((it.id.clone(), *heater)),
            _ => None,
        })
    };
    // In the same order as in the lists of the plant.
    let cases = parts
        .iter()
        .filter(|it| matches!(it.built.works, Works::Case { .. }));
    let space_of = |it: &PartInPlace| {
        let from = &it.part.paths["air"].from;
        let own = |case: &PartInPlace| {
            case.id.equipment == it.id.equipment && case.part.paths["air"].to == *from
        };
        let case = cases.clone().position(own).map(Space::Case);
        case.or(it.room.map(Space::Room))
    };
    let exchangers = parts.iter().filter_map(|it| {
        let Works::Exchanger { fin_spacing } = it.built.works else {
            return None;
        };
        let coil = fin_spacing.map(|spacing| {
            let heater = heater_of(&it.id.equipment);
            let air = path_branch(&it.id, "air");
            ColdCoil::new(it.id.clone(), air, spacing, space_of(it), heater)
        });
        Some(ExchangerAtWork {
            refrigerant: path_branch(&it.id, "refrigerant"),
            water: (!it.built.water.is_empty()).then(|| path_branch(&it.id, "water")),
            coil,
        })
    });
    Refrigeration::new(
        building,
        branches(parts, |it| &it.refrigerant),
        exchangers.collect(),
        START_TEMPERATURE,
    )
}

/// The paths of all parts through one medium.
fn branches<P: Clone>(
    parts: &[PartInPlace],
    paths: impl Fn(&Built) -> &[(&'static str, P)],
) -> Vec<Branch<P>> {
    let mut branches = Vec::new();
    for PartInPlace {
        id,
        part,
        built,
        room_id,
        ..
    } in parts
    {
        let types = part.part_type.paths();
        let end_at = |path: &Id, place: &Id| match room_id {
            Some(room)
                if place.as_str() == IN_ROOM && types.contains(&(path.as_str(), Medium::Air)) =>
            {
                End::air_of(room)
            }
            _ => end(&id.equipment, place),
        };
        for (path, it) in paths(built) {
            let (path_id, path) = part
                .paths
                .get_key_value(*path)
                .expect("the type is checked");
            branches.push(Branch {
                id: branch_id(id, path_id),
                from: end_at(path_id, &path.from),
                to: end_at(path_id, &path.to),
                part: it.clone(),
            });
        }
    }
    branches
}

/// Every pipe and pump in a room. A pipe is in a room when both its ends are, and
/// else outside the modelled rooms.
fn warm_water_in(building: &Building, parts: &[PartInPlace]) -> Vec<(BranchId, usize)> {
    let room_at = |end: &End| {
        let mut equipment = building.equipment().iter();
        room_of(building, equipment.find(|it| it.id == end.id)?)
    };
    let pipes = building.connections().iter().filter_map(|it| {
        let room = room_at(&it.from).filter(|room| room_at(&it.to) == Some(*room))?;
        (it.medium == Medium::Water).then(|| (BranchId::Connection(it.id.clone()), room))
    });
    let inside = parts.iter().flat_map(|it| {
        let paths = it.built.water.iter();
        let pumps = paths.filter(|(_, part)| matches!(part, water_network::Part::Pump(_)));
        pumps.filter_map(|(path, _)| Some((path_branch(&it.id, path), it.room?)))
    });
    pipes.chain(inside).collect()
}

/// One path of a part.
fn path_branch(id: &PartId, path: &str) -> BranchId {
    let path = Id::try_from(path.to_owned()).expect("a valid id");
    branch_id(id, &path)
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
    /// and `weather` is that outdoors.
    pub fn new(building: &Building, weather: &Weather, points: &mut Points) -> Self {
        Self::put_together(building, None, weather, points)
    }

    /// Puts the building together again after a change, as [`Self::new`] does.
    ///
    /// Everything that was there keeps its temperatures and flows, also when it has
    /// another size now. It is found by its id. What is new starts as in a new
    /// building. Speeds and positions follow from the points in every step.
    pub fn rebuilt(&self, building: &Building, weather: &Weather, points: &mut Points) -> Self {
        Self::put_together(building, Some(self), weather, points)
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        self.air.save_in(moment);
        self.air_heat.save_in(moment);
        self.water.save_in(moment);
        self.refrigeration.save_in(moment);
        for it in &self.rooms {
            moment.put(Owner::Place(&it.id), ROOM.to_owned(), &it.room);
            moment.put(Owner::Place(&it.id), ROOM_CONTENT.to_owned(), &it.content);
            if let Some(goods) = &it.goods {
                moment.put(Owner::Place(&it.id), GOODS.to_owned(), goods);
            }
            let settled = it.content.settled();
            if settled > 0.0 {
                moment.put_value(Owner::Place(&it.id), SETTLED.to_owned(), &settled);
            }
        }
        for it in &self.wheels {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.wheel);
            if it.wheel.water() > 0.0 {
                let name = format!("{ON_WHEEL} {}", it.id.part);
                moment.put_value((&it.id).into(), name, &it.wheel.wet());
            }
        }
        for it in &self.coils {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.coil);
            if it.coil.drained() > 0.0 {
                let name = format!("{OFF_COIL} {}", it.id.part);
                moment.put_value((&it.id).into(), name, &it.coil.drained());
            }
        }
        for it in &self.plate_exchangers {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.exchanger);
        }
        for it in &self.radiators {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.radiator);
        }
        for it in &self.beams {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.beam);
        }
        for it in &self.tanks {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.tank);
        }
        for it in &self.layered_tanks {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.tank);
        }
        for it in &self.boreholes {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.boreholes);
        }
        for it in &self.taps {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.taps);
        }
        for it in &self.cases {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.case);
        }
        for it in &self.entrances {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.entrance);
        }
        for it in &self.custom {
            moment.put((&it.id).into(), it.id.part.to_string(), &it.part);
        }
        if let Some(electricity) = &self.electricity {
            electricity.save_in(moment);
        }
    }

    /// Gives everything that is in a saved moment its state from there. Speeds and
    /// positions follow from the points in every step.
    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        self.air.restore_from(saved);
        self.air_heat.restore_from(saved);
        self.water.restore_from(saved);
        self.refrigeration.restore_from(saved);
        for it in &mut self.rooms {
            saved.restore(Owner::Place(&it.id), ROOM, &mut it.room);
            saved.restore(Owner::Place(&it.id), ROOM_CONTENT, &mut it.content);
            if let Some(goods) = &mut it.goods {
                saved.restore(Owner::Place(&it.id), GOODS, goods);
            }
            if saved.has(Owner::Place(&it.id), SETTLED)
                && let Some(settled) = saved.read(Owner::Place(&it.id), SETTLED)
            {
                it.content.set_settled(settled);
            }
        }
        for it in &mut self.wheels {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.wheel);
            let name = format!("{ON_WHEEL} {}", it.id.part);
            if saved.has((&it.id).into(), &name)
                && let Some(wet) = saved.read::<Vec<_>>((&it.id).into(), &name)
            {
                it.wheel.set_wet(&wet);
            }
        }
        for it in &mut self.coils {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.coil);
            let name = format!("{OFF_COIL} {}", it.id.part);
            if saved.has((&it.id).into(), &name)
                && let Some(drained) = saved.read((&it.id).into(), &name)
            {
                it.coil.set_drained(drained);
            }
        }
        for it in &mut self.plate_exchangers {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.exchanger);
        }
        for it in &mut self.radiators {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.radiator);
        }
        for it in &mut self.beams {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.beam);
        }
        for it in &mut self.tanks {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.tank);
        }
        for it in &mut self.layered_tanks {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.tank);
        }
        for it in &mut self.boreholes {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.boreholes);
        }
        for it in &mut self.taps {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.taps);
        }
        for it in &mut self.cases {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.case);
        }
        for it in &mut self.entrances {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.entrance);
        }
        for it in &mut self.custom {
            saved.restore((&it.id).into(), it.id.part.as_str(), &mut it.part);
        }
        if let Some(electricity) = &mut self.electricity {
            electricity.restore_from(saved);
        }
        self.drained_before = self.drained();
        self.feel_the_rooms();
    }

    fn put_together(
        building: &Building,
        before: Option<&Self>,
        weather: &Weather,
        points: &mut Points,
    ) -> Self {
        // Equipment that is not connected has its points, but no parts that do anything.
        let joined = building.at_work();
        let parts = parts_in(&joined);
        let mut air = network_of(&parts);
        air.connect(&joined);
        if let Some(before) = before {
            air.continue_from(&before.air);
        }
        let mut water = water_of(&parts);
        water.connect(&joined);
        if let Some(before) = before {
            water.continue_from(&before.water);
        }
        let refrigeration = refrigeration_of(&joined, &parts);
        let mut refrigeration = refrigeration.unwrap_or_else(|_| unreachable!("checked"));
        if let Some(before) = before {
            refrigeration.continue_from(&before.refrigeration);
        }
        let warm_water = warm_water_in(&joined, &parts);
        let electricity = Electricity::of(building, |it| room_of(building, it));
        let mut electricity = electricity.unwrap_or_else(|_| unreachable!("checked"));
        if let (Some(new), Some(old)) = (
            &mut electricity,
            before.and_then(|it| it.electricity.as_ref()),
        ) {
            new.continue_from(old);
        }

        let mut lists = Lists::default();
        let mut moved = Vec::new();
        for PartInPlace {
            id, built, room, ..
        } in parts
        {
            let moves = lists.add(&id, built, room);
            moved.push((id, moves));
        }
        lists.light_cases();
        lists.join_entrances(&halls(building));
        if let Some(before) = before {
            lists.continue_from(before);
        }
        let Lists {
            wheels,
            coils,
            plate_exchangers,
            district_heating,
            radiators,
            beams,
            heaters,
            tanks,
            layered_tanks,
            boreholes,
            taps,
            cases,
            entrances,
            custom,
            lamps,
            ..
        } = lists;

        let in_cases: Vec<_> = cases.iter().map(|it| it.inside(&air)).collect();
        let is_space = |place: &End| {
            place.id.as_str() == OUTDOOR
                || building.rooms().iter().any(|it| it.id == place.id)
                || in_cases.contains(place)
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
            Some(InBody::Exchanger(exchanger)) => Passes::Refrigerant(*exchanger),
            Some(InBody::Custom(custom)) => Passes::Custom(*custom),
            Some(InBody::InAir) if matches!(air.part(id), Some(Part::Fan(_))) => Passes::Fan,
            Some(
                InBody::InAir
                | InBody::InWater
                | InBody::InRefrigerant
                | InBody::PlateExchanger
                | InBody::Radiator
                | InBody::Beam
                | InBody::Tank
                | InBody::Boreholes
                | InBody::Taps(_)
                | InBody::Heater(_)
                | InBody::DefrostHeater
                | InBody::Lamps(_)
                | InBody::Case(_)
                | InBody::CaseLighting
                | InBody::NightBlind
                | InBody::Entrance(_)
                | InBody::InElectricity,
            )
            | None => Passes::Nothing,
        };
        let uses = |(id, moves): &(PartId, InBody)| match moves {
            InBody::InAir => {
                let branch = path_branch(id, "air");
                matches!(air.part(&branch), Some(Part::Fan(_))).then_some(Uses::Fan(branch))
            }
            InBody::InWater => {
                let branch = path_branch(id, "water");
                let is_pump = matches!(water.part(&branch), Some(water_network::Part::Pump(_)));
                is_pump.then_some(Uses::Pump(branch))
            }
            InBody::InRefrigerant => {
                let branch = path_branch(id, "refrigerant");
                let part = refrigeration.part(&branch);
                let is_compressor = matches!(part, Some(refrigerant::Part::Compressor(_)));
                is_compressor.then_some(Uses::Compressor(branch))
            }
            InBody::Heater(heater) => Some(Uses::Heater(*heater)),
            InBody::DefrostHeater => Some(Uses::DefrostHeater(id.clone())),
            InBody::Custom(custom) => Some(Uses::Custom(*custom)),
            InBody::Lamps(lamps) => Some(Uses::Lamps(*lamps)),
            // With its lighting.
            InBody::Case(case) => Some(Uses::Case(*case)),
            InBody::Wheel(_)
            | InBody::Coil(_)
            | InBody::PlateExchanger
            | InBody::Radiator
            | InBody::Beam
            | InBody::Tank
            | InBody::Boreholes
            | InBody::Taps(_)
            | InBody::Exchanger(_)
            | InBody::CaseLighting
            | InBody::NightBlind
            | InBody::Entrance(_)
            | InBody::InElectricity => None,
        };
        let consumers = electricity.iter().flat_map(Electricity::consumers);
        let uses = consumers.map(|consumer| {
            let its_own = moved
                .iter()
                .filter(|(it, _)| it.equipment == consumer.equipment);
            its_own.filter_map(uses).collect()
        });
        let uses = uses.collect();
        let outdoor_air = Content::outdoors(weather.temperature, weather.humidity / 100.0);
        let mut air_heat = AirHeat::new(&air, START_TEMPERATURE, outdoor_air, is_space, passes);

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
            let size = room.size;
            let volume = size.width_m * size.depth_m * size.height_m;
            RoomAtWork {
                id: room.id.clone(),
                room: old.map_or_else(
                    || Room::new(building, room, start_temperature(room)),
                    |it| it.room.clone(),
                ),
                content: old.map_or_else(|| RoomAir::new(volume, outdoor_air), |it| it.content),
                goods: room.goods.as_ref().map(|goods| {
                    let size = GoodsSize {
                        mass: goods.mass_kg,
                        water: goods.water_percent / 100.0,
                        conductance: goods.conductance_w_k,
                    };
                    let mut goods = Goods::new(size, start_temperature(room));
                    if let Some(old) = old.and_then(|it| it.goods.as_ref()) {
                        goods.replace(old);
                    }
                    goods
                }),
                occupancy: Occupancy::of(room),
                people: people_in(&room.id),
                air,
                people_there: old.map_or(0.0, |it| it.people_there),
                heat_from_sun: old.map_or(0.0, |it| it.heat_from_sun),
            }
        });
        let rooms: Vec<_> = rooms.collect();
        for it in &rooms {
            if let Some(air) = it.air {
                air_heat.set_temperature(air, it.room.air_temperature());
                air_heat.set_content(air, it.content.content());
            }
        }
        let every_room: Vec<_> = rooms.iter().map(|it| &it.room).collect();
        let passages = Passage::all(building, &every_room);
        if let Some(outdoors) = outdoors {
            air_heat.set_temperature(outdoors, weather.temperature);
        }
        air_heat.settle_ducts();
        for (it, inside) in cases.iter().zip(&in_cases) {
            let inside = air_heat.find(inside).expect("the air knows every case");
            air_heat.set_temperature(inside, it.case.air_temperature());
            air_heat.set_content(inside, it.case.air_content());
        }
        if let Some(before) = before {
            air_heat.continue_from(&before.air_heat);
        }

        let mut plant = Self {
            air,
            air_heat,
            water,
            refrigeration,
            outdoors,
            location: building.location().cloned(),
            rooms,
            passages,
            doorways: Doorway::all(building),
            wheels,
            coils,
            plate_exchangers,
            district_heating,
            radiators,
            beams,
            heaters,
            tanks,
            layered_tanks,
            boreholes,
            taps,
            cases,
            entrances,
            custom,
            lamps,
            electricity,
            uses,
            warm_water,
            actuators: Vec::new(),
            sensors: Vec::new(),
            weather: *weather,
            exchange: before.map_or_else(OutdoorExchange::default, |it| it.exchange),
            drained_before: 0.0,
        };
        plant.drained_before = plant.drained();
        plant.feel_the_rooms();
        plant.add_points(building, &joined, &moved, points);
        plant
    }

    /// `joined` is the part of the `building` that is at work.
    fn add_points(
        &mut self,
        building: &Building,
        joined: &Building,
        moved: &[(PartId, InBody)],
        points: &mut Points,
    ) {
        for equipment in building.equipment() {
            let equipment_type = building.type_of(equipment);
            let is_at_work = joined.equipment().iter().any(|it| it.id == equipment.id);
            let point = |id: &Id| PointId::new(equipment.id.clone(), id.clone());
            let feels = |sensor: &Sensor| match nothing_of(sensor, equipment_type) {
                Some(nothing) if !is_at_work => Feels::Always(nothing),
                _ => self.feels(building, equipment, sensor),
            };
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
                // Its motors move, but nothing follows them.
                let moves = actuator.moves.iter().filter(|_| is_at_work);
                let moves = moves.filter_map(|part| {
                    let id = PartId {
                        equipment: equipment.id.clone(),
                        part: part.clone(),
                    };
                    let (_, moves) = moved.iter().find(|(it, _)| *it == id).expect("checked");
                    let case = || {
                        let mut cases = self.cases.iter();
                        let case = cases.position(|it| it.id.equipment == id.equipment);
                        case.expect("checked")
                    };
                    Some(match moves {
                        InBody::Wheel(wheel) => Moves::Wheel(*wheel),
                        InBody::Heater(heater) => Moves::Heater(*heater),
                        InBody::DefrostHeater => Moves::DefrostHeater(id),
                        InBody::Taps(taps) => Moves::Taps(*taps),
                        InBody::Case(case) => Moves::CaseDoors(*case),
                        InBody::CaseLighting => Moves::CaseLighting(case()),
                        InBody::NightBlind => Moves::NightBlind(case()),
                        InBody::Entrance(entrance) => Moves::Entrance(*entrance),
                        InBody::InAir => Moves::InAir(path_branch(&id, "air")),
                        InBody::InWater => Moves::InWater(path_branch(&id, "water")),
                        InBody::InRefrigerant => {
                            Moves::InRefrigerant(path_branch(&id, "refrigerant"))
                        }
                        // The electricity follows its breakers itself.
                        InBody::InElectricity => return None,
                        InBody::Lamps(_)
                        | InBody::Coil(_)
                        | InBody::PlateExchanger
                        | InBody::Exchanger(_)
                        | InBody::Tank
                        | InBody::Boreholes
                        | InBody::Custom(_)
                        | InBody::Beam
                        | InBody::Radiator => {
                            unreachable!("the type is checked")
                        }
                    })
                });
                self.actuators.push(ActuatorAtWork {
                    point: point(&actuator.id),
                    moves: moves.collect(),
                });
            }
        }
    }

    fn feels(&self, building: &Building, equipment: &Equipment, sensor: &Sensor) -> Feels {
        let is_broken = |it: &Id| equipment.settings[it].value == Value::Switch(true);
        if sensor.broken_when.as_ref().is_some_and(is_broken) {
            return Feels::Always(sensor.range.min);
        }
        let feels = self.feels_in_usual_unit(building, equipment, sensor);
        let is_power = matches!(sensor.measures, Measures::Power { .. });
        if is_power && sensor.range.unit == WATT {
            Feels::InWatts(Box::new(feels))
        } else {
            feels
        }
    }

    fn feels_in_usual_unit(
        &self,
        building: &Building,
        equipment: &Equipment,
        sensor: &Sensor,
    ) -> Feels {
        let id = |part: &Id| PartId {
            equipment: equipment.id.clone(),
            part: part.clone(),
        };
        let branch = |part: &Id, path: &Id| branch_id(&id(part), path);
        match &sensor.measures {
            Measures::Temperature { place } if place.as_str() == IN_ROOM => {
                Feels::RoomTemperature(room_of(building, equipment).expect("checked"))
            }
            Measures::Temperature { place } => {
                let place = end(&equipment.id, place);
                if let Some(junction) = self.air_heat.find(&place) {
                    return Feels::AirTemperature(junction);
                }
                if let Some(junction) = self.water.find(&place) {
                    return Feels::WaterTemperature(junction);
                }
                Feels::RefrigerantTemperature(place)
            }
            Measures::RefrigerantPressure { place } => {
                Feels::RefrigerantPressure(end(&equipment.id, place))
            }
            Measures::AirFlow { part, path } => Feels::AirFlow(branch(part, path)),
            Measures::WaterFlow { part, path } => Feels::WaterFlow(branch(part, path)),
            Measures::WaterPressure { place } => Feels::WaterPressure(end(&equipment.id, place)),
            Measures::PressureDrop { part, path } => Feels::PressureDrop(branch(part, path)),
            Measures::AirPressure { place } => Feels::AirPressure(end(&equipment.id, place)),
            Measures::RoomTemperature => {
                Feels::RoomTemperature(room_of(building, equipment).expect("checked"))
            }
            Measures::RoomCo2 => Feels::RoomCo2(room_of(building, equipment).expect("checked")),
            Measures::RoomHumidity => {
                Feels::RoomHumidity(room_of(building, equipment).expect("checked"))
            }
            Measures::ChilledSurfaceTemperature => {
                Feels::ChilledSurface(room_of(building, equipment).expect("checked"))
            }
            Measures::GoodsTemperature => {
                Feels::GoodsTemperature(room_of(building, equipment).expect("checked"))
            }
            Measures::CaseGoodsTemperature { part } => {
                Feels::CaseGoodsTemperature(self.case(&id(part)))
            }
            Measures::CaseDoors { part } => Feels::CaseDoors(self.case(&id(part))),
            Measures::RoomDoors => Feels::RoomDoors(room_of(building, equipment).expect("checked")),
            Measures::EntranceDoors { part } => {
                let id = id(part);
                let mut all = self.entrances.iter();
                Feels::EntranceDoors(all.position(|it| it.id == id).expect("checked"))
            }
            Measures::OutdoorTemperature => Feels::OutdoorTemperature,
            Measures::OutdoorHumidity => Feels::OutdoorHumidity,
            Measures::WindSpeed => Feels::WindSpeed,
            Measures::Sun => Feels::Sun,
            Measures::Setting { id } => match equipment.settings[id].value {
                Value::Number(number) => Feels::Always(number),
                Value::Switch(_) => unreachable!("the type is checked"),
            },
            Measures::Voltage { place, phase } => Feels::Voltage(end(&equipment.id, place), *phase),
            Measures::Current { part, phase } => Feels::Current(id(part), *phase),
            Measures::Energy { part } => Feels::Energy(id(part), sensor.range.max),
            Measures::Power { part } if is_meter(building.type_of(equipment), part) => {
                Feels::MeteredPower(id(part))
            }
            Measures::SurfaceTemperature { part } => {
                let coil = path_branch(&id(part), "refrigerant");
                if self.refrigeration.part(&coil).is_some() {
                    return Feels::CoilTemperature(coil);
                }
                self.beam(&id(part)).map_or_else(
                    || Feels::SurfaceTemperature(self.radiator(&id(part))),
                    Feels::BeamTemperature,
                )
            }
            Measures::HeatToRoom { part } => self.beam(&id(part)).map_or_else(
                || Feels::HeatToRoom(self.radiator(&id(part))),
                Feels::HeatFromRoom,
            ),
            Measures::TankTemperature {
                part,
                height_percent,
            } => {
                let id = id(part);
                let tank = self.layered_tanks.iter().position(|it| it.id == id);
                Feels::TankTemperature(tank.expect("checked"), height_percent / 100.0)
            }
            Measures::RockTemperature { part } => {
                let id = id(part);
                let boreholes = self.boreholes.iter().position(|it| it.id == id);
                Feels::RockTemperature(boreholes.expect("checked"))
            }
            Measures::Power { part } => {
                let id = id(part);
                if let Some(custom) = self.custom.iter().position(|it| it.id == id) {
                    return Feels::CustomPower(custom);
                }
                let fan = path_branch(&id, "air");
                if matches!(self.air.part(&fan), Some(Part::Fan(_))) {
                    return Feels::FanPower(fan);
                }
                let heater = self.heaters.iter().position(|it| it.id == id);
                heater.map_or_else(
                    || Feels::CompressorPower(path_branch(&id, "refrigerant")),
                    Feels::HeaterPower,
                )
            }
        }
    }

    /// The place of a part in the list of all that water warms and that warms a room.
    fn radiator(&self, id: &PartId) -> usize {
        let mut all = self.radiators.iter();
        all.position(|it| it.id == *id).expect("checked")
    }

    /// The place of a display case in the list.
    fn case(&self, id: &PartId) -> usize {
        let mut all = self.cases.iter();
        all.position(|it| it.id == *id).expect("checked")
    }

    /// The place of a chilled beam in the list. `None` when the part is something else.
    fn beam(&self, id: &PartId) -> Option<usize> {
        self.beams.iter().position(|it| it.id == *id)
    }

    /// The true value now, in the unit of the sensor.
    fn felt(&self, feels: &Feels) -> Option<f64> {
        match feels {
            Feels::AirTemperature(junction) => Some(self.air_heat.temperature(*junction)),
            Feels::WaterTemperature(junction) => Some(self.water.temperature(*junction)),
            Feels::AirFlow(branch) => self.air.flow(branch).map(|it| it / LITRE_PER_SECOND),
            Feels::WaterFlow(branch) => {
                let flow = self.water.flow(branch);
                flow.map(|it| it / water_network::LITRE_PER_SECOND)
            }
            Feels::WaterPressure(place) => self.water.pressure(place).map(|it| it / 1000.0),
            Feels::PressureDrop(branch) => self.air.pressure_drop(branch),
            Feels::AirPressure(place) => self.air.pressure(place),
            Feels::InWatts(power) => self.felt(power).map(|it| it * 1000.0),
            Feels::FanPower(fan) => Some(self.electricity_of(&Uses::Fan(fan.clone())) / 1000.0),
            Feels::RoomTemperature(room) => Some(self.rooms[*room].room.air_temperature()),
            Feels::RoomCo2(room) => Some(self.rooms[*room].content.content().co2),
            Feels::RoomHumidity(room) => {
                let RoomAtWork { content, room, .. } = &self.rooms[*room];
                let humidity = content.content().relative_humidity(room.air_temperature());
                Some(humidity * 100.0)
            }
            Feels::ChilledSurface(room) => {
                let beams = self.beams.iter().filter(|it| it.room == *room);
                let coldest = beams.map(|it| it.beam.coldest_surface());
                let coldest = coldest.min_by(f64::total_cmp);
                Some(coldest.unwrap_or_else(|| self.rooms[*room].room.air_temperature()))
            }
            Feels::BeamTemperature(beam) => Some(self.beams[*beam].beam.coldest_surface()),
            Feels::HeatFromRoom(beam) => Some(-self.beams[*beam].beam.heat_from_room() / 1000.0),
            Feels::GoodsTemperature(room) => {
                let RoomAtWork { goods, room, .. } = &self.rooms[*room];
                let goods = goods.as_ref().map(Goods::temperature);
                Some(goods.unwrap_or_else(|| room.air_temperature()))
            }
            Feels::CaseGoodsTemperature(case) => Some(self.cases[*case].case.warmest_goods()),
            Feels::CaseDoors(case) => Some(self.cases[*case].case.doors_open() as f64),
            Feels::RoomDoors(room) => {
                let doors = self.doorways.iter().filter(|it| it.rooms.contains(room));
                let doors = doors.filter(|it| it.has_door());
                Some(doors.filter(|it| it.is_open()).count() as f64)
            }
            Feels::EntranceDoors(entrance) => {
                let is_open = self.entrances[*entrance].entrance.is_open();
                Some(if is_open { 100.0 } else { 0.0 })
            }
            Feels::CoilTemperature(coil) => self.refrigeration.coldest_metal(coil),
            Feels::HeaterPower(heater) => Some(self.heaters[*heater].heater.power() / 1000.0),
            Feels::RefrigerantTemperature(place) => {
                self.refrigeration.state(place).map(|it| it.temperature)
            }
            Feels::RefrigerantPressure(place) => self.refrigeration.pressure(place),
            Feels::CompressorPower(branch) => {
                self.refrigeration.power(branch).map(|it| it / 1000.0)
            }
            Feels::CustomPower(custom) => Some(self.custom[*custom].part.power() / 1000.0),
            Feels::MeteredPower(part) => Some(self.electric(|it| it.power(part))),
            Feels::Voltage(place, phase) => Some(self.electric(|it| it.voltage(place, *phase))),
            Feels::Current(part, phase) => Some(self.electric(|it| it.current(part, *phase))),
            Feels::Energy(part, full) => Some(self.electric(|it| it.energy(part)) % full),
            Feels::SurfaceTemperature(radiator) => {
                Some(self.radiators[*radiator].radiator.temperature())
            }
            Feels::HeatToRoom(radiator) => {
                let radiator = &self.radiators[*radiator].radiator;
                Some(radiator.heat_to_room().total() / 1000.0)
            }
            Feels::TankTemperature(tank, height) => {
                Some(self.layered_tanks[*tank].tank.temperature_at(*height))
            }
            Feels::RockTemperature(boreholes) => {
                Some(self.boreholes[*boreholes].boreholes.rock_temperature())
            }
            Feels::OutdoorTemperature => Some(self.weather.temperature),
            Feels::OutdoorHumidity => Some(self.weather.humidity),
            Feels::WindSpeed => Some(self.weather.wind_speed),
            Feels::Sun => Some(self.weather.global_sun),
            Feels::Always(value) => Some(*value),
        }
    }

    /// Nothing flows in a building without an electricity supply.
    fn electric(&self, look: impl Fn(&Electricity) -> f64) -> f64 {
        self.electricity.as_ref().map_or(0.0, look)
    }

    /// Switches every breaker as its handle stands. It comes before anyone asks who
    /// [has power](Self::has_power) in the next step.
    pub fn follow_breakers(&mut self, points: &Points) {
        if let Some(electricity) = &mut self.electricity {
            electricity.follow_handles(points);
        }
    }

    /// Whether this equipment has all the electricity that it needs in the next step.
    pub fn has_power(&self, equipment: &Id) -> bool {
        let electricity = self.electricity.as_ref();
        electricity.is_none_or(|it| it.has_power(equipment))
    }

    /// Every breaker that switched itself off in the last step, by its handle.
    pub fn just_tripped(&self, points: &Points) -> Vec<PointId> {
        let electricity = self.electricity.iter();
        electricity
            .flat_map(|it| it.just_tripped(points).cloned())
            .collect()
    }

    /// Every breaker that switched itself off and is still off, by its handle.
    pub fn tripped(&self) -> impl Iterator<Item = &PointId> {
        self.electricity.iter().flat_map(Electricity::tripped)
    }

    /// What the whole building takes from its electricity supply, in W. `None` without one.
    pub fn electricity_supplied(&self) -> Option<f64> {
        self.electricity.as_ref().map(Electricity::supplied)
    }

    /// Tells every part that gets its electricity from the network whether it has any.
    /// `works` says it of the electronics that switch the parts of a piece of equipment.
    fn switch_parts(&mut self, works: impl Fn(&Id) -> bool) {
        let Some(electricity) = &mut self.electricity else {
            return;
        };
        electricity.begin_step();
        for (consumer, uses) in electricity.consumers().iter().zip(&self.uses) {
            let powered_by = PoweredBy::Network {
                is_on: works(&consumer.equipment),
            };
            for it in uses {
                match it {
                    Uses::Fan(id) => match self.air.part_mut(id) {
                        Some(Part::Fan(fan)) => fan.set_powered_by(powered_by),
                        other => unreachable!("{other:?} is not a fan"),
                    },
                    Uses::Pump(id) => match self.water.part_mut(id) {
                        Some(water_network::Part::Pump(pump)) => pump.set_powered_by(powered_by),
                        other => unreachable!("{other:?} is not a pump"),
                    },
                    Uses::Compressor(id) => match self.refrigeration.part_mut(id) {
                        Some(refrigerant::Part::Compressor(it)) => it.set_powered_by(powered_by),
                        other => unreachable!("{other:?} is not a compressor"),
                    },
                    Uses::Heater(index) => self.heaters[*index].heater.set_powered_by(powered_by),
                    Uses::DefrostHeater(id) => match self.refrigeration.defrost_heater_mut(id) {
                        Some(heater) => heater.set_powered_by(powered_by),
                        None => unreachable!("{id} melts no frost"),
                    },
                    Uses::Custom(index) => self.custom[*index].part.set_powered_by(powered_by),
                    Uses::Lamps(index) => self.lamps[*index].powered_by = powered_by,
                    Uses::Case(index) => self.cases[*index].case.set_powered_by(powered_by),
                }
            }
        }
    }

    /// What a part used in this step, in W.
    fn electricity_of(&self, uses: &Uses) -> f64 {
        match uses {
            Uses::Fan(id) => match self.air.part(id) {
                Some(Part::Fan(fan)) => fan.electricity(),
                other => unreachable!("{other:?} is not a fan"),
            },
            Uses::Pump(id) => match self.water.part(id) {
                Some(water_network::Part::Pump(pump)) => pump.electricity(),
                other => unreachable!("{other:?} is not a pump"),
            },
            Uses::Compressor(id) => {
                let power = self.refrigeration.power(id);
                power.expect("the refrigeration knows every compressor")
            }
            Uses::Heater(index) => self.heaters[*index].heater.power(),
            Uses::DefrostHeater(id) => {
                let heater = self.refrigeration.defrost_heater(id);
                heater.expect("every one belongs to a coil").power()
            }
            Uses::Custom(index) => self.custom[*index].part.power(),
            Uses::Lamps(index) => self.lamps[*index].power,
            Uses::Case(index) => self.cases[*index].case.power(),
        }
    }

    /// Lets the lamps and sockets of each room use what `in_rooms` says, by the place of the
    /// room. Without power they use nothing.
    fn light(&mut self, in_rooms: &mut [InRoom], from_network: &mut [f64]) {
        for (room, in_room) in in_rooms.iter_mut().enumerate() {
            for kind in [Lamps::Lighting, Lamps::Sockets] {
                let wanted = match kind {
                    Lamps::Lighting => &mut in_room.lighting,
                    Lamps::Sockets => &mut in_room.equipment,
                };
                let is_here = |it: &LampsAtWork| it.room == room && it.kind == kind;
                let count = self.lamps.iter().filter(|it| is_here(it)).count();
                // Then nobody knows where the electricity comes from, and there is always some.
                if count == 0 {
                    continue;
                }
                let share = *wanted / count as f64;
                *wanted = 0.0;
                for it in self.lamps.iter_mut().filter(|it| is_here(it)) {
                    it.power = if it.powered_by.is_on() { share } else { 0.0 };
                    *wanted += it.power;
                    if it.powered_by.side() == Side::Part {
                        from_network[room] += it.power;
                    }
                }
            }
        }
    }

    /// Gives the pipes and pumps in each room its temperature, and each evaporator that of its
    /// room or its display case.
    fn feel_the_rooms(&mut self) {
        for coil in self.refrigeration.coils_mut() {
            match coil.space {
                Some(Space::Room(room)) => {
                    coil.set_around(self.rooms[room].room.air_temperature());
                }
                Some(Space::Case(case)) => {
                    coil.set_around(self.cases[case].case.air_temperature());
                }
                None => {}
            }
        }
        for (id, room) in &self.warm_water {
            let surroundings = Surroundings {
                temperature: self.rooms[*room].room.air_temperature(),
                side: Side::Part,
            };
            self.water.set_surroundings(id, surroundings);
        }
    }

    /// Tells every part whose physics a program calculates what that asks for, in the next
    /// steps. `asked` finds it by the id of the equipment and of the part. It is `None`
    /// without a program that works.
    pub fn ask_custom_parts<'a>(&mut self, asked: impl Fn(&Id, &Id) -> Option<&'a PartValues>) {
        for it in &mut self.custom {
            let flows = it.ask(asked(&it.id.equipment, &it.id.part));
            if let Some(air) = &it.air
                && let Some(Part::Drive(drive)) = self.air.part_mut(air)
            {
                drive.ask(flows.air.map(|it| it * LITRE_PER_SECOND));
            }
            if let Some(water) = &it.water
                && let Some(water_network::Part::Exchanger(water)) = self.water.part_mut(water)
            {
                let flow = flows.water;
                water.ask_flow(flow.map(|it| it * water_network::LITRE_PER_SECOND));
            }
        }
    }

    /// What reaches each of those parts of `equipment`, for its program.
    pub fn custom_parts(&self, equipment: &Id) -> impl Iterator<Item = CustomPartNow<'_>> {
        let custom = self.custom.iter();
        let own = custom.filter(move |it| it.id.equipment == *equipment);
        own.map(|it| {
            let entering = |start: End, end: End, flow: f64| if flow < 0.0 { end } else { start };
            let air = it.air.as_ref().and_then(|id| {
                let flow = self.air.flow(id)?;
                let (start, end) = self.air.ends(id)?;
                let place = self.air_heat.find(&entering(start, end, flow))?;
                let flow = flow.abs() / LITRE_PER_SECOND;
                Some((self.air_heat.temperature(place), flow))
            });
            let water = it.water.as_ref().and_then(|id| {
                let water = self.water.entering(id)?;
                Some((
                    water.temperature,
                    water.flow / water_network::LITRE_PER_SECOND,
                ))
            });
            let room = it.room.map(|it| self.rooms[it].room.air_temperature());
            CustomPartNow {
                part: &it.id.part,
                reaching: Reaching {
                    air,
                    water,
                    room,
                    stored: (it.part.storage() > 0.0).then(|| it.part.stored() / KILOWATT_HOUR),
                }
                .values(),
                missing: it.part.missing(),
            }
        })
    }

    /// Moves everything one step, from where the actuators are. Then it sets what
    /// the sensors feel. `time` is that on the clocks of the building, which people
    /// follow. The date of `weather` can be another. `works` says of each piece of equipment
    /// whether its electronics work, which switch its motors. `done` hears of each domain.
    pub fn step(
        &mut self,
        time: NaiveDateTime,
        weather: &Weather,
        points: &mut Points,
        works: impl Fn(&Id) -> bool,
        mut done: impl FnMut(Domain),
    ) {
        self.weather = *weather;
        let outdoor = weather.temperature;
        self.switch_parts(works);
        self.follow_actuators(points);
        for coil in self.refrigeration.coils() {
            match self.air.part_mut(&coil.air) {
                Some(Part::Resistance(fins)) => fins.narrow(coil.frost().narrowing()),
                other => unreachable!("{other:?} is not a coil"),
            }
        }
        let outcome = self.air.step();
        debug_assert!(outcome.is_solved(), "{outcome:?}");
        done(Domain::AirFlow);
        self.follow_the_weather(outdoor);
        self.use_taps(time, points);
        let outcome = self.water.begin_step();
        debug_assert!(outcome.is_solved(), "{outcome:?}");
        done(Domain::WaterFlow);
        for coil in &mut self.coils {
            let water = self.water.entering(&coil.water);
            coil.water_in = water.expect("the water knows every coil");
        }
        if let Some(outdoors) = self.outdoors {
            let content = Content::outdoors(outdoor, weather.humidity / 100.0);
            self.air_heat.set_temperature(outdoors, outdoor);
            self.air_heat.set_content(outdoors, content);
        }
        self.air_heat.step(
            &mut self.air,
            &mut self.wheels,
            &mut self.coils,
            &mut self.refrigeration,
            &mut self.custom,
        );
        done(Domain::AirHeat);
        for coil in &self.coils {
            self.water
                .set_leaving(&coil.water, coil.water_out.temperature);
        }
        for it in &mut self.plate_exchangers {
            let entering = |id: &BranchId| self.water.entering(id);
            let primary = entering(&it.primary).expect("the water knows every exchanger");
            let secondary = entering(&it.secondary).expect("the water knows every exchanger");
            let (primary, secondary) = it.exchanger.step(primary, secondary);
            self.water.set_leaving(&it.primary, primary.temperature);
            self.water.set_leaving(&it.secondary, secondary.temperature);
        }
        for it in &mut self.radiators {
            let water = self.water.entering(&it.water);
            let water = water.expect("the water knows every radiator");
            let room = &self.rooms[it.room].room;
            let (air, surfaces) = (room.air_temperature(), room.radiant_temperature());
            let leaving = it.radiator.step(water, air, surfaces);
            self.water.set_leaving(&it.water, leaving.temperature);
        }
        for it in &mut self.beams {
            let water = self.water.entering(&it.water);
            let water = water.expect("the water knows every beam");
            let RoomAtWork { room, content, .. } = &self.rooms[it.room];
            let around = Around {
                temperature: room.air_temperature(),
                water: content.content().water,
                supply_air: self.air.flow(&it.air).unwrap_or_default().abs(),
            };
            let leaving = it.beam.step(water, around);
            self.water.set_leaving(&it.water, leaving.temperature);
        }
        for it in &mut self.tanks {
            let entering = it.water.iter().map(|id| {
                let water = self.water.entering(id);
                water.expect("the water knows every tank")
            });
            let entering: Vec<_> = entering.collect();
            let around = around_tank(&self.rooms, it.room);
            let leaving = it.tank.step(&entering, around);
            for id in &it.water {
                self.water.set_leaving(id, leaving);
            }
        }
        for it in &mut self.layered_tanks {
            let entering = it.water.iter().map(|(id, is_up)| {
                let water = self.water.entering(id);
                // Below zero, it flows the other way through the tank.
                let is_forwards = self.water.flow(id).is_none_or(|it| it >= 0.0);
                Through {
                    water: water.expect("the water knows every tank"),
                    is_up: *is_up == is_forwards,
                }
            });
            let entering: Vec<_> = entering.collect();
            let around = around_tank(&self.rooms, it.room);
            let (bottom, top) = it.tank.step(&entering, around);
            for ((id, _), Through { is_up, .. }) in it.water.iter().zip(entering) {
                self.water.set_leaving(id, if is_up { top } else { bottom });
            }
        }
        for it in &mut self.boreholes {
            let water = self.water.entering(&it.water);
            let leaving = it
                .boreholes
                .step(water.expect("the water knows all boreholes"));
            self.water.set_leaving(&it.water, leaving);
        }
        for it in &mut self.custom {
            if let Some(id) = &it.water {
                let entering = self.water.entering(id);
                let entering = entering.expect("the water knows every custom part");
                let leaving = it.part.pass_water(Stream {
                    capacity_flow: entering.capacity_flow(),
                    temperature: entering.temperature,
                });
                self.water.set_leaving(id, leaving);
            }
            it.part.end_step();
        }
        self.refrigeration.pass_water(&mut self.water);
        self.water.end_step();
        done(Domain::WaterHeat);
        self.refrigeration.step();
        done(Domain::Refrigerant);
        let in_rooms = self
            .rooms
            .iter()
            .map(|it| it.occupancy.at(time, it.people_working(points)));
        let mut in_rooms: Vec<_> = in_rooms.collect();
        let mut from_network = vec![0.0; self.rooms.len()];
        self.light(&mut in_rooms, &mut from_network);
        let uses = self.uses.iter();
        let used = uses.map(|it| it.iter().map(|it| self.electricity_of(it)).sum());
        let used: Vec<f64> = used.collect();
        if let Some(electricity) = &mut self.electricity {
            electricity.step(|consumer| used[consumer]);
        }
        done(Domain::Electricity);
        for passage in &self.passages {
            let rooms = self.rooms.get_disjoint_mut(passage.rooms);
            let rooms = rooms.expect("a room does not face itself");
            passage.pass(rooms.map(|it| &mut it.room));
        }
        // What the air that passes the doors brings to each room.
        let mut through_doors = vec![(0.0, GivenOff::default()); self.rooms.len()];
        for doorway in &mut self.doorways {
            let rooms = doorway.rooms.map(|it| &self.rooms[it]);
            let temperatures = rooms.map(|it| it.room.air_temperature());
            let [here, there] = rooms.map(|it| it.content.content());
            let flow = doorway.step(time, temperatures);
            let heat = Doorway::heat(flow, temperatures);
            let brought = there.brought_by(flow, here);
            doorway.set_water(brought.water);
            for (room, sign) in doorway.rooms.into_iter().zip([1.0, -1.0]) {
                let (all, given_off) = &mut through_doors[room];
                *all += sign * heat;
                given_off.co2 += sign * brought.co2;
                given_off.water += sign * brought.water;
            }
        }
        let from_entrances = self.step_entrances(&in_rooms, &mut through_doors);
        let to_cases = self.step_cases(&in_rooms);
        let location = self.location.as_ref();
        let sunshine = location.map_or(Sunshine::NONE, |it| Sunshine::of(it, weather));
        for (index, it) in self.rooms.iter_mut().enumerate() {
            let RoomAtWork {
                room, air, goods, ..
            } = it;
            let to_goods = goods.as_mut().map(|it| it.step(room.air_temperature()));
            let (from_doors, through_doors) = through_doors[index];
            let coils = self.refrigeration.coils();
            let coils = coils.filter(|it| it.space == Some(Space::Room(index)));
            let from_coils: f64 = coils.map(ColdCoil::heat_to_space).sum();
            let to_cases = to_cases[index];
            let heaters = self.heaters.iter().filter(|it| it.room == index);
            let radiators = self.radiators.iter().filter(|it| it.room == index);
            let beams = self.beams.iter().filter(|it| it.room == index);
            let to_beams: f64 = beams.clone().map(|it| it.beam.heat_from_room()).sum();
            let settles: f64 = beams.map(|it| it.beam.condensing()).sum();
            let warm_water = self.warm_water.iter().filter(|(_, room)| *room == index);
            let from_water: f64 = warm_water.map(|(id, _)| self.water.heat_lost(id)).sum();
            let tanks = self.tanks.iter().filter(|it| it.room == Some(index));
            let from_tanks: f64 = tanks.map(|it| it.tank.heat_lost()).sum();
            let layered = self.layered_tanks.iter();
            let layered = layered.filter(|it| it.room == Some(index));
            let from_layered: f64 = layered.map(|it| it.tank.heat_lost()).sum();
            let custom = self.custom.iter().filter(|it| it.room == Some(index));
            let from_custom: f64 = custom.map(|it| it.part.heat_to_room()).sum();
            let supply = air.map(|it| self.air_heat.arrived(it)).unwrap_or_default();
            let electricity = self.electricity.as_ref();
            let consumers = electricity.into_iter().flat_map(Electricity::consumers);
            let electronics = consumers.filter(|it| it.room == Some(index));
            let from_electronics: f64 = electronics.map(Consumer::electronics).sum();
            let in_room = in_rooms[index];
            it.people_there = in_room.people;
            it.heat_from_sun = room.heat_from_sun(&sunshine);
            room.step(&Inputs {
                outdoor: Outdoor {
                    temperature: outdoor,
                },
                supply,
                gains: Gains {
                    people: in_room.heat_from_people,
                    lighting: in_room.lighting,
                    equipment: in_room.equipment,
                    from_network: from_network[index],
                    cables: electricity
                        .map_or(0.0, |electricity| electricity.heat_from_cables(&it.id)),
                    sun: it.heat_from_sun,
                    goods: -to_goods.unwrap_or_default() - to_cases.heat,
                    doors: from_doors,
                    entrances: from_entrances[index],
                    heaters: heaters.map(|it| it.heater.power()).sum::<f64>()
                        + from_water
                        + from_tanks
                        + from_layered
                        + from_custom
                        + from_coils
                        + from_electronics,
                    radiators: radiators
                        .map(|it| it.radiator.heat_to_room())
                        .sum::<HeatToRoom>()
                        + HeatToRoom {
                            convective: -to_beams,
                            radiant: 0.0,
                        },
                },
            });
            let given_off = GivenOff {
                co2: in_room.co2 + through_doors.co2,
                water: in_room.moisture + through_doors.water - settles - to_cases.water,
            };
            it.content.drip(settles * STEP.as_secs_f64());
            let content = air.map(|it| self.air_heat.content_arrived(it));
            let content = content.unwrap_or_default();
            let temperature = room.air_temperature();
            it.content
                .step(supply.flow, content, given_off, temperature);
            if let Some(air) = air {
                self.air_heat.set_temperature(*air, temperature);
                self.air_heat.set_content(*air, it.content.content());
            }
        }
        self.feel_the_rooms();
        self.count_exchange(&in_rooms);
        done(Domain::Rooms);
        for (point, feels) in &self.sensors {
            if let Some(value) = self.felt(feels) {
                points.set_true(point, Value::Number(value));
            }
        }
    }

    /// Lets the people in each hall pass its doors to the outdoors. Adds the water and the CO₂ that
    /// the air brings to `given_off`, and returns the heat for each room, in W.
    fn step_entrances(
        &mut self,
        in_rooms: &[InRoom],
        given_off: &mut [(f64, GivenOff)],
    ) -> Vec<f64> {
        let mut heat = vec![0.0; self.rooms.len()];
        let Weather {
            temperature: outdoor,
            humidity,
            wind_speed: wind,
            ..
        } = self.weather;
        for it in &mut self.entrances {
            let held_back = it.curtain.as_ref().map_or(0.0, |curtain| {
                let flow = self.air.flow(&curtain.air).unwrap_or_default();
                curtain.holds_back * (flow / curtain.air_flow).clamp(0.0, 1.0)
            });
            it.entrance.hold_back(held_back);
            let people: f64 = it.hall.iter().map(|it| in_rooms[*it].people).sum();
            let RoomAtWork { room, content, .. } = &self.rooms[it.room];
            let inside = room.air_temperature();
            let sides = Sides {
                room: inside,
                outdoor,
                wind,
            };
            let flow = it.entrance.step(people * it.share, sides);
            let air = Content::outdoors(outdoor, humidity / 100.0);
            let brought = air.brought_by(flow, content.content());
            it.heat = Doorway::heat(flow, [inside, outdoor]);
            it.water = brought.water;
            heat[it.room] += it.heat;
            let (_, all) = &mut given_off[it.room];
            all.water += brought.water;
            all.co2 += brought.co2;
        }
        heat
    }

    /// Finds what the building exchanged with the outdoors in this step.
    fn count_exchange(&mut self, in_rooms: &[InRoom]) {
        let drained = self.drained();
        let mut exchange = OutdoorExchange {
            water_given_off: in_rooms.iter().map(|it| it.moisture).sum(),
            water_drained: (drained - self.drained_before) / STEP.as_secs_f64(),
            ..OutdoorExchange::default()
        };
        self.drained_before = drained;
        let humidity = self.weather.humidity / 100.0;
        let outdoor = Content::outdoors(self.weather.temperature, humidity).water;
        if let Some(outdoors) = self.outdoors {
            exchange.air_in = self.air_heat.left(outdoors).flow;
            exchange.air_out = self.air_heat.arrived(outdoors).flow;
            exchange.water_in = exchange.air_in * outdoor;
            let left = self.air_heat.content_arrived(outdoors).water;
            exchange.water_out = exchange.air_out * left;
        }
        for it in &self.entrances {
            let flow = it.entrance.flow();
            exchange.air_in += flow;
            exchange.air_out += flow;
            exchange.water_in += flow * outdoor;
            exchange.water_out += flow * outdoor - it.water;
        }
        self.exchange = exchange;
    }

    /// All water that has run off cold coils and wheels so far, in kg.
    fn drained(&self) -> f64 {
        let evaporators = self.refrigeration.coils().map(|it| it.frost().drained());
        let coils = self.coils.iter().map(|it| it.coil.drained());
        let wheels = self.wheels.iter().map(|it| it.wheel.drained());
        evaporators.chain(coils).chain(wheels).sum()
    }

    /// What the building exchanged with the outdoors in the last step.
    pub fn outdoor_exchange(&self) -> OutdoorExchange {
        self.exchange
    }

    /// All water from the air that is in the building now, in kg: in the air and on the surfaces
    /// of rooms and display cases, as frost, and on heat recovery wheels.
    pub fn water(&self) -> f64 {
        let rooms = self.rooms.iter().map(|it| it.content.water());
        let cases = self.cases.iter().map(|it| it.case.water());
        let frost = self.refrigeration.coils().map(|it| it.frost().mass());
        let wheels = self.wheels.iter().map(|it| it.wheel.water());
        rooms.chain(cases).chain(frost).chain(wheels).sum()
    }

    /// Moves every display case, with the people in front of it who open its doors. Returns what
    /// they took from each room.
    fn step_cases(&mut self, in_rooms: &[InRoom]) -> Vec<Exchange> {
        let mut taken = vec![Exchange::default(); self.rooms.len()];
        for (index, it) in self.cases.iter_mut().enumerate() {
            let inside = self.air_heat.find(&it.inside(&self.air));
            let inside = inside.expect("the air knows every case");
            let supply = self.air_heat.arrived(inside);
            let brings = self.air_heat.content_arrived(inside);
            let has = it.case.air_content();
            let coils = self.refrigeration.coils();
            let coils = coils.filter(|it| it.space == Some(Space::Case(index)));
            let from_coils: f64 = coils.map(ColdCoil::heat_to_space).sum();
            let warmer = supply.temperature - it.case.air_temperature();
            let cooled = Cooled {
                curtain: supply.flow / it.air_flow,
                heat: supply.flow * AIR_HEAT_CAPACITY * warmer + from_coils,
                water: supply.flow * (brings.water - has.water),
            };
            let RoomAtWork { room, content, .. } = &self.rooms[it.room];
            let aisle = Aisle {
                temperature: room.air_temperature(),
                content: content.content(),
            };
            it.case.step(aisle, in_rooms[it.room].people, cooled);
            self.air_heat
                .set_temperature(inside, it.case.air_temperature());
            self.air_heat.set_content(inside, it.case.air_content());
            let Exchange { heat, water, air } = it.case.exchange();
            let all = &mut taken[it.room];
            all.heat += heat;
            all.water += water;
            all.air += air;
        }
        taken
    }

    /// Lets everyone in the building use its taps. Those of one kind share the people, by how
    /// many there are.
    fn use_taps(&mut self, time: NaiveDateTime, points: &Points) {
        if self.taps.is_empty() {
            return;
        }
        let people: f64 = self.people(time, points).map(|(_, people)| people).sum();
        let kinds = self.taps.iter();
        let kinds: Vec<_> = kinds
            .map(|it| (it.id.part.clone(), it.taps.number()))
            .collect();
        for it in &mut self.taps {
            let same = kinds.iter().filter(|(kind, _)| *kind == it.id.part);
            let all: usize = same.map(|(_, number)| number).sum();
            let share = it.taps.number() as f64 / all.max(1) as f64;
            let running = it.taps.step(people * share);
            for branch in &it.water {
                match self.water.part_mut(branch) {
                    Some(water_network::Part::Outlet(outlet)) => outlet.set_running(running),
                    other => unreachable!("{other:?} is not a tap"),
                }
            }
        }
    }

    /// Sets how warm the water from each district heating network is.
    fn follow_the_weather(&mut self, outdoor: f64) {
        for (branch, curve) in &self.district_heating {
            match self.water.part_mut(branch) {
                Some(water_network::Part::HeatSource(source)) => {
                    source.supply_temperature = curve.at(outdoor);
                }
                other => unreachable!("{other:?} is not a heat source"),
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
                    Moves::Heater(heater) => self.heaters[*heater].heater.set_level(share),
                    Moves::DefrostHeater(id) => match self.refrigeration.defrost_heater_mut(id) {
                        Some(heater) => heater.set_level(share),
                        None => unreachable!("{id} melts no frost"),
                    },
                    Moves::Taps(taps) => self.taps[*taps].taps.hold_open(share > 0.0),
                    Moves::Entrance(it) => self.entrances[*it].entrance.hold_open(share > 0.0),
                    Moves::CaseDoors(case) => self.cases[*case].case.hold_doors_open(share > 0.0),
                    Moves::CaseLighting(case) => self.cases[*case].case.set_lights_on(share > 0.5),
                    Moves::NightBlind(case) => self.cases[*case].case.set_blind(share),
                    Moves::InAir(branch) => match self.air.part_mut(branch) {
                        Some(Part::Fan(fan)) => fan.set_speed(share),
                        Some(Part::Damper(damper)) => damper.set_position(share),
                        other => unreachable!("{other:?} cannot move"),
                    },
                    Moves::InRefrigerant(branch) => match self.refrigeration.part_mut(branch) {
                        Some(refrigerant::Part::Compressor(it)) => it.set_speed(share),
                        Some(refrigerant::Part::ExpansionValve(it)) => it.set_opening(share),
                        other => unreachable!("{other:?} cannot move"),
                    },
                    Moves::InWater(branch) => match self.water.part_mut(branch) {
                        Some(water_network::Part::Pump(pump)) => pump.set_speed(share),
                        Some(water_network::Part::Valve(valve)) => valve.set_opening(share),
                        other => unreachable!("{other:?} cannot move"),
                    },
                }
            }
        }
    }

    /// How many people are in each room at `time`, in the order of the building. It is what
    /// the next step reckons with, also before there was one.
    pub fn people(&self, time: NaiveDateTime, points: &Points) -> impl Iterator<Item = (&Id, f64)> {
        self.rooms.iter().map(move |it| {
            let there = it.occupancy.at(time, it.people_working(points));
            (&it.id, there.people)
        })
    }

    /// Every room, in the order of the building.
    pub fn rooms(&self) -> impl Iterator<Item = RoomState<'_>> {
        self.rooms.iter().map(|it| {
            let content = it.content.content();
            let temperature = it.room.air_temperature();
            let air_flow = it.air.map(|it| self.air_heat.through_ducts(it));
            RoomState {
                id: &it.id,
                temperature,
                co2: content.co2,
                humidity: content.relative_humidity(temperature) * 100.0,
                people: it.people_there,
                heat_from_sun: it.heat_from_sun,
                air_flow: air_flow.unwrap_or_default() / LITRE_PER_SECOND,
                goods: it.goods.as_ref().map(Goods::temperature),
                water: it.content.water(),
                room: &it.room,
            }
        })
    }

    /// Every evaporator that cools air, with its frost.
    pub fn coils(&self) -> impl Iterator<Item = CoilState<'_>> {
        self.refrigeration.coils().map(|it| CoilState {
            id: &it.id,
            frost: it.frost().mass(),
            filled: it.frost().filled(),
            drained: it.frost().drained(),
            draining: it.frost().draining(),
            open: it.frost().open_share(),
        })
    }

    /// Every chilled beam.
    pub fn beams(&self) -> impl Iterator<Item = BeamState<'_>> {
        self.beams.iter().map(|it| BeamState {
            id: &it.id,
            surface: it.beam.coldest_surface(),
            heat_from_room: it.beam.heat_from_room(),
            condensed: it.beam.condensed(),
        })
    }

    /// Every display case.
    pub fn cases(&self) -> impl Iterator<Item = CaseState<'_>> {
        self.cases.iter().map(|it| CaseState {
            id: &it.id,
            air: it.case.air_temperature(),
            goods: it.case.warmest_goods(),
            limits: it.case.limits(),
            doors_open: it.case.doors_open(),
            blind: it.case.blind(),
            mist: it.case.mist(),
            water: it.case.water(),
            taken: it.case.exchange(),
        })
    }

    /// Every door that lets air through, in the order of the building.
    pub fn doors(&self) -> impl Iterator<Item = DoorState<'_>> {
        let doors = self.doorways.iter().filter(|it| it.has_door());
        doors.map(|it| DoorState {
            rooms: it.rooms.map(|room| &self.rooms[room].id),
            is_open: it.is_open(),
            air_flow: it.flow(),
            water: it.water(),
        })
    }

    /// Every place where a room is open to another one, in the order of the building.
    pub fn openings(&self) -> impl Iterator<Item = OpeningState<'_>> {
        let openings = self.doorways.iter().filter(|it| !it.has_door());
        openings.map(|it| {
            let rooms = it.rooms.map(|room| &self.rooms[room].id);
            let branch = BranchId::Opening {
                from: rooms[0].clone(),
                to: rooms[1].clone(),
            };
            OpeningState {
                rooms,
                air_flow: it.flow(),
                through: self.air.flow(&branch).unwrap_or_default(),
            }
        })
    }

    /// The doors of every entrance.
    pub fn entrances(&self) -> impl Iterator<Item = EntranceState<'_>> {
        self.entrances.iter().map(|it| EntranceState {
            id: &it.id,
            is_open: it.entrance.is_open(),
            passed: it.entrance.passed(),
            air_flow: it.entrance.flow(),
            heat: it.heat,
            water: it.water,
        })
    }

    /// The refrigerant circuits, with the state in every place.
    pub fn refrigerant_circuits(&self) -> &[refrigerant::Circuit] {
        self.refrigeration.circuits()
    }

    /// What passed through every duct, and every way of air through a part.
    pub fn air_passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        // Where a room is open to another one there is nothing to show it in: see `openings`.
        let passing = self.air_heat.passing();
        passing.filter(|(id, _)| !matches!(id, BranchId::Opening { .. }))
    }

    /// What passed through every pipe, and every way of water through a part.
    pub fn water_passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        self.water.passing()
    }

    /// What passed through every cable, breaker and meter.
    pub fn electricity_passing(
        &self,
    ) -> impl Iterator<Item = (&electric_network::PartId, electric_network::Flow)> {
        self.electricity.iter().flat_map(Electricity::passing)
    }

    /// One report for each part that holds or moves heat, and one for the air that
    /// enters and leaves the building.
    pub fn heat_reports(&self) -> Vec<HeatReport> {
        let mut reports: Vec<_> = self.rooms.iter().map(|it| it.room.heat_report()).collect();
        for RoomAtWork { id, goods, .. } in &self.rooms {
            reports.extend(
                goods
                    .iter()
                    .map(|it| it.heat_report(format!("{id}/{GOODS}"))),
            );
        }
        let wheels = self.wheels.iter();
        reports.extend(wheels.map(|it| it.wheel.heat_report(it.id.to_string())));
        let coils = self.coils.iter();
        reports.extend(coils.map(|it| it.coil.heat_report(it.id.to_string())));
        let exchangers = self.plate_exchangers.iter();
        reports.extend(exchangers.map(|it| it.exchanger.heat_report(it.id.to_string())));
        let radiators = self.radiators.iter();
        reports.extend(radiators.map(|it| it.radiator.heat_report(it.id.to_string())));
        let beams = self.beams.iter();
        reports.extend(beams.map(|it| it.beam.heat_report(it.id.to_string())));
        let cases = self.cases.iter();
        reports.extend(cases.flat_map(|it| it.case.heat_reports(&it.id.to_string())));
        reports.extend(self.water.heat_reports());
        reports.extend(self.refrigeration.heat_reports());
        let heaters = self.heaters.iter();
        reports.extend(heaters.map(|it| it.heater.heat_report(it.id.to_string())));
        let tanks = self.tanks.iter();
        reports.extend(tanks.map(|it| it.tank.heat_report(it.id.to_string())));
        let tanks = self.layered_tanks.iter();
        reports.extend(tanks.map(|it| it.tank.heat_report(it.id.to_string())));
        let boreholes = self.boreholes.iter();
        reports.extend(boreholes.map(|it| it.boreholes.heat_report(it.id.to_string())));
        let custom = self.custom.iter();
        reports.extend(custom.map(|it| it.part.heat_report(it.id.to_string())));
        reports.extend(self.electricity.iter().flat_map(Electricity::heat_reports));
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

/// A part whose physics a program calculates, for that program.
pub struct CustomPartNow<'a> {
    pub part: &'a Id,
    pub reaching: PartValues,
    /// The heat that does not add up, in W. Below zero, it came from nowhere.
    pub missing: Option<f64>,
}

/// The point of a room that says how many people work there.
pub fn people_in(room: &Id) -> PointId {
    let point = Id::try_from("people".to_owned()).expect("a valid id");
    PointId::new(room.clone(), point)
}

fn start_temperature(room: &model::Room) -> f64 {
    let mut settings = STARTS_AT.iter().filter_map(|it| room.settings.get(*it));
    match settings.next().map(|it| it.value) {
        Some(Value::Number(temperature)) => temperature,
        _ => START_TEMPERATURE,
    }
}

/// For each room, in the order of the building, itself and all rooms that are open to it, straight
/// or through others.
fn halls(building: &Building) -> Vec<Vec<usize>> {
    let rooms = building.rooms();
    let place = |id: &Id| rooms.iter().position(|it| it.id == *id).expect("checked");
    // The first room of the hall that each one belongs to.
    let mut first: Vec<_> = (0..rooms.len()).collect();
    for (here, room) in rooms.iter().enumerate() {
        for opening in &room.openings {
            let (one, other) = (first[here], first[place(&opening.to)]);
            for it in &mut first {
                if *it == one.max(other) {
                    *it = one.min(other);
                }
            }
        }
    }
    let all = |hall: &usize| (0..rooms.len()).filter(|it| first[*it] == *hall).collect();
    first.iter().map(all).collect()
}

/// What a tank in this room, or outside the modelled rooms, loses heat to.
fn around_tank(rooms: &[RoomAtWork], room: Option<usize>) -> Surroundings {
    room.map_or_else(Surroundings::default, |room| Surroundings {
        temperature: rooms[room].room.air_temperature(),
        side: Side::Part,
    })
}

/// What became of a part of a body, by its place in the lists of the plant.
enum InBody {
    /// Only a part of the air network, of the water network or of a refrigerant
    /// circuit.
    InAir,
    InWater,
    InRefrigerant,
    /// Only a part of the electrical network.
    InElectricity,
    Wheel(usize),
    Coil(usize),
    PlateExchanger,
    Radiator,
    Beam,
    Tank,
    Boreholes,
    Taps(usize),
    /// By its place in the list of the plant.
    Custom(usize),
    Heater(usize),
    /// The refrigeration has it, with the evaporator that it warms.
    DefrostHeater,
    Lamps(usize),
    Case(usize),
    /// Of the display case in the same equipment, as the next one.
    CaseLighting,
    NightBlind,
    Entrance(usize),
    /// By its place in the list of the refrigeration.
    Exchanger(usize),
}

#[derive(Default)]
struct Lists {
    wheels: Vec<WheelAtWork>,
    coils: Vec<CoilAtWork>,
    plate_exchangers: Vec<PlateExchangerAtWork>,
    district_heating: Vec<(BranchId, SupplyCurve)>,
    radiators: Vec<RadiatorAtWork>,
    beams: Vec<BeamAtWork>,
    heaters: Vec<HeaterAtWork>,
    tanks: Vec<TankAtWork>,
    layered_tanks: Vec<LayeredTankAtWork>,
    boreholes: Vec<BoreholesAtWork>,
    taps: Vec<TapsAtWork>,
    cases: Vec<CaseAtWork>,
    /// The power of the lighting of display cases, in W, by the id of their equipment.
    case_lighting: Vec<(Id, f64)>,
    entrances: Vec<EntranceAtWork>,
    /// By the id of their equipment.
    curtains: Vec<(Id, CurtainAtWork)>,
    custom: Vec<CustomAtWork>,
    lamps: Vec<LampsAtWork>,
    /// How many evaporators and condensers there are. The refrigeration has the list, in
    /// the same order.
    exchangers: usize,
}

impl Lists {
    fn add(&mut self, id: &PartId, built: Built, room: Option<usize>) -> InBody {
        let id = id.clone();
        match built.works {
            Works::Nothing if !built.air.is_empty() => InBody::InAir,
            Works::Nothing if !built.water.is_empty() => InBody::InWater,
            Works::Nothing if !built.electricity.is_empty() => InBody::InElectricity,
            Works::ElectricitySupply(_) => InBody::InElectricity,
            Works::Nothing => InBody::InRefrigerant,
            Works::DefrostHeater(_) => InBody::DefrostHeater,
            Works::NightBlind => InBody::NightBlind,
            Works::EntranceDoors(entrance) => {
                let room = room.expect("the building is checked");
                self.entrances.push(EntranceAtWork {
                    id,
                    entrance,
                    room,
                    hall: vec![room],
                    share: 1.0,
                    curtain: None,
                    heat: 0.0,
                    water: 0.0,
                });
                InBody::Entrance(self.entrances.len() - 1)
            }
            Works::AirCurtain {
                air_flow,
                holds_back,
            } => {
                let curtain = CurtainAtWork {
                    air: path_branch(&id, "air"),
                    air_flow,
                    holds_back,
                };
                self.curtains.push((id.equipment, curtain));
                InBody::InAir
            }
            Works::CaseLighting(power) => {
                self.case_lighting.push((id.equipment, power));
                InBody::CaseLighting
            }
            Works::Case { case, air_flow } => {
                self.cases.push(CaseAtWork {
                    air: path_branch(&id, "air"),
                    id,
                    case: *case,
                    air_flow,
                    room: room.expect("the building is checked"),
                });
                InBody::Case(self.cases.len() - 1)
            }
            Works::Exchanger { .. } => {
                self.exchangers += 1;
                InBody::Exchanger(self.exchangers - 1)
            }
            Works::Wheel(wheel) => {
                self.wheels.push(WheelAtWork {
                    id,
                    wheel: *wheel,
                    speed: 0.0,
                });
                InBody::Wheel(self.wheels.len() - 1)
            }
            Works::Coil(coil) => {
                let still = Water {
                    flow: 0.0,
                    temperature: START_TEMPERATURE,
                };
                self.coils.push(CoilAtWork {
                    water: path_branch(&id, "water"),
                    id,
                    coil: *coil,
                    water_in: still,
                    water_out: still,
                });
                InBody::Coil(self.coils.len() - 1)
            }
            Works::PlateExchanger(exchanger) => {
                self.plate_exchangers.push(PlateExchangerAtWork {
                    primary: path_branch(&id, "primary"),
                    secondary: path_branch(&id, "secondary"),
                    id,
                    exchanger: *exchanger,
                });
                InBody::PlateExchanger
            }
            Works::DistrictHeating(curve) => {
                self.district_heating
                    .push((path_branch(&id, "water"), curve));
                InBody::InWater
            }
            Works::Radiator(radiator) => {
                self.radiators.push(RadiatorAtWork {
                    water: path_branch(&id, "water"),
                    id,
                    radiator,
                    room: room.expect("the building is checked"),
                });
                InBody::Radiator
            }
            Works::ChilledBeam(beam) => {
                self.beams.push(BeamAtWork {
                    water: path_branch(&id, "water"),
                    air: path_branch(&id, "air"),
                    id,
                    beam,
                    room: room.expect("the building is checked"),
                });
                InBody::Beam
            }
            Works::Tank(tank) => {
                let ways = built.water.iter();
                self.tanks.push(TankAtWork {
                    water: ways.map(|(path, _)| path_branch(&id, path)).collect(),
                    id,
                    tank,
                    room,
                });
                InBody::Tank
            }
            Works::LayeredTank(tank) => {
                let ways = built.water.iter();
                let ways = ways.map(|(path, _)| (path_branch(&id, path), *path == UP));
                self.layered_tanks.push(LayeredTankAtWork {
                    water: ways.collect(),
                    id,
                    tank: *tank,
                    room,
                });
                InBody::Tank
            }
            Works::Boreholes(boreholes) => {
                self.boreholes.push(BoreholesAtWork {
                    water: path_branch(&id, "water"),
                    id,
                    boreholes: *boreholes,
                });
                InBody::Boreholes
            }
            Works::Taps(taps) => {
                let ways = built.water.iter();
                self.taps.push(TapsAtWork {
                    water: ways.map(|(path, _)| path_branch(&id, path)).collect(),
                    id,
                    taps,
                });
                InBody::Taps(self.taps.len() - 1)
            }
            Works::Custom(part) => {
                let has_air = !built.air.is_empty();
                let has_water = !built.water.is_empty();
                self.custom.push(CustomAtWork {
                    air: has_air.then(|| path_branch(&id, "air")),
                    water: has_water.then(|| path_branch(&id, "water")),
                    id,
                    part,
                    room,
                });
                InBody::Custom(self.custom.len() - 1)
            }
            Works::Lighting => self.add_lamps(Lamps::Lighting, room),
            Works::Sockets => self.add_lamps(Lamps::Sockets, room),
            Works::Heater(heater) => {
                let room = room.expect("the building is checked");
                self.heaters.push(HeaterAtWork { id, heater, room });
                InBody::Heater(self.heaters.len() - 1)
            }
        }
    }

    fn add_lamps(&mut self, kind: Lamps, room: Option<usize>) -> InBody {
        self.lamps.push(LampsAtWork {
            kind,
            room: room.expect("the building is checked"),
            powered_by: PoweredBy::default(),
            power: 0.0,
        });
        InBody::Lamps(self.lamps.len() - 1)
    }

    /// Fits every display case with the lighting of its equipment.
    fn light_cases(&mut self) {
        for (equipment, power) in &self.case_lighting {
            let mut cases = self.cases.iter_mut();
            let case = cases.find(|it| it.id.equipment == *equipment);
            case.expect("the type is checked").case.set_lighting(*power);
        }
    }

    /// Gives every entrance its air curtain and the hall whose people use it. `halls` has for each
    /// room all that are open to it.
    fn join_entrances(&mut self, halls: &[Vec<usize>]) {
        let rooms: Vec<_> = self.entrances.iter().map(|it| it.room).collect();
        for it in &mut self.entrances {
            it.hall.clone_from(&halls[it.room]);
            let in_hall = rooms.iter().filter(|room| it.hall.contains(room));
            it.share = 1.0 / in_hall.count() as f64;
            let mut curtains = self.curtains.iter();
            let curtain = curtains.find(|(equipment, _)| *equipment == it.id.equipment);
            it.curtain = curtain.map(|(_, curtain)| curtain.clone());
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
                it.water_in = old.water_in;
            }
        }
        for it in &mut self.plate_exchangers {
            let mut old = before.plate_exchangers.iter();
            if let Some(old) = old.find(|old| old.id == it.id) {
                it.exchanger.replace(&old.exchanger);
            }
        }
        for it in &mut self.radiators {
            if let Some(old) = before.radiators.iter().find(|old| old.id == it.id) {
                it.radiator.replace(&old.radiator);
            }
        }
        for it in &mut self.beams {
            if let Some(old) = before.beams.iter().find(|old| old.id == it.id) {
                it.beam.replace(&old.beam);
            }
        }
        for it in &mut self.tanks {
            if let Some(old) = before.tanks.iter().find(|old| old.id == it.id) {
                it.tank.replace(&old.tank);
            }
        }
        for it in &mut self.layered_tanks {
            let mut old = before.layered_tanks.iter();
            if let Some(old) = old.find(|old| old.id == it.id) {
                it.tank.replace(&old.tank);
            }
        }
        for it in &mut self.boreholes {
            if let Some(old) = before.boreholes.iter().find(|old| old.id == it.id) {
                it.boreholes.replace(&old.boreholes);
            }
        }
        for it in &mut self.taps {
            if let Some(old) = before.taps.iter().find(|old| old.id == it.id) {
                it.taps.replace(&old.taps);
            }
        }
        for it in &mut self.cases {
            if let Some(old) = before.cases.iter().find(|old| old.id == it.id) {
                it.case.replace(&old.case);
            }
        }
        for it in &mut self.entrances {
            if let Some(old) = before.entrances.iter().find(|old| old.id == it.id) {
                it.entrance.replace(&old.entrance);
                (it.heat, it.water) = (old.heat, old.water);
            }
        }
        for it in &mut self.custom {
            if let Some(old) = before.custom.iter().find(|old| old.id == it.id) {
                it.part.replace(&old.part);
            }
        }
    }
}
