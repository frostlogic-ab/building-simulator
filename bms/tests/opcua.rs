//! The BMS against a small OPC UA device that is made for it.

mod common;
#[path = "common/opcua.rs"]
mod device;

use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bsim_bms::api::protocol::{Command, State};
use bsim_bms::api::{Answer, Order};
use bsim_bms::config::{Project, Protocol};
use bsim_bms::opcua_client::browse::{Browsed, browse};
use bsim_bms::opcua_client::{Caller, Security, Service};
use bsim_bms::points::{CannotDecide, Point, Quality, Value};
use bsim_bms::poller::{self, Asked, Exchange, Poller};
use bsim_bms::run::Bms;
use common::{INTERVAL, PATIENCE, TRIES, TestDevice, alarms, number, project, switch, write};
use device::{
    ACKNOWLEDGE, AUTO, FROST, MODE, OpcuaDevice, SETPOINT, TEMPERATURE, Way, friend, list, stranger,
};
use opcua::types::Variant;
use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::sleep;

const TIMEOUT_S: f64 = 5.0;

/// A project with the device as `unit`.
fn folder(address: SocketAddr, timeout_s: f64) -> TempDir {
    let folder = project(timeout_s, &[]);
    write(folder.path(), "devices/unit.json", &list("unit", address));
    folder
}

/// A BMS with a clock that only moves when the test says so.
struct Station {
    poller: Poller,
    now: SystemTime,
    /// The real time that belongs to it, for as long as the test does not go faster.
    begun: Instant,
    /// How many requests the test has looked at.
    seen: u64,
}

impl Station {
    fn new(device: &OpcuaDevice) -> Self {
        Self::with(device.address, TIMEOUT_S, friend())
    }

    fn with(address: SocketAddr, timeout_s: f64, security: Arc<Security>) -> Self {
        let folder = folder(address, timeout_s);
        let project = Project::load(folder.path()).expect("a project");
        let now = SystemTime::UNIX_EPOCH;
        Self {
            poller: Poller::with_security(&project, security, now),
            now,
            begun: Instant::now(),
            seen: 0,
        }
    }

    /// The next poll of a building that goes much faster than real time. Returns what was said.
    async fn poll(&mut self) -> Vec<Service> {
        self.poll_at(self.poller.next()).await
    }

    /// A poll of a building that goes as fast as real time.
    async fn poll_live(&mut self) -> Vec<Service> {
        let gone = self.begun.elapsed();
        self.begun += gone;
        self.poll_at(self.now + gone).await
    }

    async fn poll_at(&mut self, now: SystemTime) -> Vec<Service> {
        self.now = now;
        self.begun = Instant::now();
        self.poller.poll(now).await;
        let said = self.news();
        said.iter().map(service).collect()
    }

    /// What was said since the last time.
    fn news(&mut self) -> Vec<Exchange> {
        let seen = self.seen;
        self.seen = self.poller.exchanges().last().map_or(0, |it| it.number);
        let new = self.poller.exchanges().filter(|it| it.number > seen);
        new.cloned().collect()
    }

    fn point(&self, point: &str) -> &Point {
        let point = self.poller.points().point("unit", point);
        point.expect("a point")
    }

    fn value(&self, point: &str) -> Option<Value> {
        self.point(point).last().map(|it| it.value)
    }

    fn device(&self) -> &bsim_bms::points::Device {
        self.poller.points().device("unit").expect("a device")
    }

    fn quality(&self) -> Quality {
        self.device().quality()
    }

    fn decide(&mut self, point: &str, value: Value) {
        let points = self.poller.points_mut();
        points.decide("unit", point, value).expect("a value");
    }
}

fn service(exchange: &Exchange) -> Service {
    match &exchange.request {
        Asked::OpcUa(asked) => asked.service,
        other => panic!("{other:?}"),
    }
}

/// The nodes that a request is about.
fn nodes(exchange: &Exchange) -> &[String] {
    match &exchange.request {
        Asked::OpcUa(asked) => &asked.nodes,
        other => panic!("{other:?}"),
    }
}

const NUMBER: fn(f64) -> Option<Value> = |it| Some(Value::Number(it));

