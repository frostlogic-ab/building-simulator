//! Reads and writes a device over BACnet/IP. No other file knows which library speaks the
//! protocol.
//!
//! [`Client::poll`] has the same interface as the one for Modbus. The first time, it reads every
//! point and subscribes to each: the device then says itself when a value has changed by a step
//! of the point or more. From then on a poll asks for only one point, another one each time.
//! That does three things:
//!
//! - It shows whether the device still answers. Without a change, a device says nothing, and that
//!   is the same as when it is gone.
//! - A device sends its notices before the answer to a request that came after the change. When the
//!   answer is there, so are they, at any speed of the building.
//! - A notice that was lost on the way is made up for when the turn comes to its point.
//!
//! A point whose device does not take a subscription is read at every poll instead.
//!
//! A subscription ends by itself, so it is renewed in time. That is in real time, as all time
//! limits of the network.
//!
//! What the BMS writes has a priority, which is a setting of the project. The device forgets it
//! when the BMS [lets go](crate::points::Points::let_go).

pub mod discovery;
mod network;
mod values;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bacnet_client::client::{CovEvent, CovPropertySubscription, Station};
use bacnet_types::constructed::{PropertyReference, ReadAccessSpecification};
use bacnet_types::enums::PropertyIdentifier as P;
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::TryRecvError;

use crate::config::{self, ObjectType, Place};
use crate::points::{Device, Order, Value};
use crate::poller::{self, Answer, Said};
pub use network::Network;
use network::{Connection, Failed};

/// How many objects one request asks for. The answer must fit in one message.
const AT_ONCE: usize = 25;

/// How many seconds a device sends notices, unless it is asked again.
const SUBSCRIBED: NonZeroU32 = NonZeroU32::new(300).unwrap();
/// When it is asked again.
const RENEWED: Duration = Duration::from_secs(120);

/// The share of a step that counts as one. BACnet has numbers of 32 bits, and in those, 15.9 is only
/// 0.0999994 more than 15.8.
const ALMOST: f64 = 0.9;

/// The number that the BMS has chosen for itself in its subscriptions.
const PROCESS: u32 = 1;

/// What a device was asked, or what it said without being asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub service: Service,
    /// Always their present value.
    pub objects: Vec<Object>,
    /// What is written. `None` lets go.
    pub value: Option<Value>,
    /// Of a write.
    pub priority: Option<u8>,
}

/// One object of a device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub object_type: ObjectType,
    pub instance: u32,
}

/// The names that the standard has for the requests.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Service {
    WhoIs,
    ReadProperty,
    ReadPropertyMultiple,
    SubscribeCov,
    SubscribeCovProperty,
    /// The device says that a value has changed.
    CovNotification,
    WriteProperty,
}

/// Speaks with one device.
pub(crate) struct Client {
    network: Arc<Network>,
    number: u32,
    priority: u8,
    /// In the order of the points.
    objects: Vec<Target>,
    /// `None` when the device must be found first.
    link: Option<Link>,
    /// Whether it did not answer the last time, and so may be somewhere else now.
    is_lost: bool,
    /// The point to ask for at the next poll.
    turn: usize,
    said: Vec<Said>,
}

/// The object of a point.
#[derive(Clone, Copy)]
struct Target {
    object: Object,
    /// `None` when there can be no such object.
    identifier: Option<ObjectIdentifier>,
    /// How much a number must change before the device says so.
    increment: f32,
}

/// What the BMS has with a device that answers.
struct Link {
    connection: Arc<Connection>,
    station: Station,
    notices: Receiver<CovEvent>,
    /// For each point.
    points: Vec<Followed>,
    renew_at: Instant,
}

#[derive(Clone, Debug, Default)]
struct Followed {
    /// The last value, or why there is none.
    known: Option<Result<Value, String>>,
    /// Whether the device says when it changes.
    has_notices: bool,
}

impl Client {
    pub(crate) fn new(device: &config::Device, network: Arc<Network>, priority: u8) -> Self {
        let objects = device.points.iter().filter_map(|point| match point.place {
            Place::Object {
                object_type,
                instance,
            } => Some(Target {
                object: Object {
                    object_type,
                    instance,
                },
                identifier: values::identifier(object_type, instance),
                increment: (ALMOST * point.step) as f32,
            }),
            Place::Register { .. } => None,
        });
        Self {
            network,
            // The project has checked that there is one.
            number: device.number.unwrap_or_default(),
            priority,
            objects: objects.collect(),
            link: None,
            is_lost: false,
            turn: 0,
            said: Vec::new(),
        }
    }

