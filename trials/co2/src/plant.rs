//! The plant: a circuit with two temperature levels, and its controller.
//!
//! ```text
//!  mt-1..4 -> recovery -> cooler -> boreholes -> hp-valve -> receiver
//!    ^                                                       |      |
//!    |<------------------------- flash-valve <-- gas --------+      | liquid
//!    |<-- mt-line <-- mt-evaporator <-- mt-valve <------------------+
//!    |<-- lt-1..3 <-- lt-line <-- lt-evaporator <-- lt-valve <------+
//! ```
//!
//! Everything in the circuit is a shared part of `bsim-core`. What is special to this plant is
//! only how the parts are joined, their sizes and the control.

use std::path::Path;
use std::sync::Arc;

use bsim_core::clock::STEP;
use bsim_core::model::Id;
use bsim_core::model::connection::End;
use bsim_core::physics::balance::{Balanced, HeatReport, Side};
use bsim_core::physics::refrigerant::{
    Around, Branch, BranchId, Circuit, Compressor, CompressorSize, ExpansionValve, HeatExchanger,
    HeatExchangerSize, KELVIN, Part, Pipe, Place, Receiver, Refrigerant, SECTIONS, State, Stream,
    Width,
};

use crate::control::Regulator;
use crate::store::Demand;

const BAR: f64 = 1e5;

// Table 1 of the paper.
const CHILLED_EVAPORATION: f64 = -10.0;
const FROZEN_EVAPORATION: f64 = -33.0;
/// K, of the gas that leaves the cabinets.
const SUPERHEAT: f64 = 14.0;
/// K, between the outdoor air and what condenses.
const APPROACH: f64 = 7.0;
/// °C, at least in the liquid before the high pressure valve.
const COLDEST_LIQUID: f64 = 10.0;
const CHILLED_EFFICIENCY: f64 = 0.70;
const FROZEN_EFFICIENCY: f64 = 0.63;

/// From figure 4, in Pa.
const RECEIVER_PRESSURE: f64 = 38.0 * BAR;

/// Assumption: the highest that the controller asks for to give more heat, in Pa. Figure 8 has
/// no more than about 80 bar.
const HIGHEST_FOR_HEAT: f64 = 95.0 * BAR;

/// °C. Assumption: the water comes back from the store as cold as in the plant before, the only
/// such number in the paper.
pub const HEATING_RETURN: f64 = 33.0;
/// °C. Assumption: usual for boreholes that are both cooled and warmed.
const BRINE: f64 = 8.0;
/// °C, around the pipes from the cabinets to the compressors. Assumption.
const STORE: f64 = 20.0;

/// The most water through the heat outlet and brine to the boreholes, in W/K: 2.4 kg/s.
const WATER: f64 = 10_000.0;
/// The most air through the outdoor cooler, in W/K: about 25 m³/s.
const OUTDOOR_AIR: f64 = 33_600.0;
/// The air in all cabinets, in W/K.
const CHILLED_AIR: f64 = 12_400.0;
const FROZEN_AIR: f64 = 2_750.0;
/// Around the pipes. It hardly cools down there.
const LINE_AIR: f64 = 5_000.0;

/// The cabinets with what is in them that follows their air, in J/K. Assumption.
const CHILLED_CABINETS: f64 = 5e6;
const FROZEN_CABINETS: f64 = 2e6;

const CHILLED_COMPRESSORS: usize = 4;
const FROZEN_COMPRESSORS: usize = 3;

fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

fn end(port: &str) -> End {
    End {
        id: id("plant"),
        port: id(port),
    }
}

fn part_id(part: &str) -> BranchId {
    BranchId::Inside {
        equipment: id("plant"),
        part: id(part),
        path: id("refrigerant"),
    }
}

/// The table of CO₂, as it ships with the program.
pub fn carbon_dioxide() -> Arc<Refrigerant> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../core/data/refrigerants/carbon-dioxide.json");
    let text = std::fs::read_to_string(path).expect("the table exists");
    Arc::new(Refrigerant::read(&text).expect("the table is right"))
}

