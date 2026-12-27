//! The BMS against a small BACnet device that is made for it.

mod common;
#[path = "common/bacnet.rs"]
mod device;

use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use bacnet_types::primitives::PropertyValue;
use bsim_bms::api::protocol::{Command, State};
use bsim_bms::api::{Answer, Order};
use bsim_bms::bacnet_client::Service;
use bsim_bms::bacnet_client::discovery;
use bsim_bms::config::{Project, Protocol};
use bsim_bms::points::{CannotDecide, Point, Quality, Value};
use bsim_bms::poller::{self, Asked, Poller};
use bsim_bms::run::Bms;
use common::{INTERVAL, TRIES, TestDevice, alarms, number, project, switch, write};
use device::{ACKNOWLEDGE, AUTO, BacnetDevice, FROST, MODE, NUMBER, SETPOINT, TEMPERATURE, list};
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio::sync::oneshot;

fn real(value: f32) -> PropertyValue {
    PropertyValue::Real(value)
}

const NULL: PropertyValue = PropertyValue::Null;
const ON: PropertyValue = PropertyValue::Enumerated(1);
const OFF: PropertyValue = PropertyValue::Enumerated(0);

/// A project with the device as `unit`. The BMS writes at `priority`.
fn folder(device: &BacnetDevice, timeout_s: f64, priority: Option<u8>) -> TempDir {
    let folder = project(timeout_s, &[]);
    let list = list("unit", device.address);
    write(folder.path(), "devices/unit.json", &list);
    if let Some(priority) = priority {
        set_bacnet(folder.path(), &json!({ "write_priority": priority }));
    }
    folder
}

fn set_bacnet(folder: &Path, settings: &Json) {
    let text = fs::read_to_string(folder.join("project.json")).expect("a file");
    let mut project: Json = serde_json::from_str(&text).expect("JSON");
    project["bacnet"] = settings.clone();
    write(folder, "project.json", &project);
}

/// A BMS with a clock that only moves when the test says so.
struct Station {
    poller: Poller,
    now: SystemTime,
    /// How many requests the test has looked at.
    seen: u64,
}

impl Station {
    fn new(device: &BacnetDevice) -> Self {
        Self::with(device, 5.0, None)
    }

    fn with(device: &BacnetDevice, timeout_s: f64, priority: Option<u8>) -> Self {
        let folder = folder(device, timeout_s, priority);
        let project = Project::load(folder.path()).expect("a project");
        let now = SystemTime::UNIX_EPOCH;
        Self {
            poller: Poller::new(&project, now),
            now,
            seen: 0,
        }
    }

    /// Returns what was said.
    async fn poll(&mut self) -> Vec<Service> {
        self.now = self.poller.next();
        self.poller.poll(self.now).await;
        let seen = self.seen;
        self.seen = self.poller.exchanges().last().map_or(0, |it| it.number);
        let new = self.poller.exchanges().filter(|it| it.number > seen);
        let said = new.map(|it| match &it.request {
            Asked::Bacnet(asked) => asked.service,
            Asked::Modbus(asked) => panic!("{asked:?}"),
        });
        said.collect()
    }

    fn point(&self, point: &str) -> &Point {
        let point = self.poller.points().point("unit", point);
        point.expect("a point")
    }

    fn value(&self, point: &str) -> Option<Value> {
        self.point(point).last().map(|it| it.value)
    }

    fn quality(&self) -> Quality {
        let device = self.poller.points().device("unit");
        device.expect("a device").quality()
    }

