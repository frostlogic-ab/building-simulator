//! Reads and writes a device over OPC UA. No other file knows which library speaks the protocol.
//!
//! [`Client::poll`] has the same interface as those for Modbus and BACnet. The first time, it
//! reads every point and subscribes to each: the device then says itself when a value has changed
//! by half a step of the point or more.
//!
//! A device sends its notices some time after a change, in real time. When the building goes no
//! faster than that, it is enough to take in those that have come. A poll then asks for only one
//! point, another one each time. That shows whether the device still answers, because one without
//! a change says nothing, and makes up for a notice that was lost.
//!
//! A simulated building can go 600 times as fast. A minute has gone by there before a notice is
//! here, so each poll then asks for every point. The building waits for the answers, and they are
//! of this moment. A notice that is still on its way tells of an earlier one, so it never takes
//! the place of an answer that came after it.
//!
//! A device proves who it is with a certificate. [`Security`] says which ones the BMS trusts. Until
//! a person has said yes to that of a device, the BMS does not begin a session with it.

pub mod browse;
mod connection;
mod security;
mod values;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use opcua::client::SubscriptionCallbacks;
use opcua::types::{
    AttributeId, DataChangeFilter, DataChangeTrigger, DataValue, DeadbandType, ExtensionObject,
    MonitoredItemCreateRequest, MonitoringMode, MonitoringParameters, NodeId, ReadValueId,
    StatusCode, TimestampsToReturn, WriteValue,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::config::{self, Kind, Place, VariableType};
use crate::points::{Device, Order, Value};
use crate::poller::{self, Answer, Said};
pub use connection::Caller;
use connection::{Connection, Failed};
pub use security::{Certificate, FOLDER_VARIABLE, Security};

/// How many variables one request asks for at first. A device can take fewer.
const AT_ONCE: usize = 100;

/// How often a device sends what has changed.
const PUBLISHED: Duration = Duration::from_millis(250);
/// After how many of these times a device says that it is still there.
const KEEP_ALIVE: u32 = 20;
/// After how many of them it forgets a BMS that says nothing.
const LIFETIME: u32 = 240;

/// How much faster than real time the building may have gone since the last poll, when the
/// notices still say what is true now.
const LATE: Duration = Duration::from_millis(500);

/// What a device was asked, or what it said without being asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub service: Service,
    /// The ids of the nodes. Always their value.
    pub nodes: Vec<String>,
    /// What is written.
    pub value: Option<Value>,
}

/// The names that the standard has for the requests.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "OpcUaService")]
pub enum Service {
    GetEndpoints,
    CreateSession,
    CreateSubscription,
    CreateMonitoredItems,
    /// The device says which values have changed.
    Publish,
    Read,
    Write,
}

/// Speaks with one device.
pub(crate) struct Client {
    caller: Arc<Caller>,
    address: SocketAddr,
    /// In the order of the points.
    nodes: Vec<Target>,
    /// `None` when the BMS must connect first.
    link: Option<Link>,
    /// The point to ask for when notices tell the others.
    turn: usize,
    /// How many variables it takes at once.
    at_once: usize,
    said: Vec<Said>,
}

/// The node of a point.
#[derive(Clone)]
struct Target {
    id: String,
    /// `None` when there can be no such node.
    node: Option<NodeId>,
    data_type: VariableType,
    kind: Kind,
    /// The smallest change that matters.
    step: f64,
}

/// What the BMS has with a device that answers.
struct Link {
    connection: Connection,
    /// For each point.
    points: Vec<Followed>,
    notices: Arc<Mutex<Notices>>,
    /// The number of the subscription that these come from.
    subscription: Option<u32>,
    /// When everything was read last, and what time it was then for the BMS.
    last: Option<(Instant, SystemTime)>,
}

#[derive(Clone, Debug, Default)]
struct Followed {
    /// The last value, or why there is none.
    known: Option<Result<Value, String>>,
    /// Whether the device says when it changes.
    has_notices: bool,
}

/// What the device has said since the last poll.
#[derive(Default)]
struct Notices {
    /// The last one about each point, by its handle.
    values: BTreeMap<u32, DataValue>,
    /// Whether the device has ended the subscription.
    is_over: bool,
}

