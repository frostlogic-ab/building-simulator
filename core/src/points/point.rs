use std::mem;

use serde_json::Value as Json;

use super::activity::{Change, Changed, Sender};
use super::actuator::{Orders, SafePosition};
use super::commands::{Commands, Priority, Weakest, Written};
use super::sensor::Sensing;
use super::spec::{Access, Kind, PointSpec};
use super::{Refused, Values};
use crate::model::moment::{Keep, Stored, stored};
use crate::model::values::{Value, ValueKind};
use crate::random::Random;

/// A point with its values.
#[derive(Clone, Debug)]
pub struct Point {
    spec: PointSpec,
    /// Only a setpoint and an actuator have orders.
    orders: Option<Orders>,
    true_value: Option<Value>,
    sensing: Option<Sensing>,
    measured: Option<Value>,
    /// Whether an actuator has what it needs to follow its command.
    driven: bool,
}

/// What a change did. `None` when everything was like that already.
type Outcome = Result<Option<Changed>, Refused>;

impl Point {
    /// Fails when `first` or the safe position is not a value it can have.
    pub fn new(spec: PointSpec, first: Value) -> Result<Self, Refused> {
        let mut point = Self {
            orders: None,
            true_value: None,
            sensing: None,
            measured: None,
            driven: true,
            spec,
        };
        let sensor = match &point.spec.kind {
            Kind::Sensor(sensor) => {
                point.check_felt(first)?;
                point.true_value = Some(first);
                Some(*sensor)
            }
            Kind::Actuator(actuator) => {
                point.check(first)?;
                if let SafePosition::At(position) = actuator.safe_position {
                    point.check(position)?;
                }
                point.orders = Some(Orders::new(first));
                point.true_value = Some(first);
                actuator.position_sensor
            }
            Kind::Setpoint => {
                point.check(first)?;
                point.orders = Some(Orders::new(first));
                None
            }
            Kind::Status => {
                point.check(first)?;
                point.measured = Some(first);
                None
            }
            Kind::Physical => {
                point.check(first)?;
                point.true_value = Some(first);
                None
            }
        };
        if let Some(sensor) = sensor {
            let sensing = Sensing::new(sensor, first);
            point.measured = Some(sensing.shown(&point.spec.value.kind, 0.0));
            point.sensing = Some(sensing);
        }
        Ok(point)
    }

    pub fn spec(&self) -> &PointSpec {
        &self.spec
    }

    pub fn values(&self) -> Values {
        let orders = self.orders.as_ref();
        let is_actuator = matches!(self.spec.kind, Kind::Actuator(_));
        Values {
            commanded: orders.map(Orders::in_force),
            true_value: self.true_value,
            measured: self.measured,
            decider: orders.filter(|_| is_actuator).map(Orders::decider),
        }
    }

    /// What is asked of it in Auto, by priority. Only for a point that the network may write.
    pub fn commands(&self) -> Option<&Commands> {
        let orders = self.orders.as_ref();
        let orders = orders.filter(|_| self.spec.access() == Some(Access::ReadWrite));
        orders.map(|it| &it.auto)
    }

    /// Whether anyone may write this value.
    pub fn check_write(&self, value: Value) -> Result<(), Refused> {
        if self.commands().is_none() {
            return Err(Refused::ReadOnly);
        }
        self.check(value)
    }

    /// A write by anyone, to follow in Auto.
    pub fn write(&mut self, who: Sender, priority: Priority, value: Value) -> Outcome {
        self.check_write(value)?;
        let orders = self.orders.as_mut().ok_or(Refused::ReadOnly)?;
        let old = orders.auto.asked_from(priority);
        orders.auto.write(priority, Written { value, who });
        Ok(changed(Change::Write, old, value))
    }

    /// Takes back what anyone wrote at `priority`. Nothing happens when there is nothing.
    pub fn release(&mut self, priority: Priority) -> Outcome {
        if self.commands().is_none() {
            return Err(Refused::ReadOnly);
        }
        let orders = self.orders.as_mut().ok_or(Refused::ReadOnly)?;
        let old = orders.auto.release(priority);
        let new = orders.auto.asked_from(priority);
        Ok(old.and_then(|old| changed(Change::Release, old.value, new)))
    }

