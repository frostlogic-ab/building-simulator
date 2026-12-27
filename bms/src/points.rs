//! What the BMS knows about each device: the last value of every point, when it
//! was read, and if the device still answers. Also what the BMS has asked for.
//!
//! The BMS writes a value once, when its own decision changes. Someone else can
//! change it after that, and then it stays until the BMS decides on another value.
//! [`Point::difference`] shows it in the meantime.
//!
//! What the person at the BMS asks for is written every time, also when it is the
//! same as before.
//!
//! All of it is in values. Only the client of each protocol knows how they are sent.

use std::fmt;
use std::iter;
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::Serialize;

use crate::config::{self, Access, Kind, Place, Project};
use crate::opcua_client::Certificate;

/// A value in the unit of its point.
#[derive(Clone, Copy, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Switch(bool),
}

/// How much a value can be trusted.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Quality {
    /// It could be read lately.
    Online,
    /// It could not be read for the set number of tries. The value is old, if
    /// there is one.
    Silent,
    /// It has not been read yet, and not been tried often enough to be silent.
    NeverRead,
}

/// A value that was read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub value: Value,
    /// In the time of the BMS.
    pub at: SystemTime,
}

/// Every device of the project.
#[derive(Clone, Debug)]
pub struct Points {
    devices: Vec<Device>,
}

/// A device and its points.
#[derive(Clone, Debug)]
pub struct Device {
    config: config::Device,
    contact: Contact,
    problem: Option<String>,
    certificate: Option<Certificate>,
    points: Vec<Point>,
}

/// One point of a device.
#[derive(Clone, Debug)]
pub struct Point {
    config: config::Point,
    contact: Contact,
    last: Option<Reading>,
    decision: Option<Decision>,
}

/// What the BMS had decided for every point at some moment, in their order.
#[derive(Clone, Debug, PartialEq)]
pub struct Decisions(Vec<Option<Decision>>);

/// What the BMS has decided that a point should be.
#[derive(Clone, Debug, PartialEq)]
struct Decision {
    /// Rounded to the step of the point.
    order: Order,
    progress: Progress,
    /// The device takes the value back by itself, so nobody expects it to stay.
    is_momentary: bool,
}

/// What a device is told about a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Write(Value),
    /// To forget what the BMS has written. The next one in the order of priorities then
    /// decides.
    LetGo,
}

#[derive(Clone, Debug, PartialEq)]
enum Progress {
    /// To be written at the next poll.
    Waiting,
    /// Written, but the device did not answer. It may have been done or not.
    Unanswered { before: Option<Value> },
    /// The device has accepted it. It is not written again.
    Written,
    /// The device has said no. It is not written again.
    Refused(String),
}

/// How the last tries to read something went.
#[derive(Clone, Copy, Debug)]
struct Contact {
    ever: bool,
    /// Tries in a row that failed.
    failed: u32,
    /// How many of them make it silent.
    tries: u32,
}

/// Why a value cannot be decided on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CannotDecide {
    NoSuchPoint,
    ReadOnly,
    WrongKind,
    OutOfRange,
    /// It has no priorities, so nothing would take the place of what the BMS wrote.
    NoPriorities,
}

