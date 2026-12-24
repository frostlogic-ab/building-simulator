//! A heating circuit as in a building with many radiators: a heat source, a pump, an
//! expansion vessel, and loads side by side along two mains.

use bsim_core::model::Id;
use bsim_core::model::connection::End;
use bsim_core::physics::heat_source::HeatSource;
use bsim_core::physics::valve::{BalancingValve, ControlValve, FlowCoefficient, ShutOffValve};
use bsim_core::physics::water_network::{
    Branch, BranchId, Exchanger, ExpansionVessel, Part, Pipe, Pump, PumpSize, Valve, ValveKind,
    VesselSize, WaterNetwork,
};

/// What each load is built for, in kg/s: about 1 kW at 55/45 °C.
pub const LOAD_FLOW: f64 = 0.024;
/// In °C.
pub const START: f64 = 20.0;

pub fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

pub fn part_id(part: &str) -> BranchId {
    BranchId::Inside {
        equipment: id("circuit"),
        part: id(part),
        path: id("water"),
    }
}

pub fn place(name: &str) -> End {
    End {
        id: id("circuit"),
        port: id(name),
    }
}

pub fn branch(name: &str, from: &str, to: &str, part: Part) -> Branch {
    Branch {
        id: part_id(name),
        from: place(from),
        to: place(to),
        part,
    }
}

/// Of a valve that takes `pressure` Pa at `flow` kg/s when it is open.
pub fn control_valve(flow: f64, pressure: f64) -> Part {
    let open = FlowCoefficient::at(flow, pressure);
    Part::Valve(Valve::new(ValveKind::Control(ControlValve { open })))
}

pub fn hand_valve(flow: f64, pressure: f64) -> Part {
    let open = FlowCoefficient::at(flow, pressure);
    Part::Valve(Valve::new(ValveKind::ShutOff(ShutOffValve { open })))
}

pub fn balancing_valve(flow: f64, pressure: f64) -> Part {
    let open = FlowCoefficient::at(flow, pressure);
    Part::Valve(Valve::new(ValveKind::Balancing(BalancingValve { open })))
}

/// `length` in m and `diameter` in mm.
pub fn pipe(length: f64, diameter: f64) -> Part {
    Part::Pipe(Pipe::new(length, diameter / 1000.0, START))
}

/// At full speed.
pub fn pump(flow: f64, pressure: f64) -> Part {
    let size = PumpSize {
        flow,
        pressure,
        efficiency: 0.4,
    };
    let mut pump = Pump::new(size, START);
    pump.set_speed(1.0);
    Part::Pump(pump)
}

pub fn exchanger(flow: f64, pressure: f64, water: f64) -> Part {
    let path = FlowCoefficient::at(flow, pressure);
    Part::Exchanger(Exchanger::new(path, water, START))
}

pub fn heat_source(temperature: f64, pressure: f64) -> Part {
    Part::HeatSource(HeatSource::new(temperature, pressure))
}

/// It holds 100 kPa.
pub fn vessel(volume: f64) -> Part {
    let size = VesselSize {
        volume,
        pre_charge: 50_000.0,
        pressure: 100_000.0,
    };
    Part::ExpansionVessel(ExpansionVessel::new(size).expect("a possible vessel"))
}

pub fn valve_name(load: usize) -> String {
    format!("valve-{load}")
}

/// A circuit of `5 · loads + 5` branches, where everything is open and runs.
pub fn heating_network(loads: usize) -> WaterNetwork {
    let total = loads as f64 * LOAD_FLOW;
    let mut branches = vec![
        branch(
            "source",
            "return-0",
            "after-source",
            heat_source(55.0, 10_000.0),
        ),
        branch(
            "shut-off",
            "after-source",
            "before-pump",
            hand_valve(total, 1000.0),
        ),
        branch("pump", "before-pump", "after-pump", pump(total, 40_000.0)),
        branch("riser", "after-pump", "supply-0", pipe(10.0, 50.0)),
        branch("vessel", "return-0", "inside-vessel", vessel(0.05)),
    ];
    for load in 0..loads {
        let name = |what: &str, number: usize| format!("{what}-{number}");
        let mut add = |what: &str, from: String, to: String, part| {
            branches.push(branch(&name(what, load), &from, &to, part));
        };
        // Narrower the fewer loads are left.
        let left = (loads - load) as f64 / loads as f64;
        let main = 12.0 + 38.0 * left.sqrt();
        add(
            "supply-main",
            name("supply", load),
            name("supply", load + 1),
            pipe(3.0, main),
        );
        add(
            "return-main",
            name("return", load + 1),
            name("return", load),
            pipe(3.0, main),
        );
        add(
            "valve",
            name("supply", load + 1),
            name("before-load", load),
            control_valve(LOAD_FLOW, 5000.0),
        );
        add(
            "load",
            name("before-load", load),
            name("after-load", load),
            exchanger(LOAD_FLOW, 1000.0, 5.0),
        );
        add(
            "balancing",
            name("after-load", load),
            name("return", load + 1),
            balancing_valve(LOAD_FLOW, 3000.0),
        );
    }
    WaterNetwork::new(branches, START)
}

/// Sets the opening of a valve, from 0 to 1.
pub fn set_valve(network: &mut WaterNetwork, name: &str, opening: f64) {
    match network.part_mut(&part_id(name)) {
        Some(Part::Valve(valve)) => valve.set_opening(opening),
        other => panic!("{name} is {other:?}"),
    }
}

/// Sets the pump, as a share of full speed.
pub fn set_pump(network: &mut WaterNetwork, speed: f64) {
    match network.part_mut(&part_id("pump")) {
        Some(Part::Pump(pump)) => pump.set_speed(speed),
        other => panic!("the pump is {other:?}"),
    }
}