    /// What was said since the last time.
    pub(crate) fn said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }

    /// It returns when the device has answered or run out of time.
    pub(crate) async fn poll(&mut self, device: &mut Device, now: SystemTime) {
        let mut link = match self.follow(now).await {
            Ok(link) => link,
            Err(why) => {
                self.is_lost = true;
                for index in 0..self.objects.len() {
                    device.point_mut(index).not_read();
                }
                device.polled(false, Some(why));
                return;
            }
        };
        self.is_lost = false;
        let mut problem = None;
        for (index, followed) in link.points.iter().enumerate() {
            let point = device.point_mut(index);
            match &followed.known {
                Some(Ok(value)) => point.read(*value, now),
                Some(Err(why)) => {
                    let place = point.config().place;
                    problem = Some(format!("cannot read {place}: {why}"));
                    point.not_read();
                }
                None => point.not_read(),
            }
        }
        match self.write(&mut link, device, now).await {
            Ok(()) => self.link = Some(link),
            Err(why) => {
                self.is_lost = true;
                problem = Some(format!("after a write: {why}"));
            }
        }
        device.polled(true, problem);
    }

    /// Learns the last value of every point.
    async fn follow(&mut self, now: SystemTime) -> Result<Link, String> {
        let connection = self.network.connect(Some(now)).await?;
        let known = self.link.take();
        let known = known.filter(|it| Arc::ptr_eq(&it.connection, &connection));
        let is_new = known.is_none();
        let mut link = match known {
            Some(link) => link,
            None => self.start(connection).await?,
        };

        let all: Vec<usize> = (0..self.objects.len()).collect();
        if is_new {
            self.read(&mut link, &all).await?;
        }
        if is_new || Instant::now() >= link.renew_at {
            self.subscribe(&mut link).await?;
            link.renew_at = Instant::now() + RENEWED;
        }
        let without: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&it| !link.points[it].has_notices)
            .collect();
        if !without.is_empty() && !is_new {
            self.read(&mut link, &without).await?;
        }
        // The answer to any request says that the notices are here too.
        if without.is_empty() || is_new {
            let index = self.turn % all.len().max(1);
            self.turn = index + 1;
            self.read(&mut link, all.get(index..=index).unwrap_or_default())
                .await?;
        }
        Ok(link)
    }

    /// Finds the device.
    async fn start(&mut self, connection: Arc<Connection>) -> Result<Link, String> {
        let found = self.network.find(&connection, self.number, self.is_lost);
        let found = found.await;
        self.note(
            &connection,
            Service::WhoIs,
            &[],
            found.as_ref().map(|_| Vec::new()),
        );
        Ok(Link {
            station: found.map_err(|why| why.to_string())?,
            notices: connection.client.cov_notifications(),
            points: vec![Followed::default(); self.objects.len()],
            renew_at: Instant::now(),
            connection,
        })
    }

    /// Asks for the present value of these points.
    ///
    /// # Errors
    /// Why there was no answer. One that says no is an answer.
    async fn read(&mut self, link: &mut Link, points: &[usize]) -> Result<(), String> {
        for points in points.chunks(AT_ONCE) {
            let read = if points.len() == 1 {
                Err(Failed::Refused(String::new()))
            } else {
                self.read_together(link, points).await
            };
            match read {
                Ok(()) => {}
                Err(Failed::NoAnswer(why)) => return Err(why),
                // A small device may only know the simple request.
                Err(Failed::Refused(_)) => {
                    for &index in points {
                        self.read_alone(link, index).await?;
                    }
                }
            }
        }
        Ok(())
    }

    async fn read_together(&mut self, link: &mut Link, points: &[usize]) -> Result<(), Failed> {
        let identifiers = points.iter().map(|&it| self.objects[it].identifier);
        let asked = identifiers.flatten().map(|it| ReadAccessSpecification {
            object_identifier: it,
            list_of_property_references: vec![PropertyReference {
                property_identifier: P::PRESENT_VALUE,
                property_array_index: None,
            }],
        });
        let client = &link.connection.client;
        let answer = client.read_property_multiple(&link.station, asked.collect());
        let answer = answer.await.map_err(|error| self.network.failed(&error));
        self.take_notices(link);
        let answer = answer.map(|it| {
            let mut answered = it.list_of_read_access_results.into_iter();
            let values = points.iter().map(|&index| {
                let target = self.objects[index];
                if target.identifier.is_none() {
                    return Err("there can be no such object".to_owned());
                }
                // They come in the order of the request.
                let read = answered
                    .next()
                    .filter(|it| Some(it.object_identifier) == target.identifier);
                let read = read.and_then(|it| it.list_of_results.into_iter().next());
                match read.map(|it| (it.property_value, it.error)) {
                    Some((Some(encoded), _)) => target.value(&encoded),
                    Some((None, Some((_, code)))) => Err(code.to_string()),
                    _ => Err("the answer does not fit the request".to_owned()),
                }
            });
            values.collect::<Vec<_>>()
        });
        let service = Service::ReadPropertyMultiple;
        let shown = answer
            .as_ref()
            .map(|it| it.iter().map(|it| it.clone().ok()).collect());
        self.note(&link.connection, service, points, shown);
        for (&index, value) in points.iter().zip(answer?) {
            link.points[index].known = Some(value);
        }
        Ok(())
    }

    async fn read_alone(&mut self, link: &mut Link, index: usize) -> Result<(), String> {
        let target = self.objects[index];
        let Some(identifier) = target.identifier else {
            link.points[index].known = Some(Err("there can be no such object".to_owned()));
            return Ok(());
        };
        let client = &link.connection.client;
        let answer = client.read_property(&link.station, identifier, P::PRESENT_VALUE, None);
        let answer = answer.await.map_err(|error| self.network.failed(&error));
        self.take_notices(link);
        let answer =
            answer.and_then(|it| target.value(&it.property_value).map_err(Failed::Refused));
        let shown = answer.as_ref().map(|it| vec![Some(*it)]);
        self.note(&link.connection, Service::ReadProperty, &[index], shown);
        link.points[index].known = Some(match answer {
            Ok(value) => Ok(value),
            Err(Failed::Refused(why)) => Err(why),
            Err(Failed::NoAnswer(why)) => return Err(why),
        });
        Ok(())
    }

    /// Asks for notices about every point, or asks again.
    async fn subscribe(&mut self, link: &mut Link) -> Result<(), String> {
        for (index, target) in self.objects.clone().into_iter().enumerate() {
            let Some(identifier) = target.identifier else {
                continue;
            };
            let client = &link.connection.client;
            let is_analog = matches!(
                target.object.object_type,
                ObjectType::AnalogInput | ObjectType::AnalogOutput | ObjectType::AnalogValue
            );
            // A device decides itself how much a number must change, unless it is told. What it
            // chooses can be far more than what matters here.
            let (service, answer) = if is_analog {
                let subscription = CovPropertySubscription {
                    subscriber_process_identifier: PROCESS,
                    monitored_object_identifier: identifier,
                    monitored_property_identifier: P::PRESENT_VALUE,
                    monitored_property_array_index: None,
                    confirmed: false,
                    lifetime: SUBSCRIBED,
                    cov_increment: Some(target.increment),
                };
                let asked = client.subscribe_cov_property(&link.station, subscription);
                (Service::SubscribeCovProperty, asked.await)
            } else {
                let lifetime = Some(SUBSCRIBED.get());
                let station = &link.station;
                let asked = client.subscribe_cov(station, PROCESS, identifier, false, lifetime);
                (Service::SubscribeCov, asked.await)
            };
            let answer = answer.map_err(|error| self.network.failed(&error));
            let shown = answer.as_ref().map(|()| Vec::new());
            self.note(&link.connection, service, &[index], shown);
            link.points[index].has_notices = match answer {
                Ok(()) => true,
                Err(Failed::Refused(_)) => false,
                Err(Failed::NoAnswer(why)) => return Err(why),
            };
        }
        Ok(())
    }

    /// Takes in the notices that have come.
    fn take_notices(&mut self, link: &mut Link) {
        loop {
            let event = match link.notices.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Lagged(_)) => {
                    // Some are lost. At the next poll, everything is read again.
                    link.points.iter_mut().for_each(|it| it.has_notices = false);
                    link.renew_at = Instant::now();
                    continue;
                }
                Err(TryRecvError::Empty | TryRecvError::Closed) => return,
            };
            if event.subscriber_process_identifier() != PROCESS
                || !link.station.is_source_of(&event, None)
            {
                continue;
            }
            let CovEvent::Object(notice) = event else {
                continue;
            };
            let notice = notice.notification;
            let monitored = Some(notice.monitored_object_identifier);
            let mut targets = self.objects.iter();
            let Some(index) = targets.position(|it| it.identifier == monitored) else {
                continue;
            };
            let mut values = notice.list_of_values.iter();
            let present = values.find(|it| it.property_identifier == P::PRESENT_VALUE);
            let Some(present) = present else { continue };
            let Ok(value) = self.objects[index].value(&present.value) else {
                continue;
            };
            link.points[index].known = Some(Ok(value));
            let shown = Ok::<_, &Failed>(vec![Some(value)]);
            self.note(&link.connection, Service::CovNotification, &[index], shown);
        }
    }

    /// Writes what was decided, each point on its own, so that one that is refused does not stop
    /// the others. Then it reads what they became, which can be something else.
    ///
    /// # Errors
    /// Why there was no answer. Then nobody knows if the value was written.
    async fn write(
        &mut self,
        link: &mut Link,
        device: &mut Device,
        now: SystemTime,
    ) -> Result<(), String> {
        let mut accepted = Vec::new();
        for (index, target) in self.objects.clone().into_iter().enumerate() {
            let point = device.point_mut(index);
            let (Some(order), Some(identifier)) = (point.next_order(), target.identifier) else {
                continue;
            };
            let value = match order {
                Order::Write(value) => Some(value),
                Order::LetGo => None,
            };
            let property = match value {
                Some(value) => values::written(target.object.object_type, value),
                None => PropertyValue::Null,
            };
            let answer = self.write_property(link, identifier, &property).await;
            let answer = answer.map_err(|error| self.network.failed(&error));
            let asked = Asked {
                service: Service::WriteProperty,
                objects: vec![target.object],
                value,
                priority: Some(self.priority),
            };
            let shown = answer.as_ref().map(|()| Vec::new());
            self.note_asked(&link.connection, asked, shown);
            match answer {
                Ok(()) => {
                    point.written();
                    accepted.push(index);
                }
                Err(Failed::Refused(why)) => point.write_refused(why),
                Err(Failed::NoAnswer(why)) => {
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

    async fn write_property(
        &self,
        link: &Link,
        object: ObjectIdentifier,
        value: &PropertyValue,
    ) -> Result<(), Error> {
        let encoded = values::encode(value)?;
        let (client, priority) = (&link.connection.client, Some(self.priority));
        let station = &link.station;
        client
            .write_property(station, object, P::PRESENT_VALUE, None, encoded, priority)
            .await
    }

    fn note(
        &mut self,
        connection: &Connection,
        service: Service,
        points: &[usize],
        answer: Result<Vec<Option<Value>>, &Failed>,
    ) {
        let objects = points.iter().map(|&it| self.objects[it].object);
        let asked = Asked {
            service,
            objects: objects.collect(),
            value: None,
            priority: None,
        };
        self.note_asked(connection, asked, answer);
    }

    fn note_asked(
        &mut self,
        connection: &Connection,
        asked: Asked,
        answer: Result<Vec<Option<Value>>, &Failed>,
    ) {
        let answered = !matches!(answer, Err(Failed::NoAnswer(_)));
        connection.note(answered);
        self.said.push(Said {
            from: connection.from,
            request: poller::Asked::Bacnet(asked),
            answer: answer.map(Answer::Values).map_err(Failed::to_string),
            answered,
        });
    }
}

impl Target {
    /// The value in an answer about this object.
    fn value(self, encoded: &[u8]) -> Result<Value, String> {
        let value = values::decode(encoded).map_err(|error| error.to_string())?;
        let value = value
            .first()
            .and_then(|it| values::value(self.object.object_type, it));
        value.ok_or_else(|| "it gave a value of another kind".to_owned())
    }
}