/// Gives a pipe the warmth of the store around it. `conductance` is in W/K. The heat exchanger
/// is described by what it would do if the refrigerant boiled at -10 °C in it, with the air at
/// 0 °C.
fn warm_pipe(conductance: f64, volume: f64) -> HeatExchangerSize {
    let power = conductance * 10.0;
    HeatExchangerSize {
        around: Around::Air,
        power,
        capacity_flow: LINE_AIR,
        entering: 0.0,
        refrigerant: -10.0,
        // At the tiny flow that belongs to that power. It is about 0.1 bar at the real one.
        pressure_drop: 10.0,
        volume,
        metal_mass: 30.0,
        water_mass: 0.0,
    }
}

/// Heat to water, described by what it does with refrigerant that condenses at 10 °C.
fn to_water() -> HeatExchangerSize {
    HeatExchangerSize {
        around: Around::Water,
        power: 94_000.0,
        capacity_flow: WATER,
        entering: 0.0,
        refrigerant: 10.0,
        pressure_drop: 0.3 * BAR,
        volume: 0.015,
        metal_mass: 80.0,
        water_mass: 20.0,
    }
}

fn parts(refrigerant: &Refrigerant) -> Vec<Branch> {
    let branch = |name: &str, from: &str, to: &str, part: Part| Branch {
        id: part_id(name),
        from: end(from),
        to: end(to),
        part,
    };
    let exchanger = |size: HeatExchangerSize| {
        let exchanger = HeatExchanger::new(size, refrigerant, 10.0).expect("it can be built");
        Part::HeatExchanger(Box::new(exchanger))
    };
    let valve = |kvs| Part::ExpansionValve(ExpansionValve::new(Width::from_kvs(kvs)));
    let pipe = |length, diameter| Part::Pipe(Pipe::new(length, diameter));
    let evaporator = |power, air, boils, enters, volume, metal| {
        exchanger(HeatExchangerSize {
            around: Around::Air,
            power,
            capacity_flow: air,
            entering: enters,
            refrigerant: boils,
            pressure_drop: 0.2 * BAR,
            volume,
            metal_mass: metal,
            water_mass: 0.0,
        })
    };
    let cooler = HeatExchangerSize {
        around: Around::Air,
        power: 200_000.0,
        capacity_flow: OUTDOOR_AIR,
        entering: 10.0 - APPROACH,
        refrigerant: 10.0,
        pressure_drop: 0.5 * BAR,
        volume: 0.08,
        metal_mass: 400.0,
        water_mass: 0.0,
    };
    let mut branches = vec![
        branch("discharge-pipe", "discharge", "hot", pipe(10.0, 0.035)),
        branch("recovery", "hot", "recovered", exchanger(to_water())),
        branch("cooler", "recovered", "cooled", exchanger(cooler)),
        branch("boreholes", "cooled", "subcooled", exchanger(to_water())),
        branch("hp-valve", "subcooled", "receiver", valve(2.0)),
        branch(
            "receiver",
            "receiver",
            "liquid",
            Part::Receiver(Receiver {
                volume: 0.25,
                charge: 120.0,
            }),
        ),
        branch("gas-outlet", "receiver", "gas", Part::GasOutlet),
        branch("flash-valve", "gas", "suction", valve(1.5)),
        branch("liquid-pipe", "liquid", "liquid-far", pipe(20.0, 0.028)),
        branch("mt-valve", "liquid-far", "mt-cold", valve(1.0)),
        branch(
            "mt-evaporator",
            "mt-cold",
            "mt-gas",
            evaporator(
                130_000.0,
                CHILLED_AIR,
                CHILLED_EVAPORATION,
                5.0,
                0.06,
                600.0,
            ),
        ),
        branch(
            "mt-line",
            "mt-gas",
            "mt-far",
            exchanger(warm_pipe(170.0, 0.02)),
        ),
        branch("mt-header", "mt-far", "suction", pipe(20.0, 0.08)),
        branch("lt-valve", "liquid-far", "lt-cold", valve(0.15)),
        branch(
            "lt-evaporator",
            "lt-cold",
            "lt-gas",
            evaporator(25_000.0, FROZEN_AIR, FROZEN_EVAPORATION, -20.0, 0.02, 150.0),
        ),
        branch(
            "lt-line",
            "lt-gas",
            "lt-far",
            exchanger(warm_pipe(18.5, 0.01)),
        ),
        branch("lt-header", "lt-far", "lt-suction", pipe(15.0, 0.06)),
        branch("lt-discharge", "lt-hot", "suction", pipe(10.0, 0.028)),
    ];
    let mut racks = |prefix: &str, count, from, to, displacement, efficiency| {
        for number in 1..=count {
            let compressor = Compressor::new(CompressorSize {
                displacement,
                clearance: 0.04,
                efficiency,
            });
            let name = format!("{prefix}-{number}");
            branches.push(branch(&name, from, to, Part::Compressor(compressor)));
        }
    };
    racks(
        "mt",
        CHILLED_COMPRESSORS,
        "suction",
        "discharge",
        0.0048,
        CHILLED_EFFICIENCY,
    );
    racks(
        "lt",
        FROZEN_COMPRESSORS,
        "lt-suction",
        "lt-hot",
        0.0014,
        FROZEN_EFFICIENCY,
    );
    branches
}

