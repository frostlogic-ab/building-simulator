//! Commanded, true and measured values, Hand and Auto, and who wrote what.
//!
//! [`Points`] keeps every point of every device. Only the physics, the app and
//! the recorder may hold it, because it knows the true values. A protocol server
//! gets [`Readings`] and a controller gets [`DevicePoints`], or a [`Reading`] of
//! each point if it is a program of its own. None of them can tell a true value.
//!
//! Who decides, from the strongest to the weakest:
//!
//! 1. A physical change. It sets the true value, whatever is commanded.
//! 2. The equipment's own protection.
//! 3. Hand mode, set in the app.
//! 4. In Auto, the strongest of the 16 priorities that has been written, see [`Commands`]. The
//!    app, programs that speak Modbus and the controller share the lowest one, where the last
//!    one wins.
//!
//! In each step the controllers go first, with [`Points::device`]. The actuators
//! then move, with [`Points::move_actuators`]. The
//! physics then reads where they are and sets what the sensors feel, with
//! [`Points::set_true`]. Last, the sensors measure, with [`Points::measure`].

mod activity;
mod actuator;
mod commands;
mod point;
mod sensor;
mod spec;
mod trend_log;
mod view;

use std::collections::BTreeMap;
use std::fmt;

pub use activity::{Activity, Change, Sender, What};
pub(crate) use actuator::Orders;
pub use actuator::{Actuator, Decider, SafePosition};
pub use commands::{Commands, Priority, Weakest, Written};
pub use sensor::Sensor;
pub use spec::{Access, Kind, PointId, PointSpec};
pub use trend_log::{LOG_INTERVAL, LOG_LENGTH, Record, TrendLog, TrendLogs};
pub use view::{DevicePoints, Reading, Readings};

use crate::clock::Moment;
use crate::model::Id;
use crate::model::commands::BuildingChange;
use crate::model::moment::{Owner, Restoring, SavedMoment, point_state};
use crate::model::values::Value;
use crate::random::Random;
use activity::Changed;
use point::Point;

/// Every point in the building, with the list of what was changed.
#[derive(Clone, Debug, Default)]
pub struct Points {
    devices: BTreeMap<Id, BTreeMap<Id, Point>>,
    activity: Vec<Activity>,
}

/// The versions of a value. A point has only those that make sense for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Values {
    /// What is asked for.
    pub commanded: Option<Value>,
    /// What the physics says.
    pub true_value: Option<Value>,
    /// What the sensor or the device reports.
    pub measured: Option<Value>,
    /// Who decides what is commanded. Only actuators have this.
    pub decider: Option<Decider>,
}

/// Why a change was not made.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    UnknownPoint,
    ReadOnly,
    /// Only actuators can be commanded, protected and put in Hand.
    NotAnActuator,
    /// Only a [`Kind::Status`] can be reported.
    NotAStatus,
    /// Only a [`Kind::Sensor`] feels the physics.
    NotASensor,
    /// Only a [`Kind::Physical`] can be changed physically.
    NotPhysical,
    /// The value is out of range or of the wrong kind. The text says how.
    BadValue(String),
    /// The building cannot be changed like that. The text says why.
    BadBuilding(String),
    NothingToUndo,
    /// Only a building with real weather can follow it.
    NoRealWeather,
    /// The device has no power, or has a program as its controller, which does not work now.
    /// Nothing on the network can reach it.
    Silent,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownPoint => "there is no such point",
            Self::ReadOnly => "the point can only be read",
            Self::NotAnActuator => "the point is not an actuator",
            Self::NotAStatus => "the point is not a status",
            Self::NotASensor => "the point is not a sensor",
            Self::NotPhysical => "the point is not a physical part",
            Self::BadValue(text) | Self::BadBuilding(text) => text,
            Self::NothingToUndo => "there is nothing to undo",
            Self::NoRealWeather => "no real weather has been chosen",
            Self::Silent => "the device does not answer",
        })
    }
}

impl std::error::Error for Refused {}