impl Client {
    pub(crate) fn new(device: &config::Device, caller: Arc<Caller>) -> Self {
        let nodes = device.points.iter().filter_map(|point| match &point.place {
            Place::Node { node_id, data_type } => Some(Target {
                id: node_id.clone(),
                node: node_id.parse().ok(),
                data_type: *data_type,
                kind: point.kind,
                step: point.step,
            }),
            Place::Register { .. } | Place::Object { .. } => None,
        });
        Self {
            caller,
            address: device.address(),
            nodes: nodes.collect(),
            link: None,
            turn: 0,
            at_once: AT_ONCE,
            said: Vec::new(),
        }
    }

    /// What was said since the last time.
    pub(crate) fn said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }

    /// It returns when the device has answered or run out of time.
    pub(crate) async fn poll(&mut self, device: &mut Device, now: SystemTime) {
        let had_link = self.link.is_some();
        let mut followed = self.follow(now).await;
        if had_link && matches!(followed, Err(Failed::Broken(_))) {
            // The device may have started again.
            followed = self.follow(now).await;
        }
        let mut link = match followed {
            Ok(link) => link,
            Err(why) => {
                for index in 0..self.nodes.len() {
                    device.point_mut(index).not_read();
                }
                device.polled(false, Some(why.to_string()));
                device.shows(match why {
                    Failed::Untrusted(certificate) => Some(*certificate),
                    _ => None,
                });
                return;
            }
        };
        device.shows(None);
        let mut problem = None;
        for (index, followed) in link.points.iter().enumerate() {
            let point = device.point_mut(index);
            match &followed.known {
                Some(Ok(value)) => point.read(*value, now),
                Some(Err(why)) => {
                    problem = Some(format!("cannot read {}: {why}", point.config().place));
                    point.not_read();
                }
                None => point.not_read(),
            }
        }
        match self.write(&mut link, device, now).await {
            Ok(()) => self.link = Some(link),
            Err(why) => problem = Some(format!("after a write: {why}")),
        }
        device.polled(true, problem);
    }

    /// Learns the last value of every point.
    async fn follow(&mut self, now: SystemTime) -> Result<Link, Failed> {
        let known = self.link.take().filter(|it| it.connection.is_open());
        let mut link = match known {
            Some(link) => link,
            None => self.start().await?,
        };
        let begun = Instant::now();
        self.take_notices(&mut link);
        // A device that counts the time between two notices by the clock of the building would say
        // nothing until it is as late there as before.
        let has_gone_back = link.last.is_some_and(|(_, last)| now < last);
        if link.lock().is_over || has_gone_back {
            self.subscribe(&mut link).await?;
        }
        let points = 0..self.nodes.len();
        let due: Vec<usize> = if link.is_in_step(begun, now) {
            let turn = self.turn % self.nodes.len().max(1);
            self.turn = turn + 1;
            points
                .filter(|&it| it == turn || !link.points[it].has_notices)
                .collect()
        } else {
            points.collect()
        };
        self.read(&mut link, &due).await?;
        link.last = Some((begun, now));
        Ok(link)
    }

    /// Connects to the device, and subscribes to every point.
    async fn start(&mut self) -> Result<Link, Failed> {
        let (from, endpoint) = self.caller.choose(self.address).await;
        self.note(from, Service::GetEndpoints, &[], done(&endpoint));
        let (from, connection) = self.caller.connect(self.address, endpoint?).await;
        self.note(from, Service::CreateSession, &[], done(&connection));
        let mut link = Link {
            connection: connection?,
            points: vec![Followed::default(); self.nodes.len()],
            notices: Arc::default(),
            subscription: None,
            last: None,
        };
        self.subscribe(&mut link).await?;
        Ok(link)
    }

    /// Asks for notices about every point. Those of which the device sends none are read at every
    /// poll.
    async fn subscribe(&mut self, link: &mut Link) -> Result<(), Failed> {
        let notices = Arc::default();
        link.notices = Arc::clone(&notices);
        link.points.iter_mut().for_each(|it| it.has_notices = false);

        let callbacks = {
            let of_values = Arc::clone(&notices);
            SubscriptionCallbacks::new(
                move |_| lock(&notices).is_over = true,
                move |value, item| {
                    let mut notices = lock(&of_values);
                    notices.values.insert(item.client_handle(), value);
                },
                |_, _| {},
            )
        };
        let session = Arc::clone(&link.connection.session);
        if let Some(old) = link.subscription.take() {
            // It may be over in any case.
            let _ = session.delete_subscription(old).await;
        }
        let asked =
            session.create_subscription(PUBLISHED, LIFETIME, KEEP_ALIVE, 0, 0, true, callbacks);
        let subscription = asked.await.map_err(|it| self.caller.failed(it.status()));
        let from = link.connection.from;
        self.note(from, Service::CreateSubscription, &[], done(&subscription));
        let subscription = match subscription {
            Err(Failed::Refused(_)) => return Ok(()),
            subscription => subscription?,
        };
        link.subscription = Some(subscription);

        let all: Vec<usize> = (0..self.nodes.len()).collect();
        for points in all.chunks(self.at_once) {
            // A device decides itself how much a number must change, unless it is told. Not every
            // one can be told.
            let mut left = points.to_vec();
            for is_told in [true, false] {
                left.retain(|&it| self.nodes[it].node.is_some());
                if left.is_empty() {
                    break;
                }
                let items = left.iter().map(|&it| self.nodes[it].item(it, is_told));
                let asked = session.create_monitored_items(
                    subscription,
                    TimestampsToReturn::Neither,
                    items.collect(),
                );
                let asked = asked.await.map_err(|it| self.caller.failed(it.status()));
                let service = Service::CreateMonitoredItems;
                self.note(from, service, &left, done(&asked));
                let created = match asked {
                    Err(Failed::Refused(_)) => break,
                    created => created?,
                };
                for (&index, it) in left.iter().zip(&created) {
                    link.points[index].has_notices = it.result.status_code.is_good();
                }
                left.retain(|&it| !link.points[it].has_notices);
            }
        }
        Ok(())
    }

    /// Asks for the value of these points.
    ///
    /// # Errors
    /// Why there was no answer. One that says no is an answer.
    async fn read(&mut self, link: &mut Link, points: &[usize]) -> Result<(), Failed> {
        let mut left = points.to_vec();
        left.retain(|&it| {
            let is_possible = self.nodes[it].node.is_some();
            if !is_possible {
                link.points[it].known = Some(Err("there can be no such node".to_owned()));
            }
            is_possible
        });
        while !left.is_empty() {
            let points = &left[..left.len().min(self.at_once)];
            let nodes = points.iter().filter_map(|&it| self.nodes[it].node.clone());
            let nodes: Vec<_> = nodes.map(ReadValueId::new_value).collect();
            let session = &link.connection.session;
            let answer = session.read(&nodes, TimestampsToReturn::Neither, 0.0).await;
            if let Err(error) = &answer
                && error.status() == StatusCode::BadTooManyOperations
                && points.len() > 1
            {
                self.at_once = points.len() / 2;
                continue;
            }
            let answer = answer.map_err(|it| self.caller.failed(it.status()));
            let answer = answer.map(|answer| {
                let mut answer = answer.iter();
                let values = points.iter().map(|&it| match answer.next() {
                    Some(value) => values::read(self.nodes[it].kind, value),
                    None => Err("the answer does not fit the request".to_owned()),
                });
                values.collect::<Vec<_>>()
            });
            let shown = answer.as_ref().map(|it| {
                let values = it.iter().map(|it| it.clone().ok());
                values.collect()
            });
            self.note(link.connection.from, Service::Read, points, shown);
            match answer {
                Ok(answer) => {
                    for (&index, value) in points.iter().zip(answer) {
                        link.points[index].known = Some(value);
                    }
                }
                Err(Failed::Refused(why)) => {
                    for &index in points {
                        link.points[index].known = Some(Err(why.clone()));
                    }
                }
                Err(why) => return Err(why),
            }
            left.drain(..points.len());
        }
        Ok(())
    }

    /// Takes in the notices that have come.
    fn take_notices(&mut self, link: &mut Link) {
        let values = std::mem::take(&mut link.lock().values);
        let mut points = Vec::new();
        for (handle, value) in values {
            let Some(index) = index_of(handle).filter(|it| *it < self.nodes.len()) else {
                continue;
            };
            link.points[index].known = Some(values::read(self.nodes[index].kind, &value));
            points.push(index);
        }
        if !points.is_empty() {
            let shown = points.iter().map(|&it| link.points[it].known.clone()?.ok());
            let shown = Ok(shown.collect());
            self.note(link.connection.from, Service::Publish, &points, shown);
        }
    }

    /// Writes what was decided, each point on its own, so that the traffic shows what came of
    /// each. Then it reads what they became, which can be something else.
    ///
    /// # Errors
    /// Why there was no answer. Then nobody knows if the value was written.
    async fn write(
        &mut self,
        link: &mut Link,
        device: &mut Device,
        now: SystemTime,
    ) -> Result<(), Failed> {
        let mut accepted = Vec::new();
        for index in 0..self.nodes.len() {
            let target = self.nodes[index].clone();
            let point = device.point_mut(index);
            // Nobody can let go of a variable: it has no priorities.
            let (Some(Order::Write(value)), Some(node)) = (point.next_order(), target.node) else {
                continue;
            };
            let written = WriteValue {
                node_id: node,
                attribute_id: AttributeId::Value as u32,
                value: DataValue::value_only(values::written(target.data_type, value)),
                ..WriteValue::default()
            };
            let answer = link.connection.session.write(&[written]).await;
            let answer = answer.map_err(|it| self.caller.failed(it.status()));
            let answer = answer.and_then(|it| match it.first() {
                Some(status) if status.is_good() => Ok(Vec::new()),
                Some(status) => Err(Failed::Refused(values::words(*status))),
                None => Err(Failed::Refused(
                    "the answer does not fit the request".to_owned(),
                )),
            });
            let asked = Asked {
                service: Service::Write,
                nodes: vec![target.id],
                value: Some(value),
            };
            self.note_asked(link.connection.from, asked, answer.as_ref().map(Vec::clone));
            match answer {
                Ok(_) => {
                    point.written();
                    accepted.push(index);
                }
                Err(Failed::Refused(why)) => point.write_refused(why),
                Err(why) => {
                    point.write_unanswered();
                    return Err(why);
                }
            }
        }
        self.read(link, &accepted).await?;
        for index in accepted {
            if let Some(Ok(value)) = link.points[index].known {
                device.point_mut(index).read(value, now);
            }
        }
        Ok(())
    }

    fn note(
        &mut self,
        from: Option<SocketAddr>,
        service: Service,
        points: &[usize],
        answer: Result<Vec<Option<Value>>, &Failed>,
    ) {
        let nodes = points.iter().map(|&it| self.nodes[it].id.clone());
        let asked = Asked {
            service,
            nodes: nodes.collect(),
            value: None,
        };
        self.note_asked(from, asked, answer);
    }

    fn note_asked(
        &mut self,
        from: Option<SocketAddr>,
        asked: Asked,
        answer: Result<Vec<Option<Value>>, &Failed>,
    ) {
        let answered = matches!(
            answer,
            Ok(_) | Err(Failed::Refused(_) | Failed::Untrusted(_))
        );
        self.said.push(Said {
            from,
            request: poller::Asked::OpcUa(asked),
            answer: answer.map(Answer::Values).map_err(Failed::to_string),
            answered,
        });
    }
}