    /// The device itself gives one of its setpoints another value. It has done what was asked
    /// there, so nothing of that is left.
    pub fn write_inside(&mut self, value: Value) -> Outcome {
        self.check_write(value)?;
        let orders = self.orders.as_mut().ok_or(Refused::ReadOnly)?;
        let old = orders.auto.in_force();
        orders.auto.start_over(value);
        Ok(changed(Change::Write, old, value))
    }

    /// What the controller asks for in Auto.
    pub fn command(&mut self, value: Value) -> Result<(), Refused> {
        self.check(value)?;
        self.actuator_orders()?.auto.set_default(value);
        Ok(())
    }

    pub fn set_hand(&mut self, value: Value) -> Outcome {
        self.check(value)?;
        let orders = self.actuator_orders()?;
        let old = orders.without_protection();
        if orders.hand.replace(value) == Some(value) {
            return Ok(None);
        }
        Ok(Some(Changed::new(Change::Hand, old, value)))
    }

    pub fn set_auto(&mut self) -> Outcome {
        let orders = self.actuator_orders()?;
        let hand = orders.hand.take();
        Ok(hand.map(|old| Changed::new(Change::Auto, old, orders.auto.in_force())))
    }

    pub fn protect(&mut self, value: Value) -> Outcome {
        self.check(value)?;
        let orders = self.actuator_orders()?;
        let old = orders.in_force();
        if orders.protection.replace(value) == Some(value) {
            return Ok(None);
        }
        Ok(Some(Changed::new(Change::Protection, old, value)))
    }

    pub fn end_protection(&mut self) -> Outcome {
        let orders = self.actuator_orders()?;
        let protection = orders.protection.take();
        Ok(protection.map(|old| Changed::new(Change::ProtectionEnded, old, orders.in_force())))
    }

    pub fn change_physically(&mut self, value: Value) -> Outcome {
        if !matches!(self.spec.kind, Kind::Physical) {
            return Err(Refused::NotPhysical);
        }
        self.check(value)?;
        let old = self.true_value.replace(value);
        Ok(old.and_then(|old| changed(Change::Physical, old, value)))
    }

    /// Gives a setpoint or a physical part the value that the building has for it
    /// now, and returns what it had. What is written with a stronger priority stays in force.
    pub fn follow_building(&mut self, value: Value) -> Result<Weakest, Refused> {
        self.check(value)?;
        self.set_weakest(Weakest::only(value))
    }

    /// Gives it back what [`Self::follow_building`] has returned.
    pub fn set_weakest(&mut self, weakest: Weakest) -> Result<Weakest, Refused> {
        self.check(weakest.value())?;
        match (&self.spec.kind, &mut self.orders) {
            (Kind::Setpoint, Some(orders)) => {
                let old = orders.auto.weakest();
                orders.auto.set_weakest(weakest);
                Ok(old)
            }
            (Kind::Physical, _) => {
                let own = self.true_value.as_mut().ok_or(Refused::NotPhysical)?;
                Ok(Weakest::only(mem::replace(own, weakest.value())))
            }
            _ => Err(Refused::ReadOnly),
        }
    }

    /// What is asked of it, by everyone but its own protection. The protection
    /// belongs to the controller, which decides anew.
    pub fn orders(&self) -> Option<Orders> {
        let orders = self.orders.clone()?;
        Some(Orders {
            protection: None,
            ..orders
        })
    }

    /// Asks the same of it as was asked of an earlier point with this id.
    pub fn set_orders(&mut self, orders: Orders) {
        self.orders = Some(orders);
    }

    /// The value that a person has set it to in Hand.
    pub fn hand(&self) -> Option<Value> {
        self.orders.as_ref()?.hand
    }

    pub fn report(&mut self, value: Value) -> Result<(), Refused> {
        if !matches!(self.spec.kind, Kind::Status) {
            return Err(Refused::NotAStatus);
        }
        self.check(value)?;
        self.measured = Some(value);
        Ok(())
    }

    /// Only a status is reported.
    pub fn forget_report(&mut self) {
        if matches!(self.spec.kind, Kind::Status) {
            self.measured = Some(self.spec.value.kind.before_any_report());
        }
    }

    pub fn set_driven(&mut self, driven: bool) -> Result<(), Refused> {
        self.actuator_orders()?;
        self.driven = driven;
        Ok(())
    }