impl Points {
    pub fn new(project: &Project) -> Self {
        let contact = Contact {
            ever: false,
            failed: 0,
            tries: project.poll.tries,
        };
        let devices = project.devices.iter().map(|device| Device {
            config: device.clone(),
            contact,
            problem: None,
            certificate: None,
            points: device
                .points
                .iter()
                .map(|point| Point {
                    config: point.clone(),
                    contact,
                    last: None,
                    decision: None,
                })
                .collect(),
        });
        Self {
            devices: devices.collect(),
        }
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    pub(crate) fn devices_mut(&mut self) -> &mut [Device] {
        &mut self.devices
    }

    pub fn device(&self, device: &str) -> Option<&Device> {
        self.devices.iter().find(|it| it.config.id == device)
    }

    pub fn point(&self, device: &str, point: &str) -> Option<&Point> {
        let mut points = self.device(device)?.points.iter();
        points.find(|it| it.config.id == point)
    }

    /// Says what the BMS wants a point to be. It is written at the next poll, and
    /// only if it differs from what the BMS wanted before.
    ///
    /// # Errors
    /// If the point cannot have this value. Then the last decision stands.
    pub fn decide(&mut self, device: &str, point: &str, value: Value) -> Result<(), CannotDecide> {
        let point = self.find(device, point)?;
        // The calculations of the BMS are finer than what matters. A change too small for that is
        // no change.
        let value = point.rounded(value)?;
        if point.asked_for() != Some(value) {
            point.ask(Order::Write(value), false);
        }
        Ok(())
    }

    /// Says what the person at the BMS wants a point to be. It is written at the
    /// next poll, also if the BMS wanted the same before, because someone else may
    /// have changed it since.
    ///
    /// # Errors
    /// If the point cannot have this value. Then the last decision stands.
    pub fn order(&mut self, device: &str, point: &str, value: Value) -> Result<(), CannotDecide> {
        let point = self.find(device, point)?;
        let value = point.rounded(value)?;
        point.ask(Order::Write(value), false);
        Ok(())
    }

    /// Lets go of a point: the BMS no longer wants anything of it. At the next poll its device
    /// forgets what the BMS wrote, and then does what the next one in the order of priorities
    /// asks for.
    ///
    /// # Errors
    /// If the point has no priorities. Then the last decision stands.
    pub fn let_go(&mut self, device: &str, point: &str) -> Result<(), CannotDecide> {
        let point = self.find(device, point)?;
        point.check_writable()?;
        if !point.has_priorities() {
            return Err(CannotDecide::NoPriorities);
        }
        point.ask(Order::LetGo, false);
        Ok(())
    }

    /// Turns on a switch that the device turns off again by itself, such as an
    /// acknowledge. It is written once, at the next poll.
    ///
    /// # Errors
    /// If the point is no switch that can be written.
    pub fn press(&mut self, device: &str, point: &str) -> Result<(), CannotDecide> {
        let point = self.find(device, point)?;
        let on = point.rounded(Value::Switch(true))?;
        point.ask(Order::Write(on), true);
        Ok(())
    }

    /// What is decided for every point now, for when the building goes back to this moment.
    pub fn decisions(&self) -> Decisions {
        let points = self.devices.iter().flat_map(|it| &it.points);
        Decisions(points.map(|it| it.decision.clone()).collect())
    }

    /// Puts the decisions back as they were. What is written already is not written again, so
    /// that whatever others have set in the meantime stays. Without them, nothing is decided.
    pub fn go_back_to(&mut self, decisions: Option<Decisions>) {
        let decisions = decisions.map(|it| it.0).unwrap_or_default();
        let before = decisions.into_iter().chain(iter::repeat(None));
        let points = self.devices.iter_mut().flat_map(|it| &mut it.points);
        for (point, decision) in points.zip(before) {
            point.decision = decision;
        }
    }

    fn find(&mut self, device: &str, point: &str) -> Result<&mut Point, CannotDecide> {
        let mut devices = self.devices.iter_mut();
        let device = devices.find(|it| it.config.id == device);
        let mut points = device.ok_or(CannotDecide::NoSuchPoint)?.points.iter_mut();
        let point = points.find(|it| it.config.id == point);
        point.ok_or(CannotDecide::NoSuchPoint)
    }
}

impl Device {
    pub fn config(&self) -> &config::Device {
        &self.config
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// If the device answers. One that answers can still have points that cannot
    /// be read, when the project has a wrong address.
    pub fn quality(&self) -> Quality {
        self.contact.quality()
    }

    /// What went wrong at the last poll.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Notes if the device answered at this poll, and what went wrong.
    pub(crate) fn polled(&mut self, answered: bool, problem: Option<String>) {
        self.contact.tried(answered);
        self.problem = problem;
    }

    /// The certificate that a person must say yes to, before the BMS speaks with the device.
    pub fn certificate(&self) -> Option<&Certificate> {
        self.certificate.as_ref()
    }

    pub(crate) fn shows(&mut self, certificate: Option<Certificate>) {
        self.certificate = certificate;
    }

    pub(crate) fn point_mut(&mut self, index: usize) -> &mut Point {
        &mut self.points[index]
    }
}

impl Point {
    pub fn config(&self) -> &config::Point {
        &self.config
    }

