//! The devices over OPC UA, seen by a client on this computer. The client is of the same library
//! as our servers. `tests/protocols/opcua.mjs` does the same with an unrelated one.

use std::collections::BTreeMap;
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bsim_core::clock::{Clock, Control, Mode, steps_in};
use bsim_core::equipment::description::ProtocolName;
use bsim_core::equipment::library;
use bsim_core::model::commands::Edit;
use bsim_core::model::file;
use bsim_core::model::values::Value;
use bsim_core::points::{Activity, PointId, Points, Sender, What};
use bsim_core::protocols::opcua::{FIRST_PORT, Opcua};
use bsim_core::protocols::{
    AddressBook, AddressList, Device, Place, Protocol, Servers, interfaces,
};
use bsim_core::recorder::{Channel, Interval, Recorder};
use bsim_core::simulation::{Command, Request, Simulation};
use chrono::{DateTime as ChronoDateTime, NaiveDateTime, TimeDelta, Utc};
use opcua::client::{
    ClientBuilder, DataChangeCallback, HistoryReadAction, IdentityToken, Password, Session,
};
use opcua::types::{
    AttributeId, BrowseDescription, BrowseDirection, BrowseResultMask, DataValue, DateTime,
    EUInformation, HistoryData, HistoryReadValueId, MessageSecurityMode, NodeId, ObjectId, Range,
    ReadRawModifiedDetails, ReadValueId, ReferenceTypeId, StatusCode, TimestampsToReturn,
    UserTokenPolicy, Variant, WriteValue,
};
use serde_json::{Value as Json, json};
use tokio::runtime::Runtime;

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);
const MINUTE: Duration = Duration::from_secs(60);

const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;
const UNIT: &str = "ahu-1";
const ROOM_UNIT: &str = "room-unit-1";
const SETPOINT: &str = "setpoint";

#[expect(clippy::disallowed_methods, reason = "the servers run in real time")]
fn real_time() -> Instant {
    Instant::now()
}

#[track_caller]
fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = real_time();
    while !is_so() {
        assert!(begun.elapsed() < PATIENCE, "this never happened: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn point(device: &str, point: &str) -> PointId {
    format!("{device}/{point}").parse().expect("a point")
}

/// Where these tests keep the certificate, so that it is made only once. It is not the folder
/// of a real user.
fn secrets() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("opcua")
}

/// `buildings/one-room`, in Sweden, where every device speaks OPC UA and nothing else.
fn start() -> Clock<Simulation> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
    let copy = tempfile::tempdir().expect("a folder");
    for name in [
        "building.json",
        "rooms.json",
        "constructions.json",
        "equipment.json",
        "connections.json",
    ] {
        let text = fs::read_to_string(folder.join(name)).expect("a file");
        let mut file: Json = serde_json::from_str(&text).expect("JSON");
        if name == "building.json" {
            file["location"] = json!({
                "latitude_deg": 59.33, "longitude_deg": 18.07, "utc_offset_h": 1,
                "source": "Stockholm",
            });
        }
        if name == "constructions.json" {
            // The sun shines on a building with a place.
            file["window_types"][0]["g_value"] = json!(0.5);
        }
        let equipment = file.get_mut("equipment").and_then(Json::as_array_mut);
        for it in equipment.into_iter().flatten() {
            if [UNIT, ROOM_UNIT].contains(&it["id"].as_str().expect("an id")) {
                it["protocols"] = json!(["opc-ua"]);
            }
        }
        fs::write(copy.path().join(name), file.to_string()).expect("a file");
    }
    let building = file::load(copy.path(), &library()).expect("one-room should be valid");
    let clock = Simulation::start(building);
    clock.control().set_mode(Mode::Batch);
    clock
}

/// A building that is served. It ends when this is dropped.
struct Served {
    control: Control<Request>,
    lists: Vec<AddressList>,
    book: AddressBook,
    clock: Option<JoinHandle<()>>,
}

impl Served {
    fn new(mut clock: Clock<Simulation>, mode: Mode) -> Self {
        let control = clock.control();
        control.set_mode(mode);
        let opcua = Opcua::new(0, Some(secrets()));
        let servers = Servers::start(&[&opcua], clock.simulated(), control.clone());
        let servers = servers.expect("the servers should start");
        let lists = servers.address_lists().to_vec();
        let book = servers.address_book();
        let clock = thread::spawn(move || {
            clock.run();
            drop(servers);
        });
        Self {
            control,
            lists,
            book,
            clock: Some(clock),
        }
    }