    pub fn set_true(&mut self, value: Value) -> Result<(), Refused> {
        if !matches!(self.spec.kind, Kind::Sensor(_)) {
            return Err(Refused::NotASensor);
        }
        self.check_felt(value)?;
        self.true_value = Some(value);
        Ok(())
    }

    /// Moves an actuator for one step. Other points do not move.
    pub fn move_actuator(&mut self) {
        let Kind::Actuator(actuator) = &self.spec.kind else {
            return;
        };
        let (Some(orders), Some(position)) = (&self.orders, self.true_value) else {
            return;
        };
        let target = match actuator.safe_position {
            _ if self.driven => orders.in_force(),
            SafePosition::At(safe) => safe,
            SafePosition::Stay => return,
        };
        self.true_value = Some(actuator.moved(position, target, &self.spec.value.kind));
    }

    /// Measures for one step, if there is a sensor.
    pub fn measure(&mut self, random: &mut Random) {
        if let (Some(sensing), Some(true_value)) = (&mut self.sensing, self.true_value) {
            self.measured = Some(sensing.measure(true_value, &self.spec.value.kind, random));
        }
    }

    fn actuator_orders(&mut self) -> Result<&mut Orders, Refused> {
        match (&self.spec.kind, &mut self.orders) {
            (Kind::Actuator(_), Some(orders)) => Ok(orders),
            _ => Err(Refused::NotAnActuator),
        }
    }

    /// Whether it is a value that the point can have.
    pub fn check(&self, value: Value) -> Result<(), Refused> {
        let problem = self.spec.value.kind.problem_with(value);
        problem.map_or(Ok(()), |text| Err(Refused::BadValue(text)))
    }

    /// The physics may go beyond what a sensor can show, but not to infinity.
    fn check_felt(&self, value: Value) -> Result<(), Refused> {
        match (&self.spec.value.kind, value) {
            (ValueKind::Number { .. }, Value::Number(number)) if number.is_finite() => Ok(()),
            _ => self.check(value),
        }
    }
}

stored!(Orders: auto, hand, protection);

/// Everything but what kind of point it is.
struct Saved {
    orders: Option<Orders>,
    true_value: Option<Value>,
    felt: Option<Value>,
    measured: Option<Value>,
    driven: bool,
}

stored!(Saved: orders, true_value, felt, measured, driven);

impl Keep for Point {
    fn save(&self) -> Json {
        let saved = Saved {
            orders: self.orders.clone(),
            true_value: self.true_value,
            felt: self.sensing.as_ref().map(Sensing::felt),
            measured: self.measured,
            driven: self.driven,
        };
        saved.store()
    }

    /// A point of another kind or with another range may be unable to have the values.
    fn restore(&mut self, saved: &Json) -> Option<()> {
        let saved = Saved::read(saved)?;
        let is_alike = self.orders.is_some() == saved.orders.is_some()
            && self.true_value.is_some() == saved.true_value.is_some()
            && self.sensing.is_some() == saved.felt.is_some()
            && self.measured.is_some() == saved.measured.is_some();
        let can_be_asked = saved.orders.as_ref().is_none_or(|it| {
            let mut written = it.auto.written().map(|(_, it)| it.value);
            let mut others = [it.hand, it.protection].into_iter().flatten();
            let can_be = |it| self.check(it).is_ok();
            can_be(it.auto.default()) && written.all(can_be) && others.all(can_be)
        });
        let is_sensor = matches!(self.spec.kind, Kind::Sensor(_));
        let mut felt = [saved.true_value, saved.felt].into_iter().flatten();
        let can_be = can_be_asked
            && felt.all(|it| match is_sensor {
                true => self.check_felt(it).is_ok(),
                false => self.check(it).is_ok(),
            })
            && saved.measured.is_none_or(|it| self.check(it).is_ok());
        if !is_alike || !can_be {
            return None;
        }
        self.orders = saved.orders;
        self.true_value = saved.true_value;
        if let (Some(sensing), Some(felt)) = (&mut self.sensing, saved.felt) {
            sensing.set_felt(felt);
        }
        self.measured = saved.measured;
        self.driven = saved.driven;
        Some(())
    }
}

fn changed(change: Change, old: Value, new: Value) -> Option<Changed> {
    (old != new).then(|| Changed::new(change, old, new))
}