#[tokio::test(flavor = "multi_thread")]
async fn every_value_is_read_once_and_then_the_device_tells_what_changes() {
    use Service::{
        CreateMonitoredItems, CreateSession, CreateSubscription, GetEndpoints, Publish, Read,
    };

    let device = OpcuaDevice::start().await;
    let mut bms = Station::new(&device);
    assert_eq!(
        bms.poll().await,
        [
            GetEndpoints,
            CreateSession,
            CreateSubscription,
            CreateMonitoredItems,
            Read
        ]
    );
    assert_eq!(bms.value("temperature"), NUMBER(21.0));
    assert_eq!(bms.value("setpoint"), NUMBER(21.0));
    assert_eq!(bms.value("auto"), Some(Value::Switch(false)));
    assert_eq!(bms.quality(), Quality::Online);

    // Live, one small question is enough to know that it is there.
    bms.poller.poll(bms.now).await;
    let reads = bms.news();
    let read = reads.last().expect("a read");
    assert_eq!((service(read), nodes(read).len()), (Read, 1));

    device.set(TEMPERATURE, 23.4);
    device.set(FROST, true);
    let changed = Instant::now();
    let mut left = vec![
        (format!("ns=2;s={TEMPERATURE}"), NUMBER(23.4)),
        (format!("ns=2;s={FROST}"), Some(Value::Switch(true))),
    ];
    while !left.is_empty() {
        assert!(changed.elapsed() < PATIENCE, "no notice of {left:?}");
        sleep(Duration::from_millis(50)).await;
        let now = bms.now + bms.begun.elapsed();
        (bms.now, bms.begun) = (now, Instant::now());
        bms.poller.poll(now).await;
        for it in bms.news() {
            assert!([Publish, Read].contains(&service(&it)), "{it:?}");
            if let (Publish, Ok(poller::Answer::Values(values))) = (service(&it), &it.answer) {
                let told: Vec<_> = nodes(&it).iter().zip(values).collect();
                left.retain(|(node, value)| !told.contains(&(node, value)));
            }
        }
    }
    assert_eq!(bms.value("temperature"), NUMBER(23.4));
    assert_eq!(bms.value("frost-alarm"), Some(Value::Switch(true)));
    // What has not changed is as fresh.
    let setpoint = bms.point("setpoint").last().expect("a value");
    assert_eq!(setpoint.at, bms.now);
}

/// A notice needs some real time, and in that time minutes can go by in the building.
#[tokio::test(flavor = "multi_thread")]
async fn at_a_high_speed_every_value_is_of_the_moment_of_the_reading() {
    let device = OpcuaDevice::start().await;
    let mut bms = Station::new(&device);
    bms.poll().await;
    let mut has_published = false;
    for tenths in 0..200 {
        let degrees = 15.0 + f64::from(tenths) / 10.0;
        device.set(TEMPERATURE, degrees);
        let said = bms.poll().await;
        assert_eq!(said.last(), Some(&Service::Read));
        assert_eq!(bms.value("temperature"), NUMBER(degrees));
        has_published |= said.contains(&Service::Publish);
        sleep(Duration::from_millis(5)).await;
    }
    // They have come all the time, and late.
    assert!(has_published);
}

