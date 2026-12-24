//! The client that uses `rusty-bacnet` itself. `client.py` does the same with an unrelated library.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bacnet_client::client::{BACnetClient, Broadcast, CovEvent, Station};
use bacnet_encoding::primitives::{decode_application_value, encode_property_value};
use bacnet_services::who_is::DeviceInstanceRange;
use bacnet_transport::bip::{BipMode, BipTransport, ForeignDeviceConfig};
use bacnet_types::constructed::{PropertyReference, ReadAccessSpecification};
use bacnet_types::enums::{AbortReason, ObjectType, PropertyIdentifier};
use bacnet_types::error::{Error, RemoteError};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bytes::BytesMut;
use tokio::sync::broadcast::error::RecvError;

use crate::plan::{Plan, Record, Search, now_ms, sleep_until_ms};

type Failure = Box<dyn std::error::Error>;

struct Client {
    plan: Plan,
    bacnet: BACnetClient<BipTransport>,
    record: Mutex<Record>,
    /// The devices that a priority test runs on now.
    in_test: Mutex<HashSet<u32>>,
}

pub async fn run(plan: Plan) -> Result<Record, Failure> {
    let bacnet = BACnetClient::bip_builder()
        .interface(Ipv4Addr::LOCALHOST)
        .port(0)
        .broadcast_address(Ipv4Addr::LOCALHOST)
        .mode(BipMode::Foreign(ForeignDeviceConfig {
            bbmd: (Ipv4Addr::LOCALHOST, plan.router_port).into(),
            ttl: 60,
            renewal_interval: None,
        }))
        .apdu_timeout_ms(plan.timeout_ms)
        // Asking again would hide a lost answer.
        .apdu_retries(0)
        .cov_channel_capacity(4096)
        .build()
        .await?;
    let client = Arc::new(Client {
        record: Mutex::new(Record {
            library: "rusty-bacnet 0.16.0".into(),
            ..Record::default()
        }),
        in_test: Mutex::default(),
        plan,
        bacnet,
    });
    let plan = &client.plan;

    let notices = tokio::spawn(Arc::clone(&client).listen());
    sleep_until_ms(plan.start_ms).await;
    if !client.bacnet.foreign_registration()?.registered {
        return Err("the router did not accept the registration".into());
    }
    client.search().await;

    let mut stations = HashMap::new();
    for device in plan.device_instances() {
        if let Ok(station) = client.bacnet.resolve_device(device).await {
            // The library sends one request at a time to everything behind a router, unless the
            // request does not name the router.
            let station = if plan.by_broadcast {
                let (network, mac) = station.address();
                Station::routed_via_local_broadcast(network, mac)
            } else {
                station
            };
            stations.insert(device, station);
        }
    }
    let stations = Arc::new(stations);
    let loops = [
        tokio::spawn(Arc::clone(&client).keep_subscribed(Arc::clone(&stations))),
        tokio::spawn(Arc::clone(&client).keep_reading(Arc::clone(&stations))),
        tokio::spawn(Arc::clone(&client).keep_writing(Arc::clone(&stations))),
        tokio::spawn(Arc::clone(&client).keep_searching()),
    ];
    for task in loops {
        task.await?;
    }
    // The last answers and notices are still on their way.
    tokio::time::sleep(Duration::from_millis(plan.timeout_ms + 1_000)).await;
    notices.abort();
    Ok(std::mem::take(&mut *client.record.lock().unwrap()))
}

impl Client {
    async fn search(&self) {
        let plan = &self.plan;
        let range =
            DeviceInstanceRange::new(plan.first_device, plan.first_device + plan.devices - 1)
                .expect("a valid range");
        let started = Instant::now();
        if let Err(error) = self.bacnet.who_is(Broadcast::Global, Some(range)).await {
            self.record
                .lock()
                .unwrap()
                .problem(format!("Who-Is failed: {error}"));
        }
        let (mut found, mut ms) = (0, 0.0);
        while found < plan.devices && started.elapsed() < Duration::from_millis(plan.search_ms) {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let answered = self
                .bacnet
                .discovered_devices()
                .await
                .iter()
                .fold(0, |sum, device| {
                    let in_range = plan
                        .device_instances()
                        .contains(&device.object_identifier.instance_number());
                    sum + u32::from(
                        in_range && device.last_announced.is_some_and(|at| at >= started),
                    )
                });
            if answered > found {
                found = answered;
                ms = started.elapsed().as_secs_f32() * 1000.0;
            }
        }
        self.record
            .lock()
            .unwrap()
            .searches
            .push(Search { found, ms });
    }

    async fn keep_searching(self: Arc<Self>) {
        let mut at = self.plan.start_ms + self.plan.search_every_ms;
        while at + self.plan.search_ms < self.plan.end_ms {
            sleep_until_ms(at).await;
            self.search().await;
            at += self.plan.search_every_ms;
        }
    }

