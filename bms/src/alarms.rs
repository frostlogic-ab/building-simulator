//! The alarm list.
//!
//! There are three kinds of alarm: a number that is out of its limits or too far from
//! another one, a device
//! that says itself that something is wrong, and a device that does not answer. The
//! first two are in `alarms.json`, and every device has the last one.
//!
//! | State | The cause | A person has seen it |
//! |---|---|---|
//! | Active | is there | no |
//! | Back to normal | is gone | no |
//! | Acknowledged | is there | yes |
//!
//! When the cause is gone and a person has seen it, the alarm leaves the list. If
//! the cause comes back before that, it is a new alarm in the same place.
//!
//! Some devices also have to be told that a person has seen the alarm, and for
//! example do not start again before that. The acknowledge is then written to the
//! device. If the device refuses it, the alarm is active again and says why.
//!
//! What cannot be read does not change an alarm: nobody knows if the cause is still
//! there. The list is not stored, so a BMS that starts finds the alarms anew.

use std::fmt;
use std::iter;
use std::time::{Duration, SystemTime};

use schemars::JsonSchema;
use serde::Serialize;

use crate::config::{AlarmSettings, Condition, PointId, Priority, Project};
use crate::points::{Points, Quality, Value};

/// Every alarm that there can be, and the state of those that there are.
#[derive(Clone, Debug)]
pub struct Alarms {
    watched: Vec<Watched>,
}

/// An alarm in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Alarm {
    /// As in `alarms.json`, or `contact/` and the device.
    pub id: String,
    pub text: String,
    pub priority: Priority,
    pub device: String,
    /// `None` for a device that does not answer.
    pub point: Option<PointId>,
    pub state: State,
    /// When the BMS found the cause.
    pub since: SystemTime,
    /// Why the device did not accept the acknowledge.
    pub refusal: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "AlarmState")]
pub enum State {
    /// The cause is there, and nobody has acknowledged it.
    Active,
    /// The cause is gone, and nobody has acknowledged it.
    BackToNormal,
    /// A person has seen it. It leaves the list when the cause is gone.
    Acknowledged,
}

#[derive(Clone, Debug)]
struct Watched {
    id: String,
    text: String,
    priority: Priority,
    cause: Cause,
    raised: Option<Raised>,
    /// Since when a number has been on the other side of its limit than the alarm
    /// says.
    opposed: Option<SystemTime>,
}

#[derive(Clone, Debug)]
enum Cause {
    Point(Condition),
    /// This device is silent.
    NoContact(String),
}

/// The alarms that there were at some moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Memory(Vec<(Option<Raised>, Option<SystemTime>)>);

#[derive(Clone, Debug, PartialEq)]
struct Raised {
    state: State,
    since: SystemTime,
    refusal: Option<String>,
}

impl Alarms {
    pub fn new(project: &Project) -> Self {
        let settings = project.alarms.iter().map(|it| {
            let AlarmSettings {
                id,
                text,
                priority,
                condition,
            } = it.clone();
            (id, text, priority, Cause::Point(condition))
        });
        let contacts = project.devices.iter().map(|device| {
            let id = format!("contact/{}", device.id);
            let text = format!("No contact with {}", device.name);
            (
                id,
                text,
                Priority::High,
                Cause::NoContact(device.id.clone()),
            )
        });
        let watched = settings.chain(contacts);
        let watched = watched.map(|(id, text, priority, cause)| Watched {
            id,
            text,
            priority,
            cause,
            raised: None,
            opposed: None,
        });
        Self {
            watched: watched.collect(),
        }
    }

    /// The list, the oldest alarm first.
    pub fn list(&self) -> Vec<Alarm> {
        let mut list: Vec<_> = self.watched.iter().filter_map(Watched::alarm).collect();
        list.sort_by_key(|it| it.since);
        list
    }

    /// Looks at what was read at `now`.
    pub fn update(&mut self, points: &Points, now: SystemTime) {
        for it in &mut self.watched {
            it.update(points, now);
        }
    }

    /// What there is to remember of the list, for when the building goes back to this moment.
    pub fn memory(&self) -> Memory {
        let watched = self.watched.iter();
        Memory(watched.map(|it| (it.raised.clone(), it.opposed)).collect())
    }

    /// Puts the list back as it was. Without a memory, the alarms are found anew.
    pub fn go_back_to(&mut self, memory: Option<Memory>) {
        let memory = memory.map(|it| it.0).unwrap_or_default();
        let before = memory.into_iter().chain(iter::repeat((None, None)));
        for (it, (raised, opposed)) in self.watched.iter_mut().zip(before) {
            it.raised = raised;
            it.opposed = opposed;
        }
    }