struct Controller {
    chilled_rack: Regulator,
    frozen_rack: Regulator,
    high_pressure: Regulator,
    receiver: Regulator,
    chilled_valve: Regulator,
    frozen_valve: Regulator,
    fans: Regulator,
    heat: Regulator,
    boreholes: Regulator,
}

impl Controller {
    fn new() -> Self {
        let share = (0.0, 1.0);
        Self {
            // Bar.
            chilled_rack: Regulator::new(0.1, 40.0, share, 0.0),
            frozen_rack: Regulator::new(0.2, 40.0, share, 0.0),
            high_pressure: Regulator::new(0.01, 60.0, (0.005, 1.0), 0.1),
            receiver: Regulator::new(0.05, 60.0, share, 0.0),
            // K.
            chilled_valve: Regulator::new(0.01, 400.0, (0.02, 1.0), 0.1),
            frozen_valve: Regulator::new(0.01, 400.0, (0.02, 1.0), 0.1),
            // At 0 the refrigerant goes past the cooler, as the paper describes.
            fans: Regulator::new(0.01, 120.0, share, 0.1),
            // kW. Below 1 it is the share of the water, and above that the pressure rises.
            heat: Regulator::new(-0.0005, 10.0, (0.0, 2.0), 0.0),
            boreholes: Regulator::new(-0.0005, 10.0, share, 0.0),
        }
    }
}

/// What the plant did in a step, or on average over many.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flows {
    /// Electricity, in W.
    pub chilled_power: f64,
    pub frozen_power: f64,
    /// Heat out of the plant, in W.
    pub recovered: f64,
    pub to_outdoors: f64,
    pub to_boreholes: f64,
    /// Heat into it, in W.
    pub chilled: f64,
    pub frozen: f64,
    pub to_pipes: f64,
}

pub struct Plant {
    pub circuit: Circuit,
    controller: Controller,
    /// The air in the cabinets, in °C.
    pub chilled_air: f64,
    pub frozen_air: f64,
    /// What the controller holds the high pressure at, in Pa.
    pub wanted_pressure: f64,
    /// Of the water from the store, in °C.
    heating_return: f64,
    demand: Demand,
    pub flows: Flows,
    chilled_boils: f64,
    frozen_boils: f64,
}

impl Plant {
    /// It stands still, and starts with the first step.
    pub fn new(refrigerant: &Arc<Refrigerant>, demand: Demand, heating_return: f64) -> Self {
        let boils = |it| refrigerant.boiling_pressure(it).expect("in the table");
        Self {
            circuit: Circuit::new(Arc::clone(refrigerant), parts(refrigerant), 10.0),
            controller: Controller::new(),
            chilled_air: 5.0,
            frozen_air: -18.0,
            wanted_pressure: boils(COLDEST_LIQUID),
            heating_return,
            demand,
            flows: Flows::default(),
            chilled_boils: boils(CHILLED_EVAPORATION),
            frozen_boils: boils(FROZEN_EVAPORATION),
        }
    }

    /// Where parts meet.
    pub fn state(&self, port: &str) -> &State {
        let place = Place::Between(end(port));
        self.circuit.state(&place).expect("the place exists")
    }

    pub fn receiver(&self) -> &State {
        let place = Place::Inside(part_id("receiver"), 0);
        self.circuit.state(&place).expect("the place exists")
    }

    /// The share of the receiver that is liquid.
    pub fn liquid_level(&self) -> f64 {
        let state = self.receiver();
        let near = self.circuit.refrigerant().saturation(state.pressure);
        (1.0 - state.gas_share) * near.liquid_volume / state.volume
    }