impl Points {
    /// Adds a point to `device`. All its values start at `first`.
    ///
    /// # Panics
    /// If the point exists already, or if `first` or the safe position is not a
    /// value the point can have. What a sensor feels may be outside its range.
    pub fn add(&mut self, device: Id, spec: PointSpec, first: Value) {
        let id = PointId::new(device, spec.value.id.clone());
        let point = Point::new(spec, first).unwrap_or_else(|text| panic!("{id}: {text}"));
        assert!(self.point(&id).is_err(), "{id}: exists already");
        let device = self.devices.entry(id.device).or_default();
        device.insert(id.point, point);
    }

    pub fn spec(&self, id: &PointId) -> Option<&PointSpec> {
        self.point(id).ok().map(Point::spec)
    }

    pub fn values(&self, id: &PointId) -> Option<Values> {
        self.point(id).ok().map(Point::values)
    }

    /// What is asked of a point in Auto, by priority. `None` when the network may not write it.
    pub fn commands(&self, id: &PointId) -> Option<&Commands> {
        self.point(id).ok()?.commands()
    }

    /// The same for every point that the network may write, always in the same order.
    pub fn commands_of_all(&self) -> impl Iterator<Item = (PointId, Commands)> {
        self.devices.iter().flat_map(|(device, points)| {
            points.iter().filter_map(|(point, it)| {
                let id = PointId::new(device.clone(), point.clone());
                Some((id, it.commands()?.clone()))
            })
        })
    }

    /// Every point with the id of its device, always in the same order.
    pub fn iter(&self) -> impl Iterator<Item = (&Id, &PointSpec, Values)> {
        let points = self.devices.iter().flat_map(|(device, points)| {
            let points = points.values();
            points.map(move |point| (device, point))
        });
        points.map(|(device, point)| (device, point.spec(), point.values()))
    }