    /// Standing still, after enough time for everything to have moved.
    fn paused() -> Self {
        let mut clock = start();
        clock.run_until(steps_in(20 * MINUTE));
        Self::new(clock, Mode::Paused)
    }

    fn list(&self, device: &str) -> &AddressList {
        let mut lists = self.lists.iter();
        let list = lists.find(|it| it.device.as_str() == device);
        list.unwrap_or_else(|| panic!("{device} is not on OPC UA"))
    }

    fn client(&self, device: &str) -> Client {
        let client = Client::connect(HERE, self.list(device).port, &Login::Nobody);
        client.expect("it should get in")
    }

    fn look<T: Send + 'static>(&self, look: impl FnOnce(&Points) -> T + Send + 'static) -> T {
        let (show, shown) = mpsc::channel();
        let look = move |_, simulation: &Simulation| {
            show.send(look(simulation.points())).expect("a listener");
        };
        self.control.send(Request::Look(Box::new(look)));
        shown.recv_timeout(PATIENCE).expect("a look")
    }

    fn activity(&self) -> Vec<Activity> {
        self.look(|points| points.activity().to_vec())
    }

    fn commanded(&self, device: &str, name: &str) -> Option<Value> {
        let point = point(device, name);
        self.look(move |points| points.values(&point).expect("a point").commanded)
    }

    fn change(&self, command: Command) {
        let (answer, answered) = mpsc::channel();
        let answer = Box::new(move |outcome| answer.send(outcome).expect("a listener"));
        self.control.send(Request::Change(command, answer));
        assert_eq!(answered.recv_timeout(PATIENCE), Ok(Ok(())));
    }

    fn speak(&self, device: &str, protocol: ProtocolName, on: bool) {
        self.change(Command::Edit(Edit::SetProtocol {
            equipment: point(device, "any").device,
            protocol,
            on,
        }));
    }

    /// Lets others in, or nobody again without an address.
    fn open(&self, address: Option<Ipv4Addr>) {
        let gate = self.book.gate();
        let runtime = Runtime::new().expect("a runtime");
        let done = runtime.block_on(async {
            match address {
                Some(address) => gate.open(address).await,
                None => gate.close().await,
            }
        });
        assert_eq!(done, Ok(()));
        assert_eq!(gate.now().not_served, []);
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.control.stop();
        if let Some(clock) = self.clock.take() {
            let ended = clock.join();
            assert!(ended.is_ok() || thread::panicking(), "the clock panicked");
        }
    }
}

/// Who a client says that it is, and how it talks.
enum Login {
    /// Without a signature.
    Nobody,
    /// Signed and encrypted, but without a name.
    SecretlyNobody,
    User(String, String),
}

/// The user whom the simulator has made for those on the local network.
fn user() -> (String, String) {
    let file = fs::read(secrets().join("user.json")).expect("a file");
    let user: Json = serde_json::from_slice(&file).expect("JSON");
    let text = |name: &str| user[name].as_str().expect("a text").to_owned();
    (text("name"), text("password"))
}

struct Client {
    runtime: Runtime,
    session: Arc<Session>,
}

impl Client {
    /// The error is that of the server when it does not want this client.
    fn connect(host: Ipv4Addr, port: u16, login: &Login) -> Result<Self, StatusCode> {
        let folder = tempfile::tempdir().expect("a folder");
        let mut client = ClientBuilder::new()
            .application_name("A client of the tests")
            .application_uri("urn:test-client")
            .pki_dir(folder.path())
            .create_sample_keypair(true)
            .trust_server_certs(true)
            .session_retry_limit(0)
            .request_timeout(PATIENCE)
            .client()
            .expect("a client");
        let (policy, mode) = match login {
            Login::Nobody => ("None", MessageSecurityMode::None),
            _ => ("Aes256-Sha256-RsaPss", MessageSecurityMode::SignAndEncrypt),
        };
        let (token, identity) = match login {
            Login::Nobody | Login::SecretlyNobody => {
                (UserTokenPolicy::anonymous(), IdentityToken::Anonymous)
            }
            Login::User(name, password) => (
                UserTokenPolicy::anonymous(),
                IdentityToken::UserName(name.clone(), Password::new(password.clone())),
            ),
        };
        let url = format!("opc.tcp://{host}:{port}/");
        let runtime = Runtime::new().expect("a runtime");
        let session = runtime.block_on(async {
            let endpoint = (url.as_str(), policy, mode, token);
            let connecting = client
                .connect_to_matching_endpoint(endpoint, identity)
                .await;
            let (session, events) = connecting.map_err(|error| error.status())?;
            let events = events.spawn();
            if session.wait_for_connection().await {
                return Ok(session);
            }
            // It has ended, and says why.
            Err(events.await.expect("no panic"))
        })?;
        Ok(Self { runtime, session })
    }