    /// A person has seen the alarm. What the device must be told about it is written
    /// at the next poll.
    ///
    /// # Errors
    /// If it is not in the list.
    pub fn acknowledge(&mut self, id: &str, points: &mut Points) -> Result<(), String> {
        let mut watched = self.watched.iter_mut();
        let watched = watched.find(|it| it.id == id && it.raised.is_some());
        let watched = watched.ok_or_else(|| format!("there is no alarm {id:?} now"))?;
        if let Cause::Point(Condition::Device {
            acknowledge: Some(switch),
            ..
        }) = &watched.cause
        {
            let pressed = points.press(&switch.device, &switch.point);
            pressed.expect("the point is checked when the settings are read");
        }
        watched.raised = watched.raised.take().and_then(|it| match it.state {
            State::BackToNormal => None,
            State::Active | State::Acknowledged => Some(Raised {
                state: State::Acknowledged,
                refusal: None,
                ..it
            }),
        });
        Ok(())
    }
}

impl Watched {
    fn alarm(&self) -> Option<Alarm> {
        let raised = self.raised.as_ref()?;
        let (device, point) = match &self.cause {
            Cause::NoContact(device) => (device, None),
            Cause::Point(Condition::Limits { point, .. } | Condition::Device { point, .. }) => {
                (&point.device, Some(point.clone()))
            }
        };
        Some(Alarm {
            id: self.id.clone(),
            text: self.text.clone(),
            priority: self.priority,
            device: device.clone(),
            point,
            state: raised.state,
            since: raised.since,
            refusal: raised.refusal.clone(),
        })
    }

    /// If the alarm says that the cause is there.
    fn is_there(&self) -> bool {
        let raised = self.raised.as_ref();
        raised.is_some_and(|it| it.state != State::BackToNormal)
    }

    fn update(&mut self, points: &Points, now: SystemTime) {
        let was_there = self.is_there();
        match self.look(points, now) {
            Some(true) if !was_there => {
                self.raised = Some(Raised {
                    state: State::Active,
                    since: now,
                    refusal: None,
                });
            }
            Some(false) if was_there => {
                self.raised = self.raised.take().and_then(|it| match it.state {
                    State::Acknowledged => None,
                    State::Active | State::BackToNormal => Some(Raised {
                        state: State::BackToNormal,
                        ..it
                    }),
                });
            }
            _ => {}
        }
        if let Some(raised) = &mut self.raised
            && raised.state == State::Acknowledged
            && let Some(why) = self.cause.refusal(points)
        {
            raised.state = State::Active;
            raised.refusal = Some(why.to_owned());
        }
    }

    /// If the cause is there. `None` when nobody knows.
    fn look(&mut self, points: &Points, now: SystemTime) -> Option<bool> {
        let was_there = self.is_there();
        match &self.cause {
            Cause::NoContact(device) => match points.device(device)?.quality() {
                Quality::Silent => Some(true),
                Quality::Online => Some(false),
                Quality::NeverRead => None,
            },
            Cause::Point(Condition::Device { point, .. }) => match read_at(points, point, now)? {
                Value::Switch(is_on) => Some(is_on),
                Value::Number(_) => None,
            },
            Cause::Point(Condition::Limits {
                point,
                compared_to,
                below,
                above,
                delay,
            }) => {
                let read = |id| match read_at(points, id, now)? {
                    Value::Number(number) => Some(number),
                    Value::Switch(_) => None,
                };
                let other = compared_to.as_ref().map_or(Some(0.0), read);
                let Some((number, other)) = read(point).zip(other) else {
                    // Nobody knows where it was in the meantime.
                    self.opposed = None;
                    return None;
                };
                let number = number - other;
                let is_out = number < *below || number > *above;
                if is_out == was_there {
                    self.opposed = None;
                    return Some(is_out);
                }
                let since = *self.opposed.get_or_insert(now);
                let time = now.duration_since(since).unwrap_or_else(|_| {
                    // The clock was set back.
                    self.opposed = Some(now);
                    Duration::ZERO
                });
                if time < *delay {
                    return Some(was_there);
                }
                self.opposed = None;
                Some(is_out)
            }
        }
    }
}

impl Cause {
    /// Why the device did not accept the last acknowledge.
    fn refusal<'a>(&self, points: &'a Points) -> Option<&'a str> {
        let Self::Point(Condition::Device { acknowledge, .. }) = self else {
            return None;
        };
        let switch = acknowledge.as_ref()?;
        points.point(&switch.device, &switch.point)?.refusal()
    }
}

/// What the point was at `now`, if it could be read then.
fn read_at(points: &Points, id: &PointId, now: SystemTime) -> Option<Value> {
    let last = points.point(&id.device, &id.point)?.last()?;
    (last.at == now).then_some(last.value)
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Active => "active",
            Self::BackToNormal => "back to normal",
            Self::Acknowledged => "acknowledged",
        })
    }
}

/// For example `active: The filter is dirty`.
impl fmt::Display for Alarm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.state, self.text)?;
        match &self.refusal {
            Some(why) => write!(f, " (the device refused the acknowledge: {why})"),
            None => Ok(()),
        }
    }
}