    /// What everyone on the network may see.
    pub fn readings(&self) -> Readings<'_> {
        Readings::new(&self.devices)
    }

    /// What the controller of `device` may see and do. `None` when the device
    /// has no points.
    pub fn device<'a>(&'a mut self, now: Moment, device: &'a Id) -> Option<DevicePoints<'a>> {
        let points = self.devices.get_mut(device)?;
        Some(DevicePoints::new(now, device, points, &mut self.activity))
    }

    /// What a device knows of one of its own points, for a controller that runs as
    /// a program of its own. `None` for a physical part, which it cannot know about.
    pub fn reading_inside(&self, id: &PointId) -> Option<Reading<'_>> {
        Reading::inside(self.point(id).ok()?)
    }

    /// Every accepted change since the start, the oldest first.
    pub fn activity(&self) -> &[Activity] {
        &self.activity
    }

    /// Puts back the list as it was at an earlier moment.
    pub(crate) fn set_activity(&mut self, activity: Vec<Activity>) {
        self.activity = activity;
    }

    // Changes from outside. The clock applies them between two steps.

    /// Writes to a point as anyone on the network can, with the lowest priority. The last such
    /// write wins.
    ///
    /// An actuator in Hand or under protection remembers the value, and follows
    /// it when it is back in Auto.
    pub fn write(
        &mut self,
        now: Moment,
        who: Sender,
        id: &PointId,
        value: Value,
    ) -> Result<(), Refused> {
        self.write_at(now, who, id, Priority::LOWEST, value)
    }

    /// The same with a priority. It is in force when there is none with a stronger one, until
    /// it is released.
    pub fn write_at(
        &mut self,
        now: Moment,
        who: Sender,
        id: &PointId,
        priority: Priority,
        value: Value,
    ) -> Result<(), Refused> {
        let writer = who.clone();
        self.change_at(now, who, id, priority, |it| {
            it.write(writer, priority, value)
        })
    }

    /// Takes back what was written with this priority, by anyone. It is no mistake when
    /// nothing was.
    pub fn release(
        &mut self,
        now: Moment,
        who: Sender,
        id: &PointId,
        priority: Priority,
    ) -> Result<(), Refused> {
        let is_you = who == Sender::You;
        self.change_at(now, who, id, priority, |it| {
            let mut changed = it.release(priority)?;
            // The app has no way to release. It only takes back a write of yours, and to you
            // that is the opposite write.
            if let (true, Some(changed)) = (is_you, &mut changed) {
                changed.change = Change::Write;
            }
            Ok(changed)
        })
    }

    /// The same for several points: all of them, or none when one is refused.
    pub fn write_all(
        &mut self,
        now: Moment,
        who: Sender,
        values: &[(PointId, Value)],
    ) -> Result<(), Refused> {
        for (id, value) in values {
            self.point(id)?.check_write(*value)?;
        }
        for (id, value) in values {
            self.write(now, who.clone(), id, *value)?;
        }
        Ok(())
    }

    /// Puts an actuator in Hand at `value`. Only a person in the app can do this.
    pub fn set_hand(&mut self, now: Moment, id: &PointId, value: Value) -> Result<(), Refused> {
        self.change(now, Sender::You, id, |point| point.set_hand(value))
    }

    /// Whether [`Self::set_hand`] would take this value.
    pub(crate) fn check_hand(&self, id: &PointId, value: Value) -> Result<(), Refused> {
        self.check_actuator(id)?;
        self.point(id)?.check(value)
    }

    /// Whether it can be put in Hand and Auto.
    pub(crate) fn check_actuator(&self, id: &PointId) -> Result<(), Refused> {
        match self.point(id)?.spec().kind {
            Kind::Actuator(_) => Ok(()),
            _ => Err(Refused::NotAnActuator),
        }
    }

    /// Puts an actuator back in Auto. It follows the last value that was
    /// commanded there, also if that came while it was in Hand.
    pub fn set_auto(&mut self, now: Moment, id: &PointId) -> Result<(), Refused> {
        self.change(now, Sender::You, id, Point::set_auto)
    }

    /// Changes a physical part, for example closes a hand valve. Only a person in
    /// the app can do this, and nobody on the network can see it or undo it.
    pub fn change_physically(
        &mut self,
        now: Moment,
        id: &PointId,
        value: Value,
    ) -> Result<(), Refused> {
        self.change(now, Sender::You, id, |point| point.change_physically(value))
    }

    /// Lists that a breaker has switched itself off, and puts its handle there.
    ///
    /// # Panics
    /// If `id` is not a physical part that is on or off.
    pub(crate) fn trip(&mut self, now: Moment, id: &PointId) {
        let tripped = self.change(now, Sender::Device, id, |point| {
            let changed = point.change_physically(Value::Switch(false))?;
            Ok(changed.map(|it| Changed {
                change: Change::Protection,
                ..it
            }))
        });
        tripped.unwrap_or_else(|refused| panic!("{id}: {refused}"));
    }

    // Changes of the building.

    /// Continues from `old`, the points before a change of the building. Those that
    /// were there keep their values, and the activity list goes on. A point that is another
    /// one now, because its type of equipment has changed, starts anew.
    pub(crate) fn continue_from(&mut self, mut old: Self) {
        for (device, points) in &mut self.devices {
            let Some(old) = old.devices.get_mut(device) else {
                continue;
            };
            for (id, point) in points {
                if let Some(old) = old.remove(id)
                    && point.spec() == old.spec()
                {
                    *point = old;
                }
            }
        }
        self.activity = old.activity;
    }

    /// Gives a setpoint or a physical part the value that the building has for it
    /// now, and returns what it had. It is listed as a change of the building.
    pub(crate) fn follow_building(
        &mut self,
        id: &PointId,
        value: Value,
    ) -> Result<Weakest, Refused> {
        self.point_mut(id)?.follow_building(value)
    }

    /// Gives a point back what [`Self::follow_building`] has returned.
    pub(crate) fn put_back(&mut self, id: &PointId, had: Weakest) -> Result<(), Refused> {
        self.point_mut(id)?.set_weakest(had).map(|_| ())
    }

    /// What is asked of each point of `device`: its setpoints, and its actuators in
    /// Hand and Auto.
    pub(crate) fn orders_of(&self, device: &Id) -> Vec<(PointId, Orders)> {
        let points = self.devices.get(device).into_iter().flatten();
        let orders = points.filter_map(|(id, point)| {
            let id = PointId::new(device.clone(), id.clone());
            Some((id, point.orders()?))
        });
        orders.collect()
    }

    /// Asks the same of points as before their device was removed.
    pub(crate) fn restore_orders(&mut self, orders: Vec<(PointId, Orders)>) {
        for (id, orders) in orders {
            // Its type may have changed since, so that nothing asks the same of it.
            if let Ok(point) = self.point_mut(&id) {
                point.set_orders(orders);
            }
        }
    }

    /// The value that a person has set an actuator to in Hand. `None` in Auto.
    pub(crate) fn hand(&self, id: &PointId) -> Option<Value> {
        self.point(id).ok()?.hand()
    }

    /// Lists a change that you made to the building.
    pub(crate) fn list(&mut self, at: Moment, change: BuildingChange) {
        self.activity.push(Activity {
            at,
            who: Sender::You,
            what: What::Building(change),
            priority: None,
            is_undo: false,
        });
    }

    /// Lists a change that you made to a physical part which moves by itself, so that
    /// it does not have the new value yet.
    pub(crate) fn list_physical(
        &mut self,
        at: Moment,
        id: &PointId,
        change: Change,
        old: Value,
        new: Value,
    ) -> Result<(), Refused> {
        self.point(id)?.check(new)?;
        let changed = Changed { change, old, new };
        self.activity
            .push(Activity::new(at, Sender::You, id.clone(), changed));
        Ok(())
    }

    /// Says that all but the `first` entries of the list took back earlier changes.
    pub(crate) fn mark_as_undo(&mut self, first: usize) {
        for activity in &mut self.activity[first..] {
            activity.is_undo = true;
        }
    }

    // Saved moments.

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for (device, points) in &self.devices {
            for (id, point) in points {
                moment.put(Owner::Place(device), point_state(id), point);
            }
        }
    }

    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for (device, points) in &mut self.devices {
            for (id, point) in points {
                saved.restore(Owner::Place(device), &point_state(id), point);
            }
        }
    }

    // What happens in a step, in this order.

    /// Says whether an actuator has what it needs to follow its command. Without
    /// power or with a dead controller it goes to its safe position instead,
    /// whatever is commanded.
    ///
    /// # Panics
    /// If `id` is not an actuator.
    pub fn set_driven(&mut self, id: &PointId, driven: bool) {
        let point = self.point_mut(id);
        let done = point.and_then(|point| point.set_driven(driven));
        done.unwrap_or_else(|refused| panic!("{id}: {refused}"));
    }

    /// Moves every actuator for one step.
    pub fn move_actuators(&mut self) {
        self.every_point().for_each(Point::move_actuator);
    }

    /// Sets what a sensor feels.
    ///
    /// # Panics
    /// If `id` is not a sensor, or if `value` is a number for a switch or the
    /// other way round.
    pub fn set_true(&mut self, id: &PointId, value: Value) {
        let point = self.point_mut(id);
        let done = point.and_then(|point| point.set_true(value));
        done.unwrap_or_else(|refused| panic!("{id}: {refused}"));
    }

    /// Lets every sensor measure for one step.
    pub fn measure(&mut self, random: &mut Random) {
        self.every_point().for_each(|point| point.measure(random));
    }

    fn change(
        &mut self,
        now: Moment,
        who: Sender,
        id: &PointId,
        change: impl FnOnce(&mut Point) -> Result<Option<Changed>, Refused>,
    ) -> Result<(), Refused> {
        self.change_at(now, who, id, Priority::LOWEST, change)
    }

    fn change_at(
        &mut self,
        now: Moment,
        who: Sender,
        id: &PointId,
        priority: Priority,
        change: impl FnOnce(&mut Point) -> Result<Option<Changed>, Refused>,
    ) -> Result<(), Refused> {
        if let Some(changed) = change(self.point_mut(id)?)? {
            let mut activity = Activity::new(now, who, id.clone(), changed);
            activity.priority = Some(priority).filter(|it| *it != Priority::LOWEST);
            self.activity.push(activity);
        }
        Ok(())
    }

    fn point(&self, id: &PointId) -> Result<&Point, Refused> {
        let device = self.devices.get(&id.device);
        let point = device.and_then(|points| points.get(&id.point));
        point.ok_or(Refused::UnknownPoint)
    }

    fn point_mut(&mut self, id: &PointId) -> Result<&mut Point, Refused> {
        let device = self.devices.get_mut(&id.device);
        let point = device.and_then(|points| points.get_mut(&id.point));
        point.ok_or(Refused::UnknownPoint)
    }

    fn every_point(&mut self) -> impl Iterator<Item = &mut Point> {
        self.devices.values_mut().flat_map(BTreeMap::values_mut)
    }
}