    fn is_there(&self) -> bool {
        let read = [ReadValueId::new_value(ObjectId::Server.into())];
        let read = self.session.read(&read, TimestampsToReturn::Both, 0.0);
        self.runtime.block_on(read).is_ok()
    }

    fn read(&self, node: &str) -> DataValue {
        let read = [ReadValueId::new_value(node.parse().expect("a node"))];
        let read = self.session.read(&read, TimestampsToReturn::Both, 0.0);
        self.runtime.block_on(read).expect("an answer").remove(0)
    }

    fn attribute(&self, node: &str, attribute: AttributeId) -> Option<Variant> {
        let read = ReadValueId {
            node_id: node.parse().expect("a node"),
            attribute_id: attribute as u32,
            ..ReadValueId::default()
        };
        let read = [read];
        let read = self.session.read(&read, TimestampsToReturn::Both, 0.0);
        let mut read = self.runtime.block_on(read).expect("an answer");
        read.remove(0).value
    }

    fn write(&self, values: &[(&str, Variant)]) -> Vec<StatusCode> {
        let values = values.iter().map(|(node, value)| WriteValue {
            node_id: node.parse().expect("a node"),
            attribute_id: AttributeId::Value as u32,
            value: DataValue::value_only(value.clone()),
            ..WriteValue::default()
        });
        let values: Vec<_> = values.collect();
        let written = self.session.write(&values);
        self.runtime.block_on(written).expect("an answer")
    }

    /// The names of what is below a node, with where it is.
    fn below(&self, node: &NodeId, by: ReferenceTypeId) -> BTreeMap<String, NodeId> {
        let browse = BrowseDescription {
            node_id: node.clone(),
            browse_direction: BrowseDirection::Forward,
            reference_type_id: by.into(),
            include_subtypes: true,
            node_class_mask: 0,
            result_mask: BrowseResultMask::All as u32,
        };
        let browse = [browse];
        let found = self.session.browse(&browse, 0, None);
        let mut found = self.runtime.block_on(found).expect("an answer");
        let found = found.remove(0).references.unwrap_or_default().into_iter();
        let found = found.map(|it| (it.browse_name.name.to_string(), it.node_id.node_id));
        found.collect()
    }

    /// The answer about one point, with no more than `most` records.
    fn history(&self, node: &str, from: DateTime, to: DateTime, most: u32) -> Vec<DataValue> {
        let mut records = Vec::new();
        let mut asked = HistoryReadValueId {
            node_id: node.parse().expect("a node"),
            ..HistoryReadValueId::default()
        };
        loop {
            let details = HistoryReadAction::ReadRawModifiedDetails(ReadRawModifiedDetails {
                is_read_modified: false,
                start_time: from,
                end_time: to,
                num_values_per_node: most,
                return_bounds: false,
            });
            let nodes = [asked.clone()];
            let read =
                self.session
                    .history_read(details, TimestampsToReturn::Source, false, &nodes);
            let answer = self.runtime.block_on(read).expect("an answer").remove(0);
            assert!(answer.status_code.is_good(), "{}", answer.status_code);
            let data = answer.history_data.inner_as::<HistoryData>();
            let page = data.expect("data").data_values.clone().unwrap_or_default();
            assert!(most == 0 || page.len() <= most as usize);
            records.extend(page);
            if answer.continuation_point.is_null_or_empty() {
                return records;
            }
            asked.continuation_point = answer.continuation_point;
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // The server may be gone.
        let _ = self.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(1), self.session.disconnect()).await
        });
    }
}

fn node_of(list: &AddressList, name: &str) -> String {
    let point = list.points.iter().find(|it| it.point.as_str() == name);
    match &point.expect(name).place {
        Place::Node { node_id, .. } => node_id.clone(),
        other => panic!("{other:?}"),
    }
}