impl Target {
    /// Asks for notices about it. When the device `is_told` how much a number must change, a
    /// change of one step is always enough.
    fn item(&self, index: usize, is_told: bool) -> MonitoredItemCreateRequest {
        let filter = DataChangeFilter {
            trigger: DataChangeTrigger::StatusValue,
            deadband_type: DeadbandType::Absolute as u32,
            deadband_value: self.step / 2.0,
        };
        let has_filter = is_told && self.kind == Kind::Number;
        MonitoredItemCreateRequest {
            item_to_monitor: ReadValueId::new_value(self.node.clone().unwrap_or_default()),
            monitoring_mode: MonitoringMode::Reporting,
            requested_parameters: MonitoringParameters {
                client_handle: handle_of(index),
                sampling_interval: PUBLISHED.as_secs_f64() * 1000.0,
                filter: if has_filter {
                    ExtensionObject::from_message(filter)
                } else {
                    ExtensionObject::null()
                },
                // Only the last one matters.
                queue_size: 1,
                discard_oldest: true,
            },
        }
    }
}

impl Link {
    /// Whether the building has gone no faster than the notices can come since the last poll.
    fn is_in_step(&self, real: Instant, now: SystemTime) -> bool {
        self.last.is_some_and(|(last_real, last)| {
            // It can also have gone back to an earlier time.
            let gone = now.duration_since(last);
            gone.is_ok_and(|it| it <= real.duration_since(last_real) + LATE)
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Notices> {
        lock(&self.notices)
    }
}

fn lock(notices: &Mutex<Notices>) -> std::sync::MutexGuard<'_, Notices> {
    notices.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The number that the BMS gives a point in its subscriptions. 0 would be for the library to
/// choose.
fn handle_of(index: usize) -> u32 {
    u32::try_from(index + 1).unwrap_or(u32::MAX)
}

fn index_of(handle: u32) -> Option<usize> {
    usize::try_from(handle).ok()?.checked_sub(1)
}

/// The answer to a request for something else than values.
fn done<T>(answer: &Result<T, Failed>) -> Result<Vec<Option<Value>>, &Failed> {
    answer.as_ref().map(|_| Vec::new())
}