    pub fn quality(&self) -> Quality {
        self.contact.quality()
    }

    /// The last value that was read, however old it is.
    pub fn last(&self) -> Option<Reading> {
        self.last
    }

    /// What the BMS wants the point to stay at, if it has decided anything.
    pub fn asked_for(&self) -> Option<Value> {
        let lasting = self.decision.as_ref().filter(|it| !it.is_momentary);
        match lasting?.order {
            Order::Write(value) => Some(value),
            Order::LetGo => None,
        }
    }

    /// What the BMS wants, while the last value that was read is something else.
    pub fn difference(&self) -> Option<Value> {
        let read = self.last.map(|it| it.value);
        self.asked_for().filter(|&asked| Some(asked) != read)
    }

    /// Why the device did not accept what the BMS wants.
    pub fn refusal(&self) -> Option<&str> {
        match &self.decision.as_ref()?.progress {
            Progress::Refused(why) => Some(why),
            _ => None,
        }
    }

    fn ask(&mut self, order: Order, is_momentary: bool) {
        self.decision = Some(Decision {
            order,
            progress: Progress::Waiting,
            is_momentary,
        });
    }

    pub(crate) fn read(&mut self, value: Value, at: SystemTime) {
        self.last = Some(Reading { value, at });
        self.contact.tried(true);
    }

    pub(crate) fn not_read(&mut self) {
        self.contact.tried(false);
    }

    /// What to tell the device now, just after the point was read.
    pub(crate) fn next_order(&mut self) -> Option<Order> {
        let is_fresh = self.contact.failed == 0;
        let read = self.last.map(|it| it.value).filter(|_| is_fresh);
        let decision = self.decision.as_mut()?;
        let order = decision.order;
        match decision.progress {
            Progress::Waiting => {}
            Progress::Unanswered { before } => {
                // Nobody knows if it was done, until it can be read.
                let read = read?;
                // To let go twice does no harm, and nobody could see that it was done.
                let Order::Write(value) = order else {
                    return Some(order);
                };
                // A value that has changed means that it was done, and perhaps that
                // someone else has written after that.
                if read == value || before.is_some_and(|it| it != read) {
                    decision.progress = Progress::Written;
                    return None;
                }
            }
            Progress::Written | Progress::Refused(_) => return None,
        }
        Some(order)
    }

    /// The device has done what [`Self::next_order`] said.
    pub(crate) fn written(&mut self) {
        let has_priorities = self.has_priorities();
        match &mut self.decision {
            // The device can only take back what is written at the lowest priority, so the BMS
            // lets go of the switch itself. It does that at the next poll, because the device
            // must have time to see it.
            Some(it) if it.is_momentary && has_priorities && it.order != Order::LetGo => {
                it.order = Order::LetGo;
                it.progress = Progress::Waiting;
            }
            _ => self.progress(Progress::Written),
        }
    }

    pub(crate) fn write_refused(&mut self, why: String) {
        self.progress(Progress::Refused(why));
    }

    pub(crate) fn write_unanswered(&mut self) {
        let is_fresh = self.contact.failed == 0;
        let before = self.last.map(|it| it.value).filter(|_| is_fresh);
        self.progress(Progress::Unanswered { before });
    }

    fn progress(&mut self, progress: Progress) {
        if let Some(decision) = &mut self.decision {
            decision.progress = progress;
        }
    }