/// What a variable should hold for `value`.
fn variant(value: Value) -> Variant {
    match value {
        Value::Switch(on) => on.into(),
        Value::Number(number) => number.into(),
    }
}

/// A simulated moment, as the servers tell it: the building is an hour ahead of UTC.
fn utc(at: NaiveDateTime) -> DateTime {
    ChronoDateTime::<Utc>::from_naive_utc_and_offset(at - TimeDelta::hours(1), Utc).into()
}

#[test]
fn a_device_is_an_object_with_a_variable_for_each_point() {
    let served = Served::paused();
    for device in [UNIT, ROOM_UNIT] {
        let list = served.list(device);
        let client = served.client(device);
        let objects = client.below(&ObjectId::ObjectsFolder.into(), ReferenceTypeId::Organizes);
        // There is no other device on its server.
        assert!(!objects.contains_key(if device == UNIT { ROOM_UNIT } else { UNIT }));
        let object = &objects[device];
        let name = client.attribute(&object.to_string(), AttributeId::DisplayName);
        let Some(Variant::LocalizedText(name)) = name else {
            panic!("{name:?}");
        };
        assert_eq!(name.text.as_ref(), list.name);

        let variables = client.below(object, ReferenceTypeId::HasComponent);
        assert_eq!(variables.len(), list.points.len());
        for it in &list.points {
            let node = node_of(list, it.point.as_str());
            assert_eq!(variables[it.point.as_str()].to_string(), node);
            let access = client.attribute(&node, AttributeId::AccessLevel);
            // The current value and its history can be read. The second bit is for writing.
            let writable = it.access == bsim_core::points::Access::ReadWrite;
            assert_eq!(
                access,
                Some(Variant::Byte(if writable { 0b111 } else { 0b101 }))
            );

            let about = client.below(&node.parse().expect("a node"), ReferenceTypeId::HasProperty);
            let property = |name: &str| client.read(&about[name].to_string()).value;
            let Some(unit) = &it.unit else {
                assert!(about.contains_key("TrueState"), "{about:?}");
                continue;
            };
            let Some(Variant::ExtensionObject(range)) = property("EURange") else {
                panic!("{node} has no range");
            };
            let range = range.inner_as::<Range>().expect("a range");
            assert_eq!((range.low, range.high), (it.min, it.max));
            let Some(Variant::ExtensionObject(units)) = property("EngineeringUnits") else {
                panic!("{node} has no unit");
            };
            let units = units.inner_as::<EUInformation>().expect("a unit");
            assert_eq!(units.display_name.text.as_ref(), unit);
            assert!(units.unit_id > 0, "{unit}");
        }
    }
}

#[test]
fn a_client_reads_what_is_measured_and_commanded_with_its_quality() {
    let served = Served::paused();
    let list = served.list(UNIT);
    let client = served.client(UNIT);
    let now = served.control.status().now.date_time();
    for it in &list.points {
        let id = point(UNIT, it.point.as_str());
        let values = served.look(move |points| points.values(&id).expect("a point"));
        let read = client.read(&node_of(list, it.point.as_str()));
        let shown = match it.access {
            bsim_core::points::Access::Read => values.measured.or(values.commanded),
            bsim_core::points::Access::ReadWrite => values.commanded,
        };
        assert_eq!(read.value, shown.map(variant), "{}", it.point);
        assert_eq!(read.status.unwrap_or_default(), StatusCode::Good);
        assert_eq!(read.source_timestamp, Some(utc(now)));
    }

    // The first read after a change shows it.
    served.change(Command::SetHand {
        point: point(UNIT, "heating-valve"),
        value: Value::Number(30.0),
    });
    let read = client.read(&node_of(list, "heating-valve"));
    assert_eq!(read.status, Some(StatusCode::GoodLocalOverride));
}