/// The clock of the building stands still for the device too, and goes back.
#[tokio::test(flavor = "multi_thread")]
async fn a_building_that_goes_back_gets_new_notices() {
    let device = OpcuaDevice::start().await;
    let mut bms = Station::new(&device);
    bms.poll().await;
    bms.poll().await;
    device.set(TEMPERATURE, 19.0);
    let said = bms.poll_at(SystemTime::UNIX_EPOCH).await;
    assert!(said.contains(&Service::CreateSubscription), "{said:?}");
    assert_eq!(bms.value("temperature"), NUMBER(19.0));
    assert!(!bms.poll_live().await.contains(&Service::CreateSubscription));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_is_written_once_and_read_back() {
    let device = OpcuaDevice::start().await;
    let mut bms = Station::new(&device);
    bms.decide("setpoint", Value::Number(22.04));
    bms.decide("auto", Value::Switch(true));
    let said = bms.poll().await;
    assert!(said.contains(&Service::Write), "{said:?}");
    // It is rounded to a step, and has the type of the node.
    let written = device.writes();
    let setpoint = (SETPOINT, Variant::Float(22.0));
    assert_eq!(written, [setpoint, (AUTO, Variant::Boolean(true))]);

    bms.decide("setpoint", Value::Number(22.0));
    assert!(!bms.poll().await.contains(&Service::Write));

    // Someone else changes it, and the BMS shows it.
    device.set(SETPOINT, 25_f32);
    assert!(!bms.poll().await.contains(&Service::Write));
    assert_eq!(bms.value("setpoint"), NUMBER(25.0));
    assert_eq!(bms.point("setpoint").difference(), NUMBER(22.0));

    // The device decides what it takes.
    bms.decide("setpoint", Value::Number(40.0));
    bms.poll().await;
    let why = "the value is out of range (BadOutOfRange)";
    assert_eq!(bms.point("setpoint").refusal(), Some(why));
    assert_eq!(bms.quality(), Quality::Online);
    assert!(!bms.poll().await.contains(&Service::Write));

    // Nothing would take its place.
    let points = bms.poller.points_mut();
    let refused = points.let_go("unit", "setpoint");
    assert_eq!(refused, Err(CannotDecide::NoPriorities));
    points.press("unit", "acknowledge").expect("a switch");
    bms.poll().await;
    assert_eq!(device.writes(), [(ACKNOWLEDGE, Variant::Boolean(true))]);
    bms.poll().await;
    assert_eq!(device.writes(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_point_that_cannot_be_read_does_not_stop_the_others() {
    let device = OpcuaDevice::start().await;
    let folder = folder(device.address, TIMEOUT_S);
    let mut wrong = list("unit", device.address);
    wrong["points"][3]["node_id"] = json!("ns=2;s=nothing");
    wrong["points"][4]["node_id"] = json!("not a node");
    write(folder.path(), "devices/unit.json", &wrong);
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::with_security(&project, friend(), SystemTime::UNIX_EPOCH);
    device.lose(FROST);
    for _ in 0..TRIES {
        poller.poll(poller.next()).await;
    }
    let qualities = poller.points().devices()[0].points().iter();
    let qualities: Vec<_> = qualities.map(Point::quality).collect();
    let (good, bad) = (Quality::Online, Quality::Silent);
    assert_eq!(qualities, [good, good, bad, bad, bad]);
    let unit = &poller.points().devices()[0];
    assert_eq!(unit.quality(), good);
    let why = "cannot read node not a node: there can be no such node";
    assert_eq!(unit.problem(), Some(why));

    // It has a value again.
    device.set(FROST, true);
    poller.poll(poller.next()).await;
    let frost = poller.points().point("unit", "frost-alarm");
    let frost = frost.and_then(Point::last).expect("a value");
    assert_eq!(frost.value, Value::Switch(true));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_is_gone_is_silent_until_it_is_back() {
    let device = OpcuaDevice::start().await;
    let address = device.address;
    let mut bms = Station::with(address, 1.0, friend());
    bms.decide("setpoint", Value::Number(22.0));
    bms.poll().await;
    device.stop().await;
    for _ in 0..TRIES {
        assert_eq!(bms.quality(), Quality::Online);
        bms.poll().await;
    }
    assert_eq!(bms.quality(), Quality::Silent);
    // The old value stays, and says that it is old.
    assert_eq!(bms.point("temperature").quality(), Quality::Silent);
    assert_eq!(bms.value("temperature"), NUMBER(21.0));

    // It has forgotten the BMS, and has another temperature.
    let device = OpcuaDevice::start_at(address, "device", Way::Signed).await;
    device.set(TEMPERATURE, 19.0);
    let begun = Instant::now();
    while bms.quality() != Quality::Online {
        assert!(begun.elapsed() < PATIENCE, "it stays silent");
        bms.poll().await;
    }
    assert_eq!(bms.value("temperature"), NUMBER(19.0));
    device.set(TEMPERATURE, 18.0);
    bms.poll().await;
    assert_eq!(bms.value("temperature"), NUMBER(18.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_starts_again_is_back_at_the_next_reading() {
    let device = OpcuaDevice::start().await;
    let address = device.address;
    let mut bms = Station::new(&device);
    bms.poll().await;
    device.stop().await;
    let _device = OpcuaDevice::start_at(address, "device", Way::Signed).await;
    let said = bms.poll().await;
    assert!(said.contains(&Service::CreateSession), "{said:?}");
    assert_eq!(bms.quality(), Quality::Online);
    assert_eq!(bms.device().problem(), None);
}

/// It takes connections and says nothing. That costs the time of one answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_never_answers_does_not_hold_up_the_others() {
    let device = OpcuaDevice::start().await;
    let folder = folder(device.address, 1.0);
    let mute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await;
    let mute = mute.expect("a port");
    let address = mute.local_addr().expect("an address");
    write(folder.path(), "devices/mute.json", &list("mute", address));
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::with_security(&project, friend(), SystemTime::UNIX_EPOCH);
    poller.poll(poller.next()).await;
    let begun = Instant::now();
    poller.poll(poller.next()).await;
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(2), "{took:?}");
    let of = |id: &str| poller.points().device(id).expect("a device");
    assert_eq!(of("unit").quality(), Quality::Online);
    assert_eq!(of("mute").problem(), Some("no answer within 1 s"));
}

// The certificate.

#[tokio::test(flavor = "multi_thread")]
async fn the_bms_says_nothing_to_a_device_until_a_person_trusts_it() {
    let device = OpcuaDevice::start().await;
    let address = device.address;
    let own = tempfile::tempdir().expect("a folder");
    let security = stranger(own.path());
    let mut bms = Station::with(address, TIMEOUT_S, Arc::clone(&security));
    assert_eq!(bms.poll().await, [Service::GetEndpoints]);
    assert_eq!(bms.value("temperature"), None);
    let why = "nobody has said yet that its certificate is right";
    assert_eq!(bms.device().problem(), Some(why));
    let certificate = bms.device().certificate().expect("a question").clone();

    assert!(security.trust("0123").is_err(), "nobody has shown that one");
    security
        .trust(&certificate.fingerprint)
        .expect("it is there");
    bms.poll().await;
    assert_eq!(bms.value("temperature"), NUMBER(21.0));
    assert_eq!(bms.device().certificate(), None);

    // It is not asked again, also not after the next start.
    let mut again = Station::with(address, TIMEOUT_S, stranger(own.path()));
    again.poll().await;
    assert_eq!(again.value("temperature"), NUMBER(21.0));

    // Another one at the same address is a stranger again.
    device.stop().await;
    let _other = OpcuaDevice::start_at(address, "other", Way::Signed).await;
    bms.poll().await;
    let other = bms.device().certificate().expect("a question");
    assert_ne!(other.fingerprint, certificate.fingerprint);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_cannot_sign_is_read_as_it_is() {
    let anywhere = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let device = OpcuaDevice::start_at(anywhere, "plain", Way::Plain).await;
    let own = tempfile::tempdir().expect("a folder");
    let mut bms = Station::with(device.address, TIMEOUT_S, stranger(own.path()));
    bms.poll().await;
    assert_eq!(bms.value("temperature"), NUMBER(21.0));

    let device = OpcuaDevice::start_at(anywhere, "device", Way::WithPassword).await;
    let mut bms = Station::with(device.address, TIMEOUT_S, friend());
    bms.poll().await;
    let why = "it only lets in those who have a name and a password";
    assert_eq!(bms.device().problem(), Some(why));
}

// Browsing.

#[tokio::test(flavor = "multi_thread")]
async fn a_server_tells_what_the_bms_can_use_in_it() {
    let device = OpcuaDevice::start().await;
    let own = tempfile::tempdir().expect("a folder");
    let security = stranger(own.path());
    let caller = Caller::new(Arc::clone(&security), Duration::from_secs(5));
    let address = format!("opc.tcp://{}", device.address);
    let Ok(Browsed::Untrusted(certificate)) = browse(&caller, &address).await else {
        panic!("it should ask first");
    };
    security
        .trust(&certificate.fingerprint)
        .expect("it is there");
    let found = browse(&caller, &address).await.expect("an answer");
    let Browsed::Found(found) = found else {
        panic!("{found:?}");
    };
    let found = serde_json::to_value(found).expect("JSON");
    let point = |id: &str, access: &str, data_type: &str, kind: &str, unit: Json, max: f64| {
        json!({
            "point": id, "access": access, "data_type": data_type, "node_id": format!("ns=2;s={id}"),
            "kind": kind, "unit": unit, "min": if kind == "switch" { 0.0 } else { -50.0 }, "max": max,
        })
    };
    let celsius = json!("°C");
    let mut setpoint = point(
        SETPOINT,
        "read-write",
        "Float",
        "number",
        celsius.clone(),
        35.0,
    );
    setpoint["min"] = json!(5.0);
    let mut mode = point(MODE, "read", "UInt32", "number", Json::Null, 3.0);
    mode["min"] = json!(1.0);
    let switch = |id: &str, access: &str| point(id, access, "Boolean", "switch", Json::Null, 1.0);
    let expected = [
        point(TEMPERATURE, "read", "Double", "number", celsius, 100.0),
        setpoint,
        switch(FROST, "read"),
        switch(AUTO, "read-write"),
        switch(ACKNOWLEDGE, "read-write"),
        mode,
    ];
    let mut points = found["points"].as_array().expect("a list").clone();
    points.sort_by_key(|it| expected.iter().position(|wanted| wanted == it));
    assert_eq!(points, expected);
    assert_eq!(found["device"], "zone-unit-1");
    assert_eq!(found["name"], "The unit of zone 1");
    assert_eq!(found["protocol"], "opc-ua");
    assert_eq!(found["port"], device.address.port());

    // It can go into the project as it is.
    let folder = project(TIMEOUT_S, &[]);
    write(folder.path(), "devices/zone-unit-1.json", &found);
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::with_security(&project, friend(), SystemTime::UNIX_EPOCH);
    device.set(MODE, 2_u32);
    poller.poll(poller.next()).await;
    let mode = poller.points().point("zone-unit-1", "mode");
    let mode = mode.and_then(Point::last).expect("a value");
    assert_eq!(mode.value, Value::Number(2.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_is_not_there_says_why() {
    let device = OpcuaDevice::start().await;
    let address = device.address.to_string();
    device.stop().await;
    let caller = Caller::new(friend(), Duration::from_millis(500));
    let found = browse(&caller, &address).await;
    let why = found.expect_err("nobody is there");
    let is_said = why.starts_with("cannot connect: ") || why == "no answer within 0.5 s";
    assert!(is_said, "{why}");
}

// The project.

#[test]
fn a_mistake_in_an_opc_ua_device_is_found_at_the_start() {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 4840));
    let folder = folder(address, 1.0);
    let load = || Project::load(folder.path()).map_err(|it| it.to_string());
    let good = list("unit", address);
    for (place, value, problem) in [
        ("/points/0/node_id", Json::Null, "it needs node_id"),
        ("/points/0/data_type", Json::Null, "it needs data_type"),
        ("/points/0/data_type", json!("int16"), "not one of OPC UA"),
        ("/points/0/data_type", json!("Text"), "it must be the type"),
        ("/points/0/kind", json!("switch"), "of another kind"),
        (
            "/points/4/node_id",
            json!(format!("ns=2;s={AUTO}")),
            "another point has node ns=2;s=auto",
        ),
    ] {
        let mut list = good.clone();
        *list.pointer_mut(place).expect("a field") = value;
        write(folder.path(), "devices/unit.json", &list);
        let error = load().expect_err(problem);
        assert!(error.contains(problem), "{error}");
    }
    write(folder.path(), "devices/unit.json", &good);
    write(folder.path(), "devices/other.json", &list("other", address));
    let error = load().expect_err("two at the same address");
    assert!(error.contains("port: other is already at"), "{error}");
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

async fn carry_out(bms: &mut Bms, command: Command) -> Result<Answer, String> {
    let (answer, answered) = oneshot::channel();
    bms.answer(Order::Do(Box::new(command), answer));
    answered.await.expect("an answer")
}

async fn trend(bms: &mut Bms) -> Vec<f64> {
    let command = json!({ "type": "get-trend", "point": "unit/temperature" });
    let command = serde_json::from_value(command).expect("a command");
    match carry_out(bms, command).await {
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
async fn a_device_keeps_its_trends_and_alarms_when_it_changes_to_opc_ua() {
    let (modbus, points) = over_modbus();
    let folder = project(TIMEOUT_S, &[("unit", modbus.address, points)]);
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
    let warm = json!({
        "id": "warm", "text": "Too warm", "priority": "low",
        "point": "unit/temperature", "above": 25, "delay_s": 0,
    });
    write(folder.path(), "alarms.json", &alarms(&[warm], &[frost]));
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
        let bms = Bms::with_security(folder.path(), project, friend(), now);
        (bms.expect("a BMS"), protocol)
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

    let opcua = OpcuaDevice::start().await;
    opcua.set(FROST, true);
    opcua.set(TEMPERATURE, 26.0);
    let list = list("unit", opcua.address);
    write(folder.path(), "devices/unit.json", &list);
    let (mut bms, protocol) = start(now);
    assert_eq!(protocol, Protocol::OpcUa);
    for _ in 0..2 {
        bms.poll(now, now).await;
        now += INTERVAL;
    }
    assert_eq!(trend(&mut bms).await, [20.5, 20.5, 26.0, 26.0]);
    let on = Variant::Boolean(true);
    assert!(opcua.writes().contains(&(AUTO, on.clone())), "it is open");
    let alarms = state(&mut bms).await.alarms.expect("a list");
    let mut ids: Vec<_> = alarms.iter().map(|it| it.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["frost", "warm"]);
    let alarm = "frost".to_owned();
    let done = carry_out(&mut bms, Command::Acknowledge { alarm }).await;
    assert!(done.is_ok());
    bms.poll(now, now).await;
    assert!(opcua.writes().contains(&(ACKNOWLEDGE, on)));
    let after = settings.each_ref().map(|it| fs::read(it).expect("a file"));
    assert_eq!(after, before);
}

// The app.

#[tokio::test(flavor = "multi_thread")]
async fn a_person_trusts_a_device_in_the_app() {
    let device = OpcuaDevice::start().await;
    let folder = folder(device.address, TIMEOUT_S);
    let project = Project::load(folder.path()).expect("a project");
    let mut now = SystemTime::UNIX_EPOCH;
    let security = stranger(folder.path());
    let bms = Bms::with_security(folder.path(), project, security, now);
    let mut bms = bms.expect("a BMS");
    bms.poll(now, now).await;
    let asked = state(&mut bms).await.devices["unit"].certificate.clone();
    let asked = asked.expect("a question");

    let address = device.address.to_string();
    let browse = || Command::BrowseServer {
        address: address.clone(),
    };
    match carry_out(&mut bms, browse()).await {
        Ok(Answer::Untrusted(certificate)) => assert_eq!(certificate, asked),
        _ => panic!("the search should ask too"),
    }
    let fingerprint = asked.fingerprint;
    let done = carry_out(&mut bms, Command::TrustCertificate { fingerprint }).await;
    assert!(done.is_ok());
    now += INTERVAL;
    bms.poll(now, now).await;
    let state = state(&mut bms).await;
    assert_eq!(state.devices["unit"].contact, Quality::Online);
    assert_eq!(state.devices["unit"].certificate, None);
    match carry_out(&mut bms, browse()).await {
        Ok(Answer::Found(found)) => assert_eq!(found[0].device, "zone-unit-1"),
        _ => panic!("it should be found"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_sees_each_request_as_opc_ua_has_it() {
    let device = OpcuaDevice::start().await;
    let mut bms = Station::new(&device);
    bms.poll().await;
    bms.news();
    bms.decide("setpoint", Value::Number(22.0));
    bms.poller.poll(bms.poller.next()).await;
    let said = bms.news();
    let written = said.iter().find(|it| service(it) == Service::Write);
    let written = written.expect("a write");
    let Asked::OpcUa(asked) = &written.request else {
        panic!("{written:?}");
    };
    assert_eq!(asked.nodes, ["ns=2;s=setpoint"]);
    assert_eq!(asked.value, NUMBER(22.0));
    assert_eq!(written.answer, Ok(poller::Answer::Values(Vec::new())));
    // The device knows the BMS by this address, and it is the same for the whole session.
    let from = written.from.expect("an address");
    assert!(said.iter().all(|it| it.from == Some(from)));
}