    /// The high pressure without any heat for the store: what condenses is `APPROACH` warmer
    /// than the outdoor air. When that comes close to the critical temperature, a rule for the
    /// best pressure takes over: equation 5 of the paper, from S. Sawalha.
    pub fn floating_pressure(refrigerant: &Refrigerant, outdoor: f64) -> f64 {
        let leaves = (outdoor + APPROACH).max(COLDEST_LIQUID);
        let best = (2.7 * leaves - 6.1) * BAR;
        let condenses = refrigerant.boiling_pressure(leaves);
        condenses.map_or(best, |it| it.max(best))
    }

    fn superheat(&self, evaporator: &str) -> f64 {
        let place = Place::Inside(part_id(evaporator), SECTIONS - 1);
        let state = self.circuit.state(&place).expect("the place exists");
        let boils = self.circuit.refrigerant().saturation(state.pressure);
        state.temperature - boils.temperature
    }

    fn set_opening(&mut self, valve: &str, opening: f64) {
        match self.circuit.part_mut(&part_id(valve)) {
            Some(Part::ExpansionValve(it)) => it.set_opening(opening),
            other => panic!("{valve} is {other:?}"),
        }
    }

    /// The compressors of a rack start one after the other. `load` is a share of the whole rack.
    fn set_rack(&mut self, prefix: &str, count: usize, load: f64) {
        for index in 0..count {
            let speed = load * count as f64 - index as f64;
            match self
                .circuit
                .part_mut(&part_id(&format!("{prefix}-{}", index + 1)))
            {
                Some(Part::Compressor(it)) => it.set_speed(speed),
                other => panic!("{prefix} is {other:?}"),
            }
        }
    }

    fn power_of(&self, prefix: &str, count: usize) -> f64 {
        let ids = (1..=count).map(|it| part_id(&format!("{prefix}-{it}")));
        ids.map(|it| self.circuit.power_of(&it).expect("it exists"))
            .sum()
    }

    /// Lets a stream pass, and returns the heat that it gives to the refrigerant, in W.
    fn pass(&mut self, part: &str, capacity_flow: f64, temperature: f64) -> f64 {
        let stream = Stream {
            capacity_flow,
            temperature,
        };
        let leaving = self.circuit.pass(&part_id(part), stream);
        capacity_flow * (temperature - leaving)
    }