    fn decide(&mut self, point: &str, value: Value) {
        let points = self.poller.points_mut();
        points.decide("unit", point, value).expect("a value");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_value_is_read_once_and_then_the_device_tells_what_changes() {
    use Service::{
        CovNotification, ReadProperty, ReadPropertyMultiple, SubscribeCov, SubscribeCovProperty,
        WhoIs,
    };

    let device = BacnetDevice::start().await;
    let mut bms = Station::new(&device);
    let said = bms.poll().await;
    assert_eq!(said[..2], [WhoIs, ReadPropertyMultiple]);
    let count = |said: &[Service], wanted| said.iter().filter(|&&it| it == wanted).count();
    assert_eq!(count(&said, SubscribeCovProperty), 2, "{said:?}");
    assert_eq!(count(&said, SubscribeCov), 3, "{said:?}");
    // Each subscription begins with a notice of how it is now.
    assert_eq!(count(&said, CovNotification), 5, "{said:?}");
    assert_eq!(bms.value("temperature"), Some(Value::Number(21.0)));
    assert_eq!(bms.value("setpoint"), Some(Value::Number(21.0)));
    assert_eq!(bms.value("auto"), Some(Value::Switch(false)));
    assert_eq!(bms.quality(), Quality::Online);

    // One small question is enough to know that it is there, and that nothing has changed.
    assert_eq!(bms.poll().await, [ReadProperty]);
    device.measure(TEMPERATURE, real(23.4)).await;
    device.measure(FROST, ON).await;
    assert_eq!(
        bms.poll().await,
        [CovNotification, CovNotification, ReadProperty]
    );
    assert_eq!(bms.value("temperature"), Some(Value::Number(23.4)));
    assert_eq!(bms.value("frost-alarm"), Some(Value::Switch(true)));
    // What has not changed is as fresh.
    let setpoint = bms.point("setpoint").last().expect("a value");
    assert_eq!(
        (setpoint.at, setpoint.value),
        (bms.now, Value::Number(21.0))
    );

    // A change smaller than a step does not matter.
    device.measure(TEMPERATURE, real(23.45)).await;
    assert_eq!(count(&bms.poll().await, CovNotification), 0);
}

/// In numbers of 32 bits, some steps are a little less than 0.1.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_exactly_one_step_is_always_seen() {
    let device = BacnetDevice::start().await;
    let mut bms = Station::new(&device);
    bms.poll().await;
    for tenths in 151_u8..=180 {
        let temperature = f64::from(tenths) / 10.0;
        device.measure(TEMPERATURE, real(temperature as f32)).await;
        bms.poll().await;
        assert_eq!(bms.value("temperature"), Some(Value::Number(temperature)));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_without_notices_is_asked_for_everything_each_time() {
    let device = BacnetDevice::start().await;
    device.sends_notices.store(false, Ordering::Relaxed);
    let mut bms = Station::new(&device);
    bms.poll().await;
    assert_eq!(bms.quality(), Quality::Online);
    for degrees in [22.5, 18.0, 18.1] {
        device.measure(TEMPERATURE, real(degrees)).await;
        assert_eq!(bms.poll().await, [Service::ReadPropertyMultiple]);
        let expected: f64 = degrees.to_string().parse().expect("a number");
        assert_eq!(bms.value("temperature"), Some(Value::Number(expected)));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_is_written_once_at_the_set_priority() {
    let device = BacnetDevice::start().await;
    let mut bms = Station::with(&device, 5.0, Some(10));
    bms.decide("setpoint", Value::Number(22.04));
    let said = bms.poll().await;
    let writes = |said: &[Service]| said.contains(&Service::WriteProperty);
    assert!(writes(&said));
    // It is rounded to a step, and read back.
    assert_eq!(device.at(SETPOINT, 10).await, real(22.0));
    assert_eq!(device.at(SETPOINT, 16).await, NULL);
    assert_eq!(bms.value("setpoint"), Some(Value::Number(22.0)));
    assert_eq!(bms.point("setpoint").difference(), None);

    bms.decide("setpoint", Value::Number(22.0));
    assert!(!writes(&bms.poll().await));

    // Someone who is stronger wins, and the BMS shows it.
    device.write(SETPOINT, 8, real(25.0)).await;
    assert!(!writes(&bms.poll().await));
    assert_eq!(bms.value("setpoint"), Some(Value::Number(25.0)));
    assert_eq!(
        bms.point("setpoint").difference(),
        Some(Value::Number(22.0))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn when_the_bms_lets_go_the_next_level_is_in_force() {
    let device = BacnetDevice::start().await;
    let mut bms = Station::with(&device, 5.0, Some(10));
    device.write(SETPOINT, 14, real(18.0)).await;
    device.write(SETPOINT, 16, real(17.0)).await;
    bms.decide("setpoint", Value::Number(22.0));
    bms.poll().await;
    assert_eq!(device.value(SETPOINT).await, real(22.0));

    let points = bms.poller.points_mut();
    points
        .let_go("unit", "setpoint")
        .expect("it has priorities");
    bms.poll().await;
    assert_eq!(device.at(SETPOINT, 10).await, NULL);
    assert_eq!(device.value(SETPOINT).await, real(18.0));
    assert_eq!(bms.value("setpoint"), Some(Value::Number(18.0)));
    // The BMS wants nothing of it any more, so there is no difference to show.
    let point = bms.point("setpoint");
    assert_eq!((point.asked_for(), point.difference()), (None, None));

    // The next levels are in force one after another, and at last the value of the device.
    device.write(SETPOINT, 14, NULL).await;
    bms.poll().await;
    assert_eq!(bms.value("setpoint"), Some(Value::Number(17.0)));
    device.write(SETPOINT, 16, NULL).await;
    bms.poll().await;
    assert_eq!(bms.value("setpoint"), Some(Value::Number(21.0)));

    // What the BMS decides after that is written again, also the same as before.
    bms.decide("setpoint", Value::Number(22.0));
    bms.poll().await;
    assert_eq!(device.value(SETPOINT).await, real(22.0));

    let points = bms.poller.points_mut();
    let read_only = points.let_go("unit", "temperature");
    assert_eq!(read_only, Err(CannotDecide::ReadOnly));
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_can_let_go_of_a_register() {
    let device = TestDevice::start(&[], &[(4, 210)]);
    let points = vec![number("setpoint", "holding", 4, 0.1, "°C")];
    let folder = project(0.7, &[("unit", device.address, points)]);
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::new(&project, SystemTime::UNIX_EPOCH);
    let refused = poller.points_mut().let_go("unit", "setpoint");
    assert_eq!(refused, Err(CannotDecide::NoPriorities));
}

/// A switch that a person presses must not stay on at a level that the device cannot take back.
#[tokio::test(flavor = "multi_thread")]
async fn a_pressed_switch_is_let_go_at_the_next_reading() {
    let device = BacnetDevice::start().await;
    let mut bms = Station::with(&device, 5.0, Some(10));
    bms.poll().await;
    let points = bms.poller.points_mut();
    points.press("unit", "acknowledge").expect("a switch");
    bms.poll().await;
    assert_eq!(device.at(ACKNOWLEDGE, 10).await, ON);
    bms.poll().await;
    assert_eq!(device.at(ACKNOWLEDGE, 10).await, NULL);
    assert_eq!(device.value(ACKNOWLEDGE).await, OFF);
    assert!(!bms.poll().await.contains(&Service::WriteProperty));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_is_gone_is_silent_until_it_is_back() {
    let device = BacnetDevice::start().await;
    let address = device.address;
    let mut bms = Station::with(&device, 0.7, None);
    bms.decide("setpoint", Value::Number(22.0));
    bms.poll().await;
    device.stop().await;
    for _ in 0..TRIES {
        assert_eq!(bms.quality(), Quality::Online);
        bms.poll().await;
    }
    assert_eq!(bms.quality(), Quality::Silent);
    // The old value stays, and says that it is old.
    let point = bms.point("temperature");
    assert_eq!(point.quality(), Quality::Silent);
    assert_eq!(bms.value("temperature"), Some(Value::Number(21.0)));

    // It has forgotten the BMS, and has another temperature.
    let device = BacnetDevice::start_at(address, true).await;
    device.measure(TEMPERATURE, real(19.0)).await;
    let begun = Instant::now();
    while bms.quality() != Quality::Online {
        assert!(begun.elapsed() < common::PATIENCE, "it stays silent");
        bms.poll().await;
    }
    assert_eq!(bms.value("temperature"), Some(Value::Number(19.0)));
    device.measure(TEMPERATURE, real(18.0)).await;
    bms.poll().await;
    assert_eq!(bms.value("temperature"), Some(Value::Number(18.0)));
}

/// One that does not answer costs the time of one request, and not that for each device.
#[tokio::test(flavor = "multi_thread")]
async fn a_silent_device_does_not_hold_up_the_others() {
    let device = BacnetDevice::start().await;
    let folder = folder(&device, 1.0, None);
    for number in 1..=5 {
        let mut gone = list(&format!("gone-{number}"), device.address);
        gone["device_number"] = json!(3000 + number);
        write(folder.path(), &format!("devices/gone-{number}.json"), &gone);
    }
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::new(&project, SystemTime::UNIX_EPOCH);
    poller.poll(poller.next()).await;
    let begun = Instant::now();
    poller.poll(poller.next()).await;
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
    let unit = poller.points().device("unit").expect("a device");
    assert_eq!(unit.quality(), Quality::Online);
    let gone = poller.exchanges().filter(|it| it.device == "gone-1");
    let answers: Vec<_> = gone.map(|it| (it.answered, it.answer.clone())).collect();
    let silence = (false, Err("no answer within 1 s".to_owned()));
    assert_eq!(answers, [silence.clone(), silence]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_finds_a_device_and_what_the_bms_can_use_in_it() {
    let device = BacnetDevice::start().await;
    let folder = project(0.7, &[]);
    set_bacnet(folder.path(), &json!({ "router": device.address }));
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::new(&project, SystemTime::UNIX_EPOCH);
    let network = poller.network(project.bacnet.router.into());
    // The device does not answer the second search at first, because it comes so soon.
    for _ in 0..2 {
        let connection = network.connect(None).await.expect("a network");
        let numbers = network.search(&connection).await.expect("an answer");
        assert_eq!(numbers.len(), 1);
        network.find(&connection, NUMBER, true).await.expect("it");
    }
    let found = discovery::find(&network).await.expect("a network");
    let [found] = &found[..] else {
        panic!("{found:?}");
    };
    let found = serde_json::to_value(found).expect("JSON");
    let point = |id: &str, access: &str, object_type: &str, instance: u32| {
        json!({
            "point": id, "access": access, "object_type": object_type, "instance": instance,
            "kind": "switch", "unit": null, "min": 0.0, "max": 1.0,
        })
    };
    let number = |mut point: Json, unit: Json, min: f64, max: f64| {
        point["kind"] = json!("number");
        point["unit"] = unit;
        point["min"] = json!(min);
        point["max"] = json!(max);
        point
    };
    let celsius = json!("°C");
    let expected = [
        number(
            point("room-temperature", "read", "analog-input", 1),
            celsius.clone(),
            -50.0,
            100.0,
        ),
        number(
            point("setpoint", "read-write", "analog-value", 1),
            celsius,
            5.0,
            35.0,
        ),
        point("frost-alarm", "read", "binary-input", 1),
        point("auto", "read-write", "binary-value", 1),
        point("acknowledge", "read-write", "binary-value", 2),
        number(
            point("mode", "read", "multi-state-input", 1),
            Json::Null,
            1.0,
            3.0,
        ),
    ];
    let mut points = found["points"].as_array().expect("a list").clone();
    let place = |it: &Json| expected.iter().position(|wanted| wanted == it);
    points.sort_by_key(place);
    assert_eq!(points, expected);
    assert_eq!(found["device"], "zone-unit-1");
    assert_eq!(found["name"], "Zone Unit 1");
    assert_eq!(found["protocol"], "bacnet-ip");
    assert_eq!(found["port"], device.address.port());
    assert_eq!(found["device_number"], NUMBER);

    // It can go into the project as it is.
    write(folder.path(), "devices/zone-unit-1.json", &found);
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::new(&project, SystemTime::UNIX_EPOCH);
    device.measure(MODE, PropertyValue::Unsigned(2)).await;
    poller.poll(poller.next()).await;
    let mode = poller.points().point("zone-unit-1", "mode");
    let mode = mode.and_then(Point::last).expect("a value");
    assert_eq!(mode.value, Value::Number(2.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_without_a_network_says_so() {
    let device = BacnetDevice::start().await;
    let address = device.address;
    device.stop().await;
    let folder = project(0.5, &[]);
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::new(&project, SystemTime::UNIX_EPOCH);
    let found = discovery::find(&poller.network(address)).await;
    assert_eq!(found, Err(format!("no router at {address} within 0.5 s")));
}

// The project.

#[tokio::test(flavor = "multi_thread")]
async fn a_mistake_in_a_bacnet_device_is_found_at_the_start() {
    let device = BacnetDevice::start().await;
    let folder = folder(&device, 0.7, None);
    let load = || Project::load(folder.path()).map_err(|it| it.to_string());
    let good = list("unit", device.address);
    let changed = |place: &str, value: Json| {
        let mut list = good.clone();
        *list.pointer_mut(place).expect("a field") = value;
        list
    };
    let mut without_number = good.clone();
    let fields = without_number.as_object_mut().expect("fields");
    fields.remove("device_number");
    for (list, problem) in [
        (without_number, "device_number: a BACnet device needs it"),
        (
            changed("/device_number", json!(5_000_000)),
            "must be at most",
        ),
        (
            changed("/points/0/access", json!("read-write")),
            "cannot be written",
        ),
        (
            changed("/points/0/kind", json!("switch")),
            "of another kind",
        ),
        (
            changed("/points/0/object_type", Json::Null),
            "it needs object_type",
        ),
        (
            changed("/points/4/instance", json!(1)),
            "another point has binary-value 1",
        ),
    ] {
        write(folder.path(), "devices/unit.json", &list);
        let error = load().expect_err(problem);
        assert!(error.contains(problem), "{error}");
    }

    // All devices have the address of the router, and a number of their own.
    write(folder.path(), "devices/unit.json", &good);
    let mut other = list("other", device.address);
    write(folder.path(), "devices/other.json", &other);
    let error = load().expect_err("two with the same number");
    assert!(
        error.contains("device_number: other is already at"),
        "{error}"
    );
    other["device_number"] = json!(NUMBER + 1);
    write(folder.path(), "devices/other.json", &other);
    assert_eq!(load().map(|it| it.devices.len()), Ok(2));

    for priority in [0, 6, 17] {
        set_bacnet(folder.path(), &json!({ "write_priority": priority }));
        let error = load().expect_err("no priority");
        assert!(error.contains("bacnet.write_priority: "), "{error}");
    }
}

/// The same device over Modbus.
fn over_modbus() -> (TestDevice, Vec<Json>) {
    let input = [(0, 205), (1, 0)];
    let device = TestDevice::start(&input, &[(0, 0), (1, 0), (2, 210)]);
    let points = vec![
        number("temperature", "input", 0, 0.1, "°C"),
        number("setpoint", "holding", 2, 0.1, "°C"),
        switch("frost-alarm", "input", 1),
        switch("auto", "holding", 0),
        switch("acknowledge", "holding", 1),
    ];
    (device, points)
}

async fn trend(bms: &mut Bms) -> Vec<f64> {
    let (answer, answered) = oneshot::channel();
    let command: Command = serde_json::from_value(json!({
        "type": "get-trend", "point": "unit/temperature",
    }))
    .expect("a command");
    bms.answer(Order::Do(Box::new(command), answer));
    match answered.await.expect("an answer") {
        Ok(Answer::Trend(reading)) => reading.done().await.expect("a trend").values,
        Ok(_) => panic!("no trend"),
        Err(why) => panic!("{why}"),
    }
}

async fn state(bms: &mut Bms) -> State {
    let (answer, answered) = oneshot::channel();
    bms.answer(Order::Look(answer));
    answered.await.expect("an answer")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_keeps_its_trends_schedule_and_alarms_when_it_changes_to_bacnet() {
    let (modbus, points) = over_modbus();
    let folder = project(0.7, &[("unit", modbus.address, points)]);
    let hours = json!({ "unit_start": "04:00", "start": "07:00", "end": "19:00" });
    let control = json!({
        "format_version": 1,
        "schedule": { "thursday": hours },
        "supply_air": {
            "room_temperature": "unit/temperature",
            "room_setpoint": "unit/temperature",
            "unit_on": "unit/auto",
            "unit_running": "unit/auto",
            "supply_air_setpoint": "unit/setpoint",
            "min_c": 16, "max_c": 35, "gain": 2, "integral_time_s": 3600, "interval_s": 60,
        },
    });
    write(folder.path(), "control.json", &control);
    let frost = json!({
        "id": "frost", "text": "Frost", "priority": "high",
        "point": "unit/frost-alarm", "acknowledge": "unit/acknowledge",
    });
    write(folder.path(), "alarms.json", &alarms(&[], &[frost]));
    let trends = json!({
        "format_version": 1, "interval_s": 10, "keep_days": 30, "points": ["unit/temperature"],
    });
    write(folder.path(), "trends.json", &trends);
    let settings = ["control.json", "alarms.json", "trends.json"];
    let settings = settings.map(|it| folder.path().join(it));
    let before = settings.each_ref().map(|it| fs::read(it).expect("a file"));

    // The first day of 1970 was a Thursday.
    let mut now = SystemTime::UNIX_EPOCH + Duration::from_secs(8 * 3600);
    let start = |now| {
        let project = Project::load(folder.path()).expect("a project");
        let protocol = project.devices[0].protocol;
        (
            Bms::new(folder.path(), project, now).expect("a BMS"),
            protocol,
        )
    };
    let (mut bms, protocol) = start(now);
    assert_eq!(protocol, Protocol::ModbusTcp);
    for _ in 0..2 {
        bms.poll(now, now).await;
        now += INTERVAL;
    }
    assert_eq!(modbus.holding(0), 1, "the building is open");
    assert_eq!(trend(&mut bms).await, [20.5, 20.5]);
    drop(bms);

    let bacnet = BacnetDevice::start().await;
    bacnet.measure(FROST, ON).await;
    write(
        folder.path(),
        "devices/unit.json",
        &list("unit", bacnet.address),
    );
    let (mut bms, protocol) = start(now);
    assert_eq!(protocol, Protocol::BacnetIp);
    for _ in 0..2 {
        bms.poll(now, now).await;
        now += INTERVAL;
    }
    assert_eq!(trend(&mut bms).await, [20.5, 20.5, 21.0, 21.0]);
    assert_eq!(bacnet.value(AUTO).await, ON, "the building is open");
    let alarms = state(&mut bms).await.alarms.expect("a list");
    assert_eq!(alarms.len(), 1);
    assert_eq!(alarms[0].id, "frost");
    let (answer, answered) = oneshot::channel();
    let command = Command::Acknowledge {
        alarm: "frost".to_owned(),
    };
    bms.answer(Order::Do(Box::new(command), answer));
    assert!(answered.await.expect("an answer").is_ok());
    bms.poll(now, now).await;
    assert_eq!(bacnet.value(ACKNOWLEDGE).await, ON);
    let after = settings.each_ref().map(|it| fs::read(it).expect("a file"));
    assert_eq!(after, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_sees_each_request_as_bacnet_has_it() {
    let device = BacnetDevice::start().await;
    let mut bms = Station::with(&device, 5.0, Some(10));
    bms.poll().await;
    bms.decide("setpoint", Value::Number(22.0));
    bms.poll().await;
    let write = bms.poller.exchanges().find_map(|it| match &it.request {
        Asked::Bacnet(asked) if asked.service == Service::WriteProperty => Some((it, asked)),
        _ => None,
    });
    let (write, asked) = write.expect("a write");
    assert_eq!(asked.priority, Some(10));
    assert_eq!(asked.value, Some(Value::Number(22.0)));
    assert_eq!(write.answer, Ok(poller::Answer::Values(Vec::new())));
    // The device knows the BMS by this address, and it is the same for all of them.
    let from = write.from.expect("an address");
    assert!(bms.poller.exchanges().all(|it| it.from == Some(from)));
}