    /// Waits for one answer, and counts it. Nothing comes back if there was none.
    async fn ask<T>(
        &self,
        what: &str,
        request: impl Future<Output = Result<T, Error>>,
    ) -> Option<T> {
        let started = Instant::now();
        let answer = request.await;
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        let mut record = self.record.lock().unwrap();
        match answer {
            Ok(answer) => {
                record.answers_ms.push(ms);
                return Some(answer);
            }
            // The library says so itself when the time is up.
            Err(Error::Remote(RemoteError::Abort { reason, .. }))
                if reason == AbortReason::TSM_TIMEOUT =>
            {
                record.lost += 1
            }
            Err(_) => record.refused += 1,
        }
        let error = answer
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        record.problem(format!("{what}: {error}"));
        None
    }

    fn wrong(&self, text: String) {
        let mut record = self.record.lock().unwrap();
        record.wrong += 1;
        record.problem(text);
    }

    async fn read(
        &self,
        to: &Station,
        object: ObjectIdentifier,
        index: Option<u32>,
    ) -> Option<PropertyValue> {
        let property = match index {
            Some(_) => PropertyIdentifier::PRIORITY_ARRAY,
            None => PropertyIdentifier::PRESENT_VALUE,
        };
        let answer = self
            .ask(
                "Read",
                self.bacnet.read_property(to, object, property, index),
            )
            .await?;
        decode_application_value(&answer.property_value, 0)
            .ok()
            .map(|(value, _)| value)
    }

    /// Asks at a fixed pace, whether or not the answers before have come.
    async fn keep_reading(self: Arc<Self>, stations: Arc<HashMap<u32, Station>>) {
        let plan = self.plan.clone();
        // Each client starts at another device, and the first notices do not wait for the reads.
        let first = plan.start_ms + plan.search_ms + 2_000 + u64::from(plan.client) * 17;
        for number in 0u32.. {
            let at = first + u64::from(number) * plan.read_every_ms;
            if at >= plan.end_ms {
                break;
            }
            sleep_until_ms(at).await;
            let device = plan.first_device + (number + plan.client * 13) % plan.devices;
            let round = number / plan.devices;
            let Some(to) = stations.get(&device).cloned() else {
                continue;
            };
            let client = Arc::clone(&self);
            tokio::spawn(async move {
                if round % 10 == 9 {
                    client.read_all_points(&to, device).await;
                } else if round.is_multiple_of(2) {
                    client
                        .read_ten_points(&to, device, round % 20 / 10 * 10)
                        .await;
                } else {
                    client
                        .read_one_point(&to, device, 1 + round % client.plan.points)
                        .await;
                }
            });
        }
    }

    async fn read_one_point(&self, to: &Station, device: u32, point: u32) {
        let Some(value) = self.read(to, input(point), None).await else {
            return;
        };
        if value != PropertyValue::Real(self.plan.point_value(device, point)) {
            self.wrong(format!("Point {point} of device {device} was {value:?}"));
        }
    }

    async fn read_ten_points(&self, to: &Station, device: u32, after: u32) {
        let points: Vec<u32> = (after + 1..=after + 10).collect();
        self.read_points(to, device, &points, &[PropertyIdentifier::PRESENT_VALUE])
            .await;
    }

    /// An answer too long for one packet, so that it must be sent in segments.
    async fn read_all_points(&self, to: &Station, device: u32) {
        let points: Vec<u32> = (1..=self.plan.points).collect();
        let properties = [
            PropertyIdentifier::PRESENT_VALUE,
            PropertyIdentifier::OBJECT_NAME,
            PropertyIdentifier::UNITS,
            PropertyIdentifier::STATUS_FLAGS,
        ];
        self.read_points(to, device, &points, &properties).await;
    }

    async fn read_points(
        &self,
        to: &Station,
        device: u32,
        points: &[u32],
        properties: &[PropertyIdentifier],
    ) {
        let request = points
            .iter()
            .map(|&point| ReadAccessSpecification {
                object_identifier: input(point),
                list_of_property_references: properties
                    .iter()
                    .map(|&property_identifier| PropertyReference {
                        property_identifier,
                        property_array_index: None,
                    })
                    .collect(),
            })
            .collect();
        let what = format!("Read {} values", points.len() * properties.len());
        let Some(answer) = self
            .ask(&what, self.bacnet.read_property_multiple(to, request))
            .await
        else {
            return;
        };
        let results = &answer.list_of_read_access_results;
        let right = results.len() == points.len()
            && points.iter().zip(results).all(|(&point, result)| {
                let expected = PropertyValue::Real(self.plan.point_value(device, point));
                result.object_identifier == input(point)
                    && result.list_of_results.len() == properties.len()
                    && result
                        .list_of_results
                        .iter()
                        .all(|one| one.property_value.is_some())
                    && result.list_of_results[0]
                        .property_value
                        .as_ref()
                        .and_then(|value| decode_application_value(value, 0).ok())
                        .is_some_and(|(value, _)| value == expected)
            });
        if !right {
            self.wrong(format!("Wrong values from device {device}: {results:?}"));
        }
    }

