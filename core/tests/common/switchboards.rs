//! The electrical network of a large building: a main switchboard, ten floor boards,
//! and twenty circuits on each of them.

use bsim_core::model::Id;
use bsim_core::model::connection::End;
use bsim_core::physics::electric_network::{
    Branch, Breaker, Cable, Curve, ElectricNetwork, Lighting, Load, LoadAt, Meter, Motor,
    MotorSize, NOMINAL_VOLTAGE, Part, PartId, Phase, Sockets, Supply, Wiring,
};

pub const BOARDS: usize = 10;
pub const CIRCUITS: usize = 20;

pub fn id(text: &str) -> Id {
    Id::try_from(text.to_owned()).expect("a valid id")
}

pub fn end(equipment: &str, port: &str) -> End {
    End {
        id: id(equipment),
        port: id(port),
    }
}

pub fn cable_id(name: &str) -> PartId {
    PartId::Cable(id(name))
}

pub fn part_id(equipment: &str, part: &str) -> PartId {
    PartId::Inside {
        equipment: id(equipment),
        part: id(part),
    }
}

pub fn branch(id: PartId, from: End, to: End, part: Part) -> Branch {
    Branch { id, from, to, part }
}

pub fn cable(length: f64, cross_section: f64, room: &str) -> Part {
    Part::Cable(Cable::new(length, cross_section).in_room(id(room)))
}

pub fn breaker(rating: f64, curve: Curve) -> Part {
    Part::Breaker(Breaker::new(rating, curve))
}

/// The load of a circuit.
pub fn load_id(board: usize, circuit: usize) -> PartId {
    part_id(&format!("load-{board}-{circuit}"), "load")
}

pub fn supply() -> Supply {
    Supply {
        at: end("supply", "out"),
        voltage: NOMINAL_VOLTAGE,
    }
}

/// Everything is on. The cables of each floor are in a room of its own, `room-0` and
/// up.
pub fn switchboards() -> ElectricNetwork {
    let mut branches = vec![branch(
        part_id("main-board", "meter"),
        end("supply", "out"),
        end("main-board", "bar"),
        Part::Meter(Meter::new()),
    )];
    let mut loads = Vec::new();
    for board in 0..BOARDS {
        let name = format!("board-{board}");
        let room = format!("room-{board}");
        branches.push(branch(
            part_id("main-board", &format!("breaker-{board}")),
            end("main-board", "bar"),
            end("main-board", &format!("out-{board}")),
            breaker(100.0, Curve::C),
        ));
        branches.push(branch(
            cable_id(&format!("cable-{board}")),
            end("main-board", &format!("out-{board}")),
            end(&name, "bar"),
            cable(20.0 + 5.0 * board as f64, 35.0, &room),
        ));
        for circuit in 0..CIRCUITS {
            let out = format!("out-{circuit}");
            let load = format!("load-{board}-{circuit}");
            branches.push(branch(
                part_id(&name, &format!("breaker-{circuit}")),
                end(&name, "bar"),
                end(&name, &out),
                breaker(16.0, Curve::C),
            ));
            branches.push(branch(
                cable_id(&format!("cable-{board}-{circuit}")),
                end(&name, &out),
                end(&load, "in"),
                cable(5.0 + circuit as f64, 2.5, &room),
            ));
            let (wiring, load) = circuit_load(circuit);
            loads.push(LoadAt {
                id: load_id(board, circuit),
                at: end(&format!("load-{board}-{circuit}"), "in"),
                wiring,
                load,
            });
        }
    }
    ElectricNetwork::new(supply(), branches, loads).expect("a tree")
}

/// A motor on every fifth circuit, and lighting and sockets on the others, more of
/// them on L1 than on L3.
fn circuit_load(circuit: usize) -> (Wiring, Load) {
    let phase = [
        Phase::L1,
        Phase::L2,
        Phase::L3,
        Phase::L1,
        Phase::L2,
        Phase::L1,
    ][circuit % 6];
    if circuit.is_multiple_of(5) {
        let mut motor = Motor::new(MotorSize {
            power: 2200.0,
            efficiency: 0.86,
            power_factor: 0.82,
        });
        motor.set_running(true);
        (Wiring::Three, Load::Motor(motor))
    } else if circuit.is_multiple_of(2) {
        let mut lighting = Lighting::new(800.0, 0.95);
        lighting.set_level(1.0);
        (Wiring::Single(phase), Load::Lighting(lighting))
    } else {
        let mut sockets = Sockets::new(0.9);
        sockets.set_power(1200.0);
        (Wiring::Single(phase), Load::Sockets(sockets))
    }
}
