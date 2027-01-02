//! The temperature of the air on its way through the air network, and the moisture and
//! CO₂ that it carries.
//!
//! In each step the air is followed from the rooms and the outdoors, in the
//! direction that it flows. Where flows meet, they mix. Fans, wheels, coils,
//! evaporators and condensers change its temperature, and everything else leaves it as it is.
//! Nothing but the mixing and cold metal in wheels, coils and evaporators change its moisture,
//! and only the mixing its CO₂.
//!
//! Air that stands still in a duct takes the temperature of the room or the
//! outdoors at its end. Inside the equipment it keeps the temperature it had.
//!
//! Air that flows backwards through a wheel or a coil is treated as if it flowed
//! forwards. Its heat adds up, but the efficiency is that of the normal direction.

use super::custom::CustomAtWork;
use super::parts::PartId;
use super::refrigeration::Refrigeration;
use crate::model::connection::End;
use crate::model::moment::{Owner, Restoring, SavedMoment};
use crate::physics::air_content::Content;
use crate::physics::air_network::{AirNetwork, BranchId, Part};
use crate::physics::coil::Coil;
use crate::physics::custom;
use crate::physics::media::{Air, Water};
use crate::physics::network::Passing;
use crate::physics::wheel::Wheel;

/// Air that flows slower than this stands still, in kg/s. It is about 1 ml/s, which
/// carries far less than 0.1 W.
const STILL: f64 = 1e-6;

/// A wheel in a building.
pub struct WheelAtWork {
    pub id: PartId,
    pub wheel: Wheel,
    /// The share of full speed.
    pub speed: f64,
}

/// A coil in a building.
pub struct CoilAtWork {
    pub id: PartId,
    pub coil: Coil,
    /// Its tubes in the water network.
    pub water: BranchId,
    pub water_in: Water,
    pub water_out: Water,
}

/// The air in every place that it passes.
pub struct AirHeat {
    /// Sorted by their place.
    junctions: Vec<Junction>,
    /// In the order of the branches in the network.
    routes: Vec<Route>,
}

struct Junction {
    place: End,
    /// In °C.
    temperature: f64,
    content: Content,
    /// A room or the outdoors. Its temperature and content do not follow from the air
    /// that arrives in the same step.
    is_space: bool,

    // The present step.
    is_known: bool,
    /// How many branches have yet to bring their air here.
    waiting: usize,
    arrived: Vec<(Air, Content)>,
    /// kg/s.
    left: f64,
}

/// A branch of the network.
struct Route {
    id: BranchId,
    from: usize,
    to: usize,
    passes: Passes,

    // The present step.
    flow: f64,
    is_done: bool,
}

/// What changes the temperature on the way.
#[derive(Clone, Copy, PartialEq)]
pub enum Passes {
    Nothing,
    Fan,
    /// By their place in the lists that [`AirHeat::step`] gets.
    WheelSupply(usize),
    WheelExtract(usize),
    Coil(usize),
    /// An evaporator or a condenser, by its place in the [`Refrigeration`].
    Refrigerant(usize),
    /// A part whose physics a program calculates.
    Custom(usize),
}

impl AirHeat {
    /// Follows the air in `network`, where everything has `temperature` and `content`
    /// at first.
    pub fn new(
        network: &AirNetwork,
        temperature: f64,
        content: Content,
        is_space: impl Fn(&End) -> bool,
        passes: impl Fn(&BranchId) -> Passes,
    ) -> Self {
        let branches = || network.flows().map(|(branch, _)| branch);
        let mut places: Vec<_> = branches().flat_map(|it| [&it.from, &it.to]).collect();
        places.sort();
        places.dedup();
        let place = |end: &End| places.binary_search(&end).expect("every end is there");
        let routes = branches().map(|it| Route {
            id: it.id.clone(),
            from: place(&it.from),
            to: place(&it.to),
            passes: passes(&it.id),
            flow: 0.0,
            is_done: false,
        });
        let routes = routes.collect();
        let junctions = places.into_iter().map(|place| Junction {
            place: place.clone(),
            temperature,
            content,
            is_space: is_space(place),
            is_known: false,
            waiting: 0,
            arrived: Vec::new(),
            left: 0.0,
        });
        Self {
            junctions: junctions.collect(),
            routes,
        }
    }

