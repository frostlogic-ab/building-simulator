//! Whether the controller and the network server of each piece of equipment work, or have
//! no power.
//!
//! When the power comes back they start as real ones do, after a moment. What they remember
//! without power is up to each [function](super::controller::FunctionType).

use std::collections::BTreeMap;

use super::description::{EquipmentType, MovedBy, PowerUse};
use super::has_electricity;
use crate::clock::STEP;
use crate::model::moment::{Owner, Restoring, SavedMoment, keep};
use crate::model::{Building, Id};

/// The name that the state of the electronics has in a saved moment. No part of a body can
/// have it, because no id has a space.
const NAME: &str = "its electronics";

/// The electronics of all equipment. What needs no power always has some, and so has
/// everything in a building without an electricity supply. It is here all the same, because
/// it may have been dead until a change of the building, and then has to start.
#[derive(Default)]
pub struct Electronics(BTreeMap<Id, One>);

/// The electronics of one piece of equipment.
struct One {
    /// Whether it can ever be without power.
    needs_power: bool,
    /// Everything that its controller, or its program, can move.
    motors: Vec<Id>,
    /// How many steps they need to start.
    start_time: u64,
    works: bool,
    /// How many of those steps are left once there is power.
    left: u64,
    /// What happened in this step.
    now: Option<Turn>,
}

keep!(One: works, left);

/// A change of the electronics of one piece of equipment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Turn {
    Stopped,
    Started,
}

impl One {
    fn new(equipment_type: &EquipmentType, power: Option<&PowerUse>) -> Self {
        let actuators = equipment_type.actuators.iter();
        let motors = actuators.filter(|it| matches!(it.by, MovedBy::Motor(_)));
        let seconds = power.map_or(0.0, |it| it.start_time_s);
        Self {
            needs_power: power.is_some(),
            motors: motors.map(|it| it.id.clone()).collect(),
            start_time: (seconds / STEP.as_secs_f64()).round() as u64,
            works: true,
            left: 0,
            now: None,
        }
    }

    fn step(&mut self, has_power: bool) {
        self.now = None;
        if !has_power {
            if self.works {
                self.now = Some(Turn::Stopped);
            }
            self.works = false;
            self.left = self.start_time;
        } else if !self.works {
            if self.left == 0 {
                self.works = true;
                self.now = Some(Turn::Started);
            } else {
                self.left -= 1;
            }
        }
    }
}

impl Electronics {
    /// All of it works, as in a building that has had power for a long time.
    pub fn new(building: &Building) -> Self {
        let has_supply = has_electricity(building);
        let equipment = building.equipment().iter();
        let electronics = equipment.map(|it| {
            let equipment_type = building.type_of(it);
            let power = equipment_type.power.as_ref().filter(|_| has_supply);
            (it.id.clone(), One::new(equipment_type, power))
        });
        Self(electronics.collect())
    }

    /// The electronics after a change of the building. Those that were there go on. One that
    /// was dead and needs no power any more starts in the next step.
    #[must_use]
    pub fn rebuilt(self, building: &Building) -> Self {
        let mut electronics = Self::new(building);
        for (equipment, old) in self.0 {
            if let Some(new) = electronics.0.get_mut(&equipment) {
                new.works = old.works;
                new.left = old.left.min(new.start_time);
            }
        }
        electronics
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        // Moments from before there was electricity have nothing of this.
        for (equipment, one) in self.0.iter().filter(|(_, it)| it.needs_power || !it.works) {
            moment.put(Owner::Place(equipment), NAME.to_owned(), one);
        }
    }

    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for (equipment, one) in &mut self.0 {
            let owner = Owner::Place(equipment);
            if one.needs_power || saved.has(owner, NAME) {
                saved.restore(owner, NAME, one);
                one.left = one.left.min(one.start_time);
            }
        }
    }

    /// Stops those that have lost their power, and starts the others. It comes first in a
    /// step.
    pub fn step(&mut self, has_power: impl Fn(&Id) -> bool) {
        for (equipment, one) in &mut self.0 {
            one.step(has_power(equipment));
        }
    }

    /// Whether the controller and the network server of this equipment work.
    pub fn work(&self, equipment: &Id) -> bool {
        self.0.get(equipment).is_none_or(|it| it.works)
    }

    /// What happened to them in this step.
    pub fn turn(&self, equipment: &Id) -> Option<Turn> {
        self.0.get(equipment)?.now
    }

    /// All equipment, with whether its electronics work and the motors that they move.
    pub fn iter(&self) -> impl Iterator<Item = (&Id, bool, &[Id])> {
        let all = self.0.iter();
        all.map(|(equipment, it)| (equipment, it.works, it.motors.as_slice()))
    }
}