#[test]
fn a_write_is_done_or_refused_with_the_reason() {
    let served = Served::paused();
    let list = served.list(ROOM_UNIT);
    let client = served.client(ROOM_UNIT);
    let (setpoint, temperature) = (node_of(list, SETPOINT), node_of(list, "room-temperature"));
    assert_eq!(
        client.write(&[(&setpoint, 22.5.into())]),
        [StatusCode::Good]
    );
    assert_eq!(client.read(&setpoint).value, Some(22.5.into()));
    let activity = served.activity();
    let last = activity.last().expect("an activity");
    let Sender::Address(sender) = last.who else {
        panic!("{:?}", last.who);
    };
    assert_eq!(sender.ip(), HERE);
    assert_ne!(sender.port(), list.port);
    assert!(
        matches!(&last.what, What::Point { point: it, .. } if *it == point(ROOM_UNIT, SETPOINT))
    );

    let max = list.points.iter().find(|it| it.point.as_str() == SETPOINT);
    let max = max.expect("the setpoint").max;
    let refused = [
        (
            &setpoint,
            Variant::from(max + 0.1),
            StatusCode::BadOutOfRange,
        ),
        (&setpoint, (-1000.0).into(), StatusCode::BadOutOfRange),
        (&setpoint, f64::NAN.into(), StatusCode::BadOutOfRange),
        (&setpoint, true.into(), StatusCode::BadTypeMismatch),
        (&temperature, 21.0.into(), StatusCode::BadNotWritable),
    ];
    for (node, value, status) in refused {
        assert_eq!(
            client.write(&[(node, value.clone())]),
            [status],
            "{value:?}"
        );
    }
    let unknown = client.write(&[("ns=2;s=nothing", 21.0.into())]);
    assert_eq!(unknown, [StatusCode::BadNodeIdUnknown]);
    assert_eq!(served.activity().len(), activity.len());
    assert_eq!(
        served.commanded(ROOM_UNIT, SETPOINT),
        Some(Value::Number(22.5))
    );

    // One that is refused does not stop the others.
    let both = client.write(&[(&temperature, 21.0.into()), (&setpoint, 21.5.into())]);
    assert_eq!(both, [StatusCode::BadNotWritable, StatusCode::Good]);
    assert_eq!(
        served.commanded(ROOM_UNIT, SETPOINT),
        Some(Value::Number(21.5))
    );
}

#[test]
fn an_hour_of_history_is_what_the_recorder_has() {
    let mut clock = start();
    let devices = Device::all(clock.simulated());
    // What a device shows of each point. The recorder knows the true value too.
    let points = clock.simulated().points();
    let points = devices.iter().flat_map(|it| &it.points).map(|it| {
        let values = points.values(&it.id).expect("a point");
        let is_measured = values.measured.is_some() && it.access == bsim_core::points::Access::Read;
        let version = if is_measured { "measured" } else { "commanded" };
        (it.id.clone(), format!("{}:{version}", it.id))
    });
    let points: Vec<_> = points.collect();
    let channels = points
        .iter()
        .map(|(_, it)| it.parse::<Channel>().expect("a channel"));
    let minute = Interval::from_seconds(60.0).expect("an interval");
    let recorder = Recorder::new(clock.simulated().points(), channels, minute);
    let mut recorder = recorder.expect("a recorder");
    let control = clock.control();
    for minutes in 0..=90 {
        if minutes == 40 {
            let hand = Command::SetHand {
                point: point(UNIT, "heating-valve"),
                value: Value::Number(77.0),
            };
            control.send(Request::Change(hand, Box::new(|_| {})));
        }
        clock.run_until(steps_in(minutes * MINUTE));
        recorder.record(control.status().now, clock.simulated().points());
    }
    let served = Served::new(clock, Mode::Paused);
    let times = recorder.times();
    let (from, to) = (times[20].date_time(), times[80].date_time());
    let columns: Vec<_> = recorder.columns().collect();
    let mut changed = 0;
    for device in [UNIT, ROOM_UNIT] {
        let client = served.client(device);
        let of_device = points.iter().zip(&columns);
        for ((id, _), (title, recorded)) in
            of_device.filter(|((id, _), _)| id.device.as_str() == device)
        {
            let node = node_of(served.list(device), id.point.as_str());
            let history = client.history(&node, utc(from), utc(to), 0);
            let read = history.iter().map(|it| {
                let time = it.source_timestamp.expect("a time");
                (time, it.value.clone().expect("a value"))
            });
            let read: Vec<_> = read.collect();
            let expected = (20..80).map(|row| {
                let value = recorded[row].expect("a value");
                (utc(times[row].date_time()), variant(value))
            });
            assert_eq!(read, expected.collect::<Vec<_>>(), "{title}");
            changed += usize::from(read.iter().any(|it| it.1 != read[0].1));

            // The same in pages, and with the newest first.
            let pages = client.history(&node, utc(from), utc(to), 7);
            assert_eq!(pages, history, "{title}");
            let (last, before) = (utc(times[79].date_time()), utc(times[19].date_time()));
            let mut backwards = client.history(&node, last, before, 0);
            backwards.reverse();
            assert_eq!(backwards, history, "{title}");
        }
    }
    assert!(changed > 3, "only {changed} points have moved");
}