    /// Continues from `old`, the air before a change of the building. The air in
    /// each place that was there keeps its temperature and content.
    pub fn continue_from(&mut self, old: &Self) {
        for junction in &mut self.junctions {
            if let Some(index) = old.find(&junction.place) {
                let old = &old.junctions[index];
                junction.temperature = old.temperature;
                junction.content = old.content;
                junction.arrived.clone_from(&old.arrived);
                junction.left = old.left;
            }
        }
        // What passed in the last step stays true until the next one.
        for route in &mut self.routes {
            if let Some(old) = old.routes.iter().find(|old| old.id == route.id) {
                route.flow = old.flow;
            }
        }
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for junction in &self.junctions {
            let (owner, place) = (Owner::from(&junction.place), &junction.place);
            moment.put_value(owner, name_of(place), &junction.temperature);
            moment.put_value(owner, name_of_content(place), &junction.content);
        }
    }

    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for junction in &mut self.junctions {
            let place = &junction.place;
            if let Some(temperature) = saved.read(Owner::from(place), &name_of(place)) {
                junction.temperature = temperature;
            }
            if let Some(content) = saved.read(Owner::from(place), &name_of_content(place)) {
                junction.content = content;
            }
        }
    }

    /// The number of a place, for the functions below. `None` when no air can
    /// pass there.
    pub fn find(&self, place: &End) -> Option<usize> {
        self.junctions
            .binary_search_by(|it| it.place.cmp(place))
            .ok()
    }

    /// In °C.
    pub fn temperature(&self, junction: usize) -> f64 {
        self.junctions[junction].temperature
    }

    /// Sets the temperature of a room or the outdoors for the next step.
    pub fn set_temperature(&mut self, space: usize, temperature: f64) {
        self.junctions[space].temperature = temperature;
    }

    /// Sets what the air of a room or the outdoors carries in the next step.
    pub fn set_content(&mut self, space: usize, content: Content) {
        self.junctions[space].content = content;
    }

    /// Gives still air in the ducts the temperature and content of the space at their
    /// end.
    pub fn settle_ducts(&mut self) {
        for route in &self.routes {
            let is_duct = matches!(route.id, BranchId::Connection(_));
            if !is_duct || route.flow.abs() >= STILL {
                continue;
            }
            for (space, end) in [(route.from, route.to), (route.to, route.from)] {
                if self.junctions[space].is_space && !self.junctions[end].is_space {
                    self.junctions[end].temperature = self.junctions[space].temperature;
                    self.junctions[end].content = self.junctions[space].content;
                }
            }
        }
    }

    /// All air that arrived in the last step, mixed.
    pub fn arrived(&self, junction: usize) -> Air {
        let junction = &self.junctions[junction];
        mixed(&junction.arrived).unwrap_or(Air {
            flow: 0.0,
            temperature: junction.temperature,
        })
    }

    /// The air that arrived in the last step and did not come from the same room, in kg/s. It
    /// comes through ducts, or out of equipment at the end of one, such as a chilled beam.
    /// Equipment that takes air from the room gives as much back.
    pub fn through_ducts(&self, junction: usize) -> f64 {
        let flows = self.routes.iter().map(|it| {
            if matches!(it.id, BranchId::Opening { .. }) {
                return 0.0;
            }
            let is_duct = matches!(it.id, BranchId::Connection(_));
            let (enters, leaves) = (it.outlet() == junction, it.inlet() == junction);
            let taken = if leaves && !is_duct {
                it.flow.abs()
            } else {
                0.0
            };
            if enters {
                it.flow.abs() - taken
            } else {
                -taken
            }
        });
        // What goes round in the room leaves a rounding error.
        let flow: f64 = flows.sum();
        if flow < STILL { 0.0 } else { flow }
    }

    /// What the air carried that arrived in the last step, mixed.
    pub fn content_arrived(&self, junction: usize) -> Content {
        let junction = &self.junctions[junction];
        mixed_content(&junction.arrived).unwrap_or(junction.content)
    }

    /// All air that left in the last step.
    pub fn left(&self, junction: usize) -> Air {
        let junction = &self.junctions[junction];
        Air {
            flow: junction.left,
            temperature: junction.temperature,
        }
    }

    /// What passed through every branch in the last step, also if the building has
    /// changed since.
    pub fn passing(&self) -> impl Iterator<Item = (&BranchId, Passing)> {
        self.routes.iter().map(|route| {
            let is_still = route.flow.abs() < STILL;
            let (start, end) = if route.passes == Passes::Nothing && !is_still {
                // The air of a room is not that in the duct which ends there.
                let entered = self.temperature(route.inlet());
                (entered, entered)
            } else {
                (self.temperature(route.from), self.temperature(route.to))
            };
            let flow = route.flow;
            (&route.id, Passing { flow, start, end })
        })
    }

    /// Follows the air for one step, after the network has found its flows. Moves
    /// the fans, the wheels and the coils on the way. Refrigerant only gets its heat.
    pub fn step(
        &mut self,
        network: &mut AirNetwork,
        wheels: &mut [WheelAtWork],
        coils: &mut [CoilAtWork],
        refrigeration: &mut Refrigeration,
        custom: &mut [CustomAtWork],
    ) {
        for (route, (_, flow)) in self.routes.iter_mut().zip(network.flows()) {
            route.flow = flow;
            route.is_done = false;
        }
        for junction in &mut self.junctions {
            junction.waiting = 0;
            junction.left = 0.0;
            junction.arrived.clear();
        }
        for route in &self.routes {
            self.junctions[route.outlet()].waiting += 1;
            self.junctions[route.inlet()].left += route.flow.abs();
        }
        for junction in &mut self.junctions {
            junction.is_known = junction.is_space || junction.waiting == 0;
        }

        while let Some(waits) = self.routes.iter().position(|it| !it.is_done) {
            let mut is_stuck = true;
            for index in waits..self.routes.len() {
                if !self.routes[index].is_done {
                    is_stuck &= !self.pass(index, network, wheels, coils, refrigeration, custom);
                }
            }
            if is_stuck {
                // The air goes round without passing a room. One place then keeps
                // its temperature from the step before.
                let inlet = self.routes[waits].inlet();
                let place = if self.junctions[inlet].is_known {
                    // The other half of a wheel is what is missing.
                    self.other_half(waits).map(|it| self.routes[it].inlet())
                } else {
                    Some(inlet)
                };
                self.junctions[place.unwrap_or(inlet)].is_known = true;
            }
        }
        self.settle_ducts();
    }

    /// Lets the air through a branch. False when it is not known yet what enters.
    fn pass(
        &mut self,
        index: usize,
        network: &mut AirNetwork,
        wheels: &mut [WheelAtWork],
        coils: &mut [CoilAtWork],
        refrigeration: &mut Refrigeration,
        custom: &mut [CustomAtWork],
    ) -> bool {
        let Some(air) = self.entering(index) else {
            return false;
        };
        let route = &self.routes[index];
        let mut content = self.junctions[route.inlet()].content;
        let leaving = match route.passes {
            Passes::Nothing => air,
            Passes::Fan => {
                let Some(Part::Fan(fan)) = network.part_mut(&route.id) else {
                    unreachable!("the route is that of a fan");
                };
                Air {
                    temperature: fan.step(route.flow, air.temperature),
                    ..air
                }
            }
            Passes::Coil(coil) => {
                let CoilAtWork {
                    coil,
                    water_in,
                    water_out,
                    ..
                } = &mut coils[coil];
                let (air, water) = coil.step(air, *water_in);
                *water_out = water;
                content.water = coil.dry(content.water);
                air
            }
            Passes::Refrigerant(exchanger) => {
                let passed = refrigeration.pass_air(exchanger, air, content.water);
                content.water = passed.water;
                Air {
                    temperature: passed.temperature,
                    ..air
                }
            }
            Passes::Custom(index) => {
                let stream = custom::Stream {
                    capacity_flow: air.capacity_flow(),
                    temperature: air.temperature,
                };
                Air {
                    temperature: custom[index].part.pass_air(stream),
                    ..air
                }
            }
            Passes::WheelSupply(wheel) | Passes::WheelExtract(wheel) => {
                let other = self.other_half(index).expect("a wheel has two halves");
                let Some(other_air) = self.entering(other) else {
                    return false;
                };
                let mut other_content = self.content_entering(other);
                let WheelAtWork { wheel, speed, .. } = &mut wheels[wheel];
                let (leaving, other_leaving);
                if matches!(route.passes, Passes::WheelSupply(_)) {
                    (leaving, other_leaving) = wheel.step(*speed, air, other_air);
                    (content.water, other_content.water) =
                        wheel.pass_water(*speed, content.water, other_content.water);
                } else {
                    (other_leaving, leaving) = wheel.step(*speed, other_air, air);
                    (other_content.water, content.water) =
                        wheel.pass_water(*speed, other_content.water, content.water);
                }
                self.arrive(other, other_leaving, other_content);
                leaving
            }
        };
        self.arrive(index, leaving, content);
        true
    }

    fn content_entering(&self, route: usize) -> Content {
        self.junctions[self.routes[route].inlet()].content
    }

    fn entering(&self, route: usize) -> Option<Air> {
        let route = &self.routes[route];
        let inlet = &self.junctions[route.inlet()];
        inlet.is_known.then_some(Air {
            flow: route.flow.abs(),
            temperature: inlet.temperature,
        })
    }

    fn other_half(&self, route: usize) -> Option<usize> {
        let other = match self.routes[route].passes {
            Passes::WheelSupply(wheel) => Passes::WheelExtract(wheel),
            Passes::WheelExtract(wheel) => Passes::WheelSupply(wheel),
            _ => return None,
        };
        self.routes.iter().position(|it| it.passes == other)
    }

    fn arrive(&mut self, route: usize, air: Air, content: Content) {
        let route = &mut self.routes[route];
        route.is_done = true;
        let junction = &mut self.junctions[route.outlet()];
        junction.arrived.push((air, content));
        junction.waiting -= 1;
        if junction.waiting == 0 && !junction.is_space {
            if let Some(air) = mixed(&junction.arrived) {
                junction.temperature = air.temperature;
            }
            if let Some(content) = mixed_content(&junction.arrived) {
                junction.content = content;
            }
            junction.is_known = true;
        }
    }
}

impl Route {
    fn inlet(&self) -> usize {
        if self.flow < 0.0 { self.to } else { self.from }
    }

    fn outlet(&self) -> usize {
        if self.flow < 0.0 { self.from } else { self.to }
    }
}

/// Of the air in a place, in a saved moment.
fn name_of(place: &End) -> String {
    format!("air at {}", place.port)
}

/// The same for what that air carries.
fn name_of_content(place: &End) -> String {
    format!("content at {}", place.port)
}

/// `None` when nothing flows.
fn mixed(streams: &[(Air, Content)]) -> Option<Air> {
    let flow: f64 = streams.iter().map(|(it, _)| it.flow).sum();
    let heat: f64 = streams.iter().map(|(it, _)| it.flow * it.temperature).sum();
    (flow > 0.0).then(|| Air {
        flow,
        temperature: heat / flow,
    })
}

/// The same for what the air carries.
fn mixed_content(streams: &[(Air, Content)]) -> Option<Content> {
    Content::mixed(streams.iter().map(|(air, content)| (air.flow, *content)))
}