    /// Moves one step of the clock.
    pub fn step(&mut self, demand: Demand) {
        let seconds = STEP.as_secs_f64();
        self.demand = demand;

        // Measure.
        let suction = self.state("suction").pressure;
        let frozen_suction = self.state("lt-suction").pressure;
        let high = self.state("subcooled").pressure;
        let liquid = self.state("subcooled").temperature;
        let before_boreholes = self.state("cooled").temperature;
        let receiver = self.receiver().pressure;
        let (chilled_superheat, frozen_superheat) = (
            self.superheat("mt-evaporator"),
            self.superheat("lt-evaporator"),
        );
        let last = self.flows;

        // Decide.
        let it = &mut self.controller;
        let chilled_load = it
            .chilled_rack
            .follow((suction - self.chilled_boils) / BAR, seconds);
        let frozen_load = it
            .frozen_rack
            .follow((frozen_suction - self.frozen_boils) / BAR, seconds);
        let missing = (last.recovered - demand.heat) / 1000.0;
        let heat = it.heat.follow(missing, seconds);
        let floating = Self::floating_pressure(self.circuit.refrigerant(), demand.outdoor);
        let raise = (heat - 1.0).max(0.0) * (HIGHEST_FOR_HEAT - floating).max(0.0);
        self.wanted_pressure = floating + raise;
        let hp_valve = it
            .high_pressure
            .follow((high - self.wanted_pressure) / BAR, seconds);
        let flash_valve = it
            .receiver
            .follow((receiver - RECEIVER_PRESSURE) / BAR, seconds);
        let chilled_valve = it
            .chilled_valve
            .follow(chilled_superheat - SUPERHEAT, seconds);
        let frozen_valve = it
            .frozen_valve
            .follow(frozen_superheat - SUPERHEAT, seconds);
        let fans = it.fans.follow(liquid - COLDEST_LIQUID, seconds);
        let to_boreholes = (last.to_boreholes - demand.boreholes) / 1000.0;
        // Never to warm refrigerant that is already colder than the ground.
        let brine = if before_boreholes > BRINE + 1.0 {
            it.boreholes.follow(to_boreholes, seconds)
        } else {
            0.0
        };

        // Act.
        self.set_rack("mt", CHILLED_COMPRESSORS, chilled_load);
        self.set_rack("lt", FROZEN_COMPRESSORS, frozen_load);
        self.set_opening("hp-valve", hp_valve);
        self.set_opening("flash-valve", flash_valve);
        self.set_opening("mt-valve", chilled_valve);
        self.set_opening("lt-valve", frozen_valve);

        let mut flows = Flows {
            chilled: self.pass("mt-evaporator", CHILLED_AIR, self.chilled_air),
            frozen: self.pass("lt-evaporator", FROZEN_AIR, self.frozen_air),
            to_pipes: self.pass("mt-line", LINE_AIR, STORE) + self.pass("lt-line", LINE_AIR, STORE),
            recovered: -self.pass("recovery", WATER * heat.min(1.0), self.heating_return),
            to_outdoors: -self.pass("cooler", OUTDOOR_AIR * fans, demand.outdoor),
            to_boreholes: -self.pass("boreholes", WATER * brine, BRINE),
            ..Flows::default()
        };
        self.circuit.step();
        flows.chilled_power = self.power_of("mt", CHILLED_COMPRESSORS);
        flows.frozen_power = self.power_of("lt", FROZEN_COMPRESSORS);
        self.flows = flows;
        self.chilled_air += (demand.chilled - flows.chilled) * seconds / CHILLED_CABINETS;
        self.frozen_air += (demand.frozen - flows.frozen) * seconds / FROZEN_CABINETS;
    }

    /// What is impossible in the present state, if anything is.
    pub fn problem(&self) -> Option<String> {
        let (lowest, highest) = self.circuit.refrigerant().pressures();
        for (place, state) in self.circuit.states() {
            let numbers = [state.pressure, state.enthalpy, state.temperature];
            let is_right = numbers.iter().all(|it| it.is_finite())
                && (lowest..=highest).contains(&state.pressure)
                && state.volume > 0.0
                && state.temperature > -KELVIN;
            if !is_right {
                return Some(format!("{place:?}: {state:?}"));
            }
        }
        if !self.circuit.is_in_table() {
            return Some("refrigerant is outside the table".to_owned());
        }
        None
    }
}

impl Flows {
    pub fn add(&mut self, other: &Self, share: f64) {
        for (sum, value) in [
            (&mut self.chilled_power, other.chilled_power),
            (&mut self.frozen_power, other.frozen_power),
            (&mut self.recovered, other.recovered),
            (&mut self.to_outdoors, other.to_outdoors),
            (&mut self.to_boreholes, other.to_boreholes),
            (&mut self.chilled, other.chilled),
            (&mut self.frozen, other.frozen),
            (&mut self.to_pipes, other.to_pipes),
        ] {
            *sum += value * share;
        }
    }
}

/// For the check of the heat balance in `bsim-core`: the circuit, the cabinets, and what is
/// around the other heat exchangers.
impl Balanced for Plant {
    fn heat_reports(&self) -> Vec<HeatReport> {
        let Flows {
            recovered,
            to_outdoors,
            to_boreholes,
            chilled,
            frozen,
            to_pipes,
            ..
        } = self.flows;
        let stored = CHILLED_CABINETS * self.chilled_air + FROZEN_CABINETS * self.frozen_air;
        vec![
            self.circuit.heat_report("circuit"),
            HeatReport::new("cabinets", stored)
                .heat_in(Side::Outside, self.demand.chilled)
                .heat_in(Side::Outside, self.demand.frozen)
                .heat_out(Side::Part, chilled)
                .heat_out(Side::Part, frozen),
            HeatReport::new("surroundings", 0.0)
                .heat_in(Side::Outside, to_pipes)
                .heat_out(Side::Part, to_pipes)
                .heat_in(Side::Part, recovered + to_outdoors + to_boreholes)
                .heat_out(Side::Outside, recovered + to_outdoors + to_boreholes),
        ]
    }
}
