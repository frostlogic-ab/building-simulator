//! Pressure and flow of the air, solved across the whole building in every step.
//!
//! Air flows in branches that meet in junctions. The ducts come from the air
//! connections of the building, and the parts inside the equipment from the
//! equipment itself. A junction is a port of a piece of equipment, a place inside
//! it, a room or the outdoors. All pressures are compared with the outdoors.
//!
//! Rooms that are open to each other are joined there, so that air which is blown into one part
//! of a hall can leave from another. What flows both ways at once is not seen here: see
//! [`super::room::Doorway`].
//!
//! In each step, set the speed of the fans and the position of the dampers, call
//! [`AirNetwork::step`], and read the flows. Air weighs the same at all
//! temperatures here, so warm air does not rise by itself.

mod parts;

pub use super::network::losses::Drive;
pub use super::network::{BranchId, Outcome};
pub use parts::{AirTerminal, ClothDuct, Damper, Duct, Fan, FanSize, Filter, Part, Resistance};

use super::media::AIR_DENSITY;
use super::network::{self, Network, state_name};
use crate::model::connection::{Connection, End, Medium};
use crate::model::moment::{Owner, Restoring, SavedMoment};
use crate::model::values::Value;
use crate::model::{Building, OUTDOOR};

/// A flow of 1 l/s, in kg/s.
pub const LITRE_PER_SECOND: f64 = AIR_DENSITY / 1000.0;

/// A part between two junctions.
pub type Branch = network::Branch<Part>;

/// All air in the building that is joined, or that can be.
#[derive(Clone, Debug, Default)]
pub struct AirNetwork {
    network: Network<Part>,
}

impl AirNetwork {
    /// The parts inside the equipment, without any ducts between them.
    ///
    /// # Panics
    /// If two parts have the same id, or if one has the id of a duct.
    pub fn new(inside: Vec<Branch>) -> Self {
        Self {
            network: Network::new(inside, is_outdoors),
        }
    }

    /// Joins the parts with the air connections of `building`, and its rooms with each other
    /// where they are open, instead of those there were before. The parts inside the equipment stay as they are.
    pub fn connect(&mut self, building: &Building) {
        let connections = building.connections().iter();
        let ducts = connections.filter(|it| it.medium == Medium::Air);
        let ducts = ducts.map(|it| duct(building, it));
        let joined = ducts.chain(openings(building)).collect();
        self.network.connect(joined, is_outdoors);
    }

    /// Continues from `old`, the network before a change of the building. A fan
    /// that was there keeps its speed and temperature, also with another size.
    pub fn continue_from(&mut self, old: &Self) {
        for branch in self.network.branches_mut() {
            if let (Part::Fan(fan), Some(Part::Fan(old))) = (&mut branch.part, old.part(&branch.id))
            {
                fan.replace(old);
            }
        }
        self.network.start_from(&old.network);
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for branch in self.network.branches() {
            if let Part::Fan(fan) = &branch.part {
                moment.put(Owner::from(&branch.id), state_name(&branch.id), fan);
            }
        }
        self.network.save_in("air", moment);
    }

    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for branch in self.network.branches_mut() {
            if let Part::Fan(fan) = &mut branch.part {
                saved.restore(Owner::from(&branch.id), &state_name(&branch.id), fan);
            }
        }
        self.network.restore_from("air", saved);
    }

    /// Finds the pressures and flows for the present speeds and positions. It
    /// starts from the last ones, or from still air after a change of the network.
    pub fn step(&mut self) -> Outcome {
        // Also a closed damper leaks.
        self.network.solve(|_| false, Part::loss)
    }

    /// Every branch with its flow from start to end, in kg/s. Below zero, the air
    /// flows the other way.
    pub fn flows(&self) -> impl Iterator<Item = (&Branch, f64)> {
        self.network.flows()
    }

    /// The flow in one branch, in kg/s.
    pub fn flow(&self, id: &BranchId) -> Option<f64> {
        self.network.flow(id)
    }

    /// Where a branch starts and ends.
    pub fn ends(&self, id: &BranchId) -> Option<(End, End)> {
        self.network.ends(id)
    }

    /// The pressure in a junction, in Pa above the outdoors. Without a way to the
    /// outdoors, only differences between pressures mean something.
    pub fn pressure(&self, junction: &End) -> Option<f64> {
        let index = self.network.find_junction(junction)?;
        Some(self.network.solver().pressures()[index])
    }

    /// The pressure that is lost from the start of a branch to its end, in Pa.
    /// Below zero, it is a fan that gives pressure.
    pub fn pressure_drop(&self, id: &BranchId) -> Option<f64> {
        self.network.pressure_drop(id)
    }

    pub fn part(&self, id: &BranchId) -> Option<&Part> {
        self.network.part(id)
    }

    /// To set a speed or a position, or to put in another size.
    pub fn part_mut(&mut self, id: &BranchId) -> Option<&mut Part> {
        self.network.part_mut(id)
    }
}

fn is_outdoors(junction: &End) -> bool {
    junction.id.as_str() == OUTDOOR
}

/// The duct of an air connection. It has an air terminal where it ends in a room
/// or outdoors.
fn duct(building: &Building, connection: &Connection) -> Branch {
    let metres = |size: &str| match connection.sizes[size].value {
        Value::Number(number) => number,
        Value::Switch(_) => unreachable!("the building is checked"),
    };
    let mut duct = Duct::new(metres("length"), metres("diameter") / 1000.0);
    for end in [&connection.from, &connection.to] {
        let is_room = building.rooms().iter().any(|room| room.id == end.id);
        if is_room || end.id.as_str() == OUTDOOR {
            duct = duct.with_terminal();
        }
    }
    Branch {
        id: BranchId::Connection(connection.id.clone()),
        from: connection.from.clone(),
        to: connection.to.clone(),
        part: Part::Duct(duct),
    }
}

/// How fast the air moves through an opening when that takes [`OPENING_PRESSURE`], in m/s. A real
/// one takes even less. It must be enough for the solver, and is far less than any duct takes.
const OPENING_VELOCITY: f64 = 0.1;
/// In Pa.
const OPENING_PRESSURE: f64 = 0.1;

/// Every place where a room is open to another one.
fn openings(building: &Building) -> impl Iterator<Item = Branch> {
    building.rooms().iter().flat_map(|room| {
        room.openings.iter().map(|it| {
            let free = it.width_m * it.height_m * (1.0 - it.held_back).max(0.01);
            let flow = free * OPENING_VELOCITY * AIR_DENSITY;
            Branch {
                id: BranchId::Opening {
                    from: room.id.clone(),
                    to: it.to.clone(),
                },
                from: End::air_of(&room.id),
                to: End::air_of(&it.to),
                part: Part::Resistance(Resistance::new(flow, OPENING_PRESSURE)),
            }
        })
    })
}