#[test]
fn a_subscriber_is_told_what_changes() {
    let served = Served::paused();
    let list = served.list(ROOM_UNIT);
    let client = served.client(ROOM_UNIT);
    let told: Arc<Mutex<Vec<Variant>>> = Arc::default();
    let heard = Arc::clone(&told);
    let on_change = DataChangeCallback::new(move |value, _| {
        let value = value.value.expect("a value");
        heard.lock().expect("no panic").push(value);
    });
    let node: NodeId = node_of(list, SETPOINT).parse().expect("a node");
    client.runtime.block_on(async {
        let every = Duration::from_millis(100);
        let session = &client.session;
        let subscription = session.create_subscription(every, 100, 20, 100, 0, true, on_change);
        let subscription = subscription.await.expect("a subscription");
        let both = TimestampsToReturn::Both;
        let created = session.create_monitored_items(subscription, both, vec![node.into()]);
        let created = created.await.expect("an item");
        assert_eq!(created[0].result.status_code, StatusCode::Good);
    });
    let told_so_far = || told.lock().expect("no panic").clone();
    wait_for("the first value", || told_so_far().len() == 1);
    // Not by this client.
    served.change(Command::Write {
        who: Sender::You,
        point: point(ROOM_UNIT, SETPOINT),
        value: Value::Number(23.5),
    });
    wait_for("the change", || told_so_far().len() == 2);
    assert_eq!(told_so_far()[1], 23.5.into());
}

#[test]
fn a_signed_connection_can_have_a_user_whom_the_activity_list_names() {
    let served = Served::paused();
    let list = served.list(ROOM_UNIT);
    let connect = |login| Client::connect(HERE, list.port, &login);
    assert!(connect(Login::SecretlyNobody).is_ok());

    let (name, password) = user();
    let wrong = connect(Login::User(name.clone(), "wrong".to_owned()));
    assert_eq!(wrong.map(|_| ()), Err(StatusCode::BadIdentityTokenRejected));
    let client = connect(Login::User(name.clone(), password)).expect("the right password");
    let written = client.write(&[(&node_of(list, SETPOINT), 22.0.into())]);
    assert_eq!(written, [StatusCode::Good]);
    let who = served.activity().pop().expect("an activity").who;
    let Sender::User {
        name: named,
        address,
    } = &who
    else {
        panic!("{who:?}");
    };
    assert_eq!((&**named, address.ip()), (name.as_str(), HERE.into()));
}

/// Every address of this computer but the usual one for programs on it.
fn other_addresses() -> Vec<Ipv4Addr> {
    let cards = interfaces().expect("the system should tell");
    let mut addresses: Vec<_> = cards.iter().map(|it| it.address).collect();
    let second = Ipv4Addr::new(127, 0, 0, 2);
    if std::net::UdpSocket::bind((second, 0)).is_ok() {
        addresses.insert(0, second);
    }
    addresses
}

fn answers(address: Ipv4Addr, port: u16) -> bool {
    let there = SocketAddr::from((address, port));
    TcpStream::connect_timeout(&there, Duration::from_millis(300)).is_ok()
}

#[test]
fn it_answers_only_on_this_computer_until_a_person_opens_it() {
    let served = Served::paused();
    let port = served.list(ROOM_UNIT).port;
    let others = other_addresses();
    let &other = others.first().expect("this computer has only 127.0.0.1");
    assert!(answers(HERE, port));
    for &address in &others {
        assert!(!answers(address, port), "it answers on {address}");
    }

    let here = served.client(ROOM_UNIT);
    served.open(Some(other));
    // Those on the network need a password and a signature. This computer needs neither.
    for login in [Login::Nobody, Login::SecretlyNobody] {
        assert!(Client::connect(other, port, &login).is_err());
    }
    let (name, password) = user();
    let there = Client::connect(other, port, &Login::User(name, password));
    let there = there.expect("the right password");
    let setpoint = node_of(served.list(ROOM_UNIT), SETPOINT);
    assert_eq!(there.write(&[(&setpoint, 22.0.into())]), [StatusCode::Good]);

    served.open(None);
    assert!(!there.is_there(), "it is still connected");
    assert!(!answers(other, port));
    assert!(here.is_there(), "nobody may disturb this one");
}