    fn has_priorities(&self) -> bool {
        matches!(self.config.place, Place::Object { .. })
    }

    fn check_writable(&self) -> Result<(), CannotDecide> {
        match self.config.access {
            Access::Read => Err(CannotDecide::ReadOnly),
            Access::ReadWrite => Ok(()),
        }
    }

    /// The nearest value that the BMS can ask for.
    fn rounded(&self, value: Value) -> Result<Value, CannotDecide> {
        self.check_writable()?;
        let config = &self.config;
        match (config.kind, value) {
            (Kind::Switch, Value::Switch(_)) => Ok(value),
            (Kind::Number, Value::Number(number)) => {
                let steps = (number / config.step).round();
                let fits = match &config.place {
                    // It has 16 bits.
                    Place::Register { .. } => {
                        (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&steps)
                    }
                    Place::Object { .. } => true,
                    Place::Node { data_type, .. } => {
                        let (min, max) = data_type.limits();
                        (min..=max).contains(&number)
                    }
                };
                if fits && (config.min..=config.max).contains(&number) {
                    Ok(Value::Number(in_steps(steps, config.step)))
                } else {
                    Err(CannotDecide::OutOfRange)
                }
            }
            _ => Err(CannotDecide::WrongKind),
        }
    }

    /// A value of this point with its unit, and as many decimals as it can have.
    fn show(&self, value: Value) -> String {
        match value {
            Value::Switch(true) => "on".to_owned(),
            Value::Switch(false) => "off".to_owned(),
            Value::Number(number) => {
                let decimals = (-self.config.step.log10()).ceil().max(0.0) as usize;
                match &self.config.unit {
                    Some(unit) => format!("{number:.decimals$} {unit}"),
                    None => format!("{number:.decimals$}"),
                }
            }
        }
    }
}

/// So many steps, as a number.
pub(crate) fn in_steps(steps: f64, step: f64) -> f64 {
    // 213 / 10 is 21.3, but 213 * 0.1 is 21.300000000000001.
    if step < 1.0 {
        steps / (1.0 / step)
    } else {
        steps * step
    }
}

impl Contact {
    fn tried(&mut self, answered: bool) {
        if answered {
            self.ever = true;
            self.failed = 0;
        } else {
            self.failed = self.failed.saturating_add(1);
        }
    }

    fn quality(self) -> Quality {
        if self.failed >= self.tries {
            Quality::Silent
        } else if self.ever {
            Quality::Online
        } else {
            Quality::NeverRead
        }
    }
}

impl fmt::Display for Quality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Online => "online",
            Self::Silent => "silent",
            Self::NeverRead => "never read",
        })
    }
}

/// For example `silent (no answer within 1 s)`.
impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.quality())?;
        match &self.problem {
            Some(problem) => write!(f, " ({problem})"),
            None => Ok(()),
        }
    }
}

/// For example `21.0 °C`, or `23.0 °C, but the BMS asked for 22.0 °C`.
impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.last, self.quality()) {
            (Some(last), Quality::Silent) => write!(f, "{}, silent", self.show(last.value))?,
            (Some(last), _) => f.write_str(&self.show(last.value))?,
            (None, _) => f.write_str("never read")?,
        }
        if let Some(asked) = self.difference() {
            write!(f, ", but the BMS asked for {}", self.show(asked))?;
        }
        match self.refusal() {
            Some(why) => write!(f, " (refused: {why})"),
            None => Ok(()),
        }
    }
}

impl fmt::Display for CannotDecide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSuchPoint => "there is no such point",
            Self::ReadOnly => "the point can only be read",
            Self::WrongKind => "a number was given for a switch, or a switch for a number",
            Self::OutOfRange => "the value is out of range",
            Self::NoPriorities => "the point has no priorities, so the last value would stay",
        })
    }
}

impl std::error::Error for CannotDecide {}