    async fn keep_writing(self: Arc<Self>, stations: Arc<HashMap<u32, Station>>) {
        let plan = self.plan.clone();
        let first = plan.start_ms + plan.search_ms + 2_000;
        for number in 0u32.. {
            let at = first + u64::from(number) * plan.write_every_ms;
            if at >= plan.end_ms {
                break;
            }
            sleep_until_ms(at).await;
            let device = plan.first_device + (number + plan.client * 7) % plan.devices;
            let Some(to) = stations.get(&device).cloned() else {
                continue;
            };
            let client = Arc::clone(&self);
            tokio::spawn(async move {
                // When answers are missing, this client can fall so far behind that the next test
                // on the same device would disturb this one.
                if client.in_test.lock().unwrap().insert(device) {
                    client.test_priority(&to, device, number).await;
                    client.in_test.lock().unwrap().remove(&device);
                }
            });
        }
    }

    /// A lost answer ends the test early. It is counted as lost, and not as a wrong priority.
    async fn test_priority(&self, to: &Station, device: u32, number: u32) -> Option<()> {
        let object = ObjectIdentifier::new(ObjectType::ANALOG_VALUE, self.plan.client).unwrap();
        let low = PropertyValue::Real(10.0 + (number % 7) as f32);
        let high = PropertyValue::Real(20.0 + (number % 7) as f32);

        self.write(to, object, &low, 16).await?;
        self.write(to, object, &high, 8).await?;
        let mut right = self.read(to, object, None).await? == high;
        right &= self.read(to, object, Some(16)).await? == low;
        self.write(to, object, &PropertyValue::Null, 8).await?;
        right &= self.read(to, object, None).await? == low;
        self.write(to, object, &PropertyValue::Null, 16).await?;
        right &= self.read(to, object, None).await? == PropertyValue::Real(0.0);

        let mut record = self.record.lock().unwrap();
        if right {
            *record.priority_passed.entry(device).or_default() += 1;
        } else {
            record.priority_wrong += 1;
            record.problem(format!("Wrong priority on device {device}"));
        }
        Some(())
    }

    async fn write(
        &self,
        to: &Station,
        object: ObjectIdentifier,
        value: &PropertyValue,
        priority: u8,
    ) -> Option<()> {
        let mut encoded = BytesMut::new();
        encode_property_value(&mut encoded, value).expect("a value that BACnet has");
        let property = PropertyIdentifier::PRESENT_VALUE;
        let request = self.bacnet.write_property(
            to,
            object,
            property,
            None,
            encoded.to_vec(),
            Some(priority),
        );
        self.ask("Write", request).await
    }

    async fn keep_subscribed(self: Arc<Self>, stations: Arc<HashMap<u32, Station>>) {
        let plan = &self.plan;
        let mut at = plan.start_ms + plan.search_ms;
        while at < plan.end_ms {
            sleep_until_ms(at).await;
            for device in plan.device_instances() {
                let Some(to) = stations.get(&device) else {
                    continue;
                };
                let request = self.bacnet.subscribe_cov(
                    to,
                    device,
                    input(plan.counter),
                    plan.confirms_notices(device),
                    Some(plan.lifetime_s),
                );
                self.ask("Subscribe", request).await;
            }
            at += plan.renew_every_ms;
        }
    }

    async fn listen(self: Arc<Self>) {
        let mut events = self.bacnet.cov_notifications();
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(RecvError::Closed) => break,
                Err(RecvError::Lagged(missed)) => {
                    let text = format!("The client itself was too slow for {missed} notices");
                    self.record.lock().unwrap().problem(text);
                    continue;
                }
            };
            let now = now_ms();
            let CovEvent::Object(received) = event else {
                continue;
            };
            let notice = received.notification;
            let device = notice.initiating_device_identifier.instance_number();
            for value in notice.list_of_values {
                if value.property_identifier != PropertyIdentifier::PRESENT_VALUE {
                    continue;
                }
                let Ok((PropertyValue::Real(count), _)) = decode_application_value(&value.value, 0)
                else {
                    continue;
                };
                let count = count as u64;
                let late = now - self.plan.count_due_ms(device, count) as f64;
                let mut record = self.record.lock().unwrap();
                let notices = record.notices.entry(device).or_default();
                notices.late_ms.entry(count).or_insert(late);
            }
        }
    }
}

fn input(instance: u32) -> ObjectIdentifier {
    ObjectIdentifier::new(ObjectType::ANALOG_INPUT, instance).unwrap()
}
