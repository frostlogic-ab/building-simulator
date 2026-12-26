//! What controllers and protocol servers get. Nothing in this file may tell a
//! true value, or how a sensor differs from the truth.

use std::collections::BTreeMap;

use super::activity::{Activity, Changed, Sender};
use super::actuator::Decider;
use super::commands::Commands;
use super::point::Point;
use super::spec::{Access, Kind, PointId};
use super::{Refused, Values};
use crate::clock::Moment;
use crate::model::Id;
use crate::model::values::{Value, ValueSpec};

/// What can be read of one point without looking behind its sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading<'a> {
    /// Its id within the device, its unit and its range.
    pub spec: &'a ValueSpec,
    /// Whether the network may write to it.
    pub access: Access,
    /// What is asked for. Only setpoints and actuators have this.
    pub commanded: Option<Value>,
    /// What the sensor or the device reports.
    pub measured: Option<Value>,
    /// Who decides what is commanded. Only actuators have this.
    pub decider: Option<Decider>,
    /// What is asked for by priority. Only points that the network may write have this.
    pub commands: Option<&'a Commands>,
}

impl<'a> Reading<'a> {
    /// For the network. `None` when the point is not on it.
    fn of(point: &'a Point) -> Option<Self> {
        Some(Self::new(point, point.spec().access()?))
    }

    /// For the controller of the device, which also knows the points that the
    /// network does not. `None` for a physical part.
    pub(super) fn inside(point: &'a Point) -> Option<Self> {
        let is_physical = matches!(point.spec().kind, Kind::Physical);
        let access = point.spec().access().unwrap_or(Access::Read);
        (!is_physical).then(|| Self::new(point, access))
    }

    fn new(point: &'a Point, access: Access) -> Self {
        let Values {
            commanded,
            measured,
            decider,
            true_value: _,
        } = point.values();
        Self {
            spec: &point.spec().value,
            access,
            commanded,
            measured,
            decider,
            commands: point.commands(),
        }
    }

    /// What anyone who reads the point is given. It is never the true value.
    pub fn shown(&self) -> Option<Value> {
        match self.access {
            // An actuator without a sensor can only tell what it is asked for.
            Access::Read => self.measured.or(self.commanded),
            Access::ReadWrite => self.commanded,
        }
    }

    /// Whether it is an actuator that does not follow the network now.
    pub fn is_overridden(&self) -> bool {
        self.decider.is_some_and(|it| it != Decider::Auto)
    }
}

/// Every point on the network, for the protocol servers.
#[derive(Clone, Copy)]
pub struct Readings<'a> {
    devices: &'a BTreeMap<Id, BTreeMap<Id, Point>>,
}

impl<'a> Readings<'a> {
    pub(super) fn new(devices: &'a BTreeMap<Id, BTreeMap<Id, Point>>) -> Self {
        Self { devices }
    }

    /// `None` when there is no such point on the network.
    pub fn get(&self, id: &PointId) -> Option<Reading<'a>> {
        Reading::of(self.devices.get(&id.device)?.get(&id.point)?)
    }

    /// Every point with the id of its device, always in the same order.
    pub fn iter(&self) -> impl Iterator<Item = (&'a Id, Reading<'a>)> + use<'a> {
        self.devices.iter().flat_map(|(device, points)| {
            let readings = points.values().filter_map(Reading::of);
            readings.map(move |reading| (device, reading))
        })
    }
}

/// The points of one device, for its controller.
pub struct DevicePoints<'a> {
    now: Moment,
    device: &'a Id,
    points: &'a mut BTreeMap<Id, Point>,
    activity: &'a mut Vec<Activity>,
}

impl<'a> DevicePoints<'a> {
    pub(super) fn new(
        now: Moment,
        device: &'a Id,
        points: &'a mut BTreeMap<Id, Point>,
        activity: &'a mut Vec<Activity>,
    ) -> Self {
        Self {
            now,
            device,
            points,
            activity,
        }
    }

    /// `None` when the device has no such point, or when it is a physical part
    /// that the controller cannot know about.
    pub fn get(&self, point: &str) -> Option<Reading<'_>> {
        Reading::inside(self.points.get(point)?)
    }

    /// What Hand or Auto asks an actuator for, also while a protection has taken it
    /// over. `None` when it is not an actuator.
    pub fn asked(&self, point: &str) -> Option<Value> {
        let point = self.points.get(point)?;
        let is_actuator = matches!(point.spec().kind, Kind::Actuator(_));
        let orders = point.orders().filter(|_| is_actuator)?;
        Some(orders.without_protection())
    }

    /// Asks an actuator for `value`. It follows in Auto, without protection.
    pub fn command(&mut self, point: &str, value: Value) -> Result<(), Refused> {
        self.point(point)?.command(value)
    }

    /// Says whether an actuator has a controller that moves it. Without one it goes to
    /// its safe position, whatever is commanded.
    pub fn set_driven(&mut self, point: &str, driven: bool) -> Result<(), Refused> {
        self.point(point)?.set_driven(driven)
    }

    /// Takes over an actuator to protect the equipment. This wins over Hand and
    /// over the network, until [`Self::end_protection`].
    pub fn protect(&mut self, point: &str, value: Value) -> Result<(), Refused> {
        self.change(point, |it| it.protect(value))
    }

    /// Lets go of an actuator. It is then back in Hand or Auto, as it was set.
    pub fn end_protection(&mut self, point: &str) -> Result<(), Refused> {
        self.change(point, Point::end_protection)
    }

    /// Reports a status, for example an alarm.
    pub fn report(&mut self, point: &str, value: Value) -> Result<(), Refused> {
        self.point(point)?.report(value)
    }

    /// Takes back all that the device has reported. Each status is then as before its first
    /// report.
    pub fn forget_reports(&mut self) {
        self.points.values_mut().for_each(Point::forget_report);
    }

    /// Changes a setpoint as the device itself, for example to take back an
    /// acknowledge that it has seen. Whatever was written to it is taken back, at every
    /// priority.
    pub fn write(&mut self, point: &str, value: Value) -> Result<(), Refused> {
        self.change(point, |it| it.write_inside(value))
    }

    fn change(
        &mut self,
        point: &str,
        change: impl FnOnce(&mut Point) -> Result<Option<Changed>, Refused>,
    ) -> Result<(), Refused> {
        let it = self.points.get_mut(point).ok_or(Refused::UnknownPoint)?;
        if let Some(changed) = change(it)? {
            let id = PointId::new(self.device.clone(), it.spec().value.id.clone());
            let activity = Activity::new(self.now, Sender::Device, id, changed);
            self.activity.push(activity);
        }
        Ok(())
    }

    fn point(&mut self, point: &str) -> Result<&mut Point, Refused> {
        self.points.get_mut(point).ok_or(Refused::UnknownPoint)
    }
}