#[test]
fn a_silent_device_ends_its_connections_and_answers_again_later() {
    let served = Served::paused();
    let (unit, room_unit) = (served.client(UNIT), served.client(ROOM_UNIT));
    assert!(unit.is_there() && room_unit.is_there());
    served.change(Command::Edit(Edit::Disconnect {
        connection: "ahu-1-cable".to_owned().try_into().expect("an id"),
    }));
    // It notices that at the next step.
    served.control.set_mode(Mode::Batch);
    wait_for("it has no power", || !unit.is_there());
    assert!(room_unit.is_there());
    let port = served.list(UNIT).port;
    assert!(Client::connect(HERE, port, &Login::Nobody).is_err());

    served.change(Command::Undo);
    let mut again = None;
    wait_for("it answers", || {
        again = Client::connect(HERE, port, &Login::Nobody).ok();
        again.is_some()
    });
    assert!(again.expect("a client").is_there());
}

#[test]
fn a_device_that_ceases_to_speak_opc_ua_keeps_its_port_and_disturbs_nobody() {
    let served = Served::paused();
    let (unit, room_unit) = (served.client(UNIT), served.client(ROOM_UNIT));
    served.speak(UNIT, ProtocolName::OpcUa, false);
    wait_for("the connection ends", || !unit.is_there());
    assert!(room_unit.is_there());
    let now = served.book.now();
    assert!(now.iter().all(|it| it.device.as_str() != UNIT), "{now:?}");

    served.speak(UNIT, ProtocolName::OpcUa, true);
    let list = served.list(UNIT);
    wait_for("it has the same address", || {
        served.book.now().contains(list)
    });
    assert!(served.client(UNIT).is_there());
    assert!(room_unit.is_there());
}

#[test]
fn the_ports_are_in_the_order_of_the_building_also_for_those_that_do_not_speak_it() {
    let mut devices = Device::all(start().simulated());
    let opcua = Opcua::new(FIRST_PORT, None);
    let ports = |devices: &[Device]| -> Vec<_> {
        let lists = opcua.address_lists(devices).into_iter();
        lists.map(|it| (it.device.to_string(), it.port)).collect()
    };
    let (unit, room_unit) = ((UNIT.to_owned(), 4840), (ROOM_UNIT.to_owned(), 4841));
    assert_eq!(ports(&devices), [unit, room_unit.clone()]);
    devices[0].protocols.clear();
    assert_eq!(ports(&devices), [room_unit]);
}

#[test]
fn a_modbus_gateway_has_no_port_and_the_devices_behind_it_have_their_own() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/modbus-gateway");
    let building = file::load(&folder, &library()).expect("it should be valid");
    let mut devices = Device::all(Simulation::start(building).simulated());
    let mut expected = Vec::new();
    for device in &mut devices {
        device.protocols = [ProtocolName::OpcUa].into();
        if device.gateway.is_none() {
            expected.push(device.id.clone());
        }
    }
    assert!(expected.len() >= 40 && expected.len() < devices.len());
    let lists = Opcua::new(FIRST_PORT, None).address_lists(&devices);
    let found: Vec<_> = lists.iter().map(|it| it.device.clone()).collect();
    assert_eq!(found, expected);
    for (list, port) in lists.iter().zip(FIRST_PORT..) {
        assert_eq!((list.port, list.unit_number), (port, None));
    }
}

#[test]
fn some_types_speak_it_at_first_and_the_bms_still_reads_them_over_modbus() {
    let library = library();
    for id in [
        "main-switchboard",
        "floor-board",
        "refrigeration-plant",
        "co2-plant",
    ] {
        let kind = &library[id];
        assert_eq!(kind.protocol, ProtocolName::ModbusTcp, "{id}");
        let usual = kind.usual_protocols();
        let both = [ProtocolName::ModbusTcp, ProtocolName::OpcUa];
        assert_eq!(usual, both.into(), "{id}");
    }
}
