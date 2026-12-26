//! Who can reach `bsim-core serve`: only programs on this computer, until a person lets others
//! on the local network in. And what happens to those who are connected when a device begins or
//! ceases to speak a protocol.
//!
//! "Others" are played by this computer, over another address of its own. 127.0.0.2 is one on
//! Windows and Linux. The real network cards are only used to see that nobody listens there,
//! because the firewall of Windows would ask a person about a program that does.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use bacnet_client::client::{BACnetClient, Broadcast};
use bacnet_encoding::primitives::decode_application_value;
use bacnet_services::who_is::DeviceInstanceRange;
use bacnet_transport::bip::{BipMode, BipTransport, ForeignDeviceConfig};
use bacnet_types::enums::{ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bsim_core::api::SUBPROTOCOL;
use bsim_core::protocols::interfaces;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::Runtime;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Message, WebSocket, client};

const KEY: &str = "a-key-for-tests-with-40-characters-in-it";
const TIME_KEY: &str = "another-key-for-the-bms-with-many-characters";

const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;
const UNIT: &str = "ahu-1";
const ROOM_UNIT: &str = "room-unit-1";
const ROOM_UNIT_NUMBER: u32 = 1002;

/// Longer than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(20);
/// Much longer than this computer needs to answer itself.
const SILENCE: Duration = Duration::from_millis(700);

fn one_room() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room")
}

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

/// Every address of this computer but the usual one for programs on it.
fn other_addresses() -> Vec<Ipv4Addr> {
    let cards = interfaces().expect("the system should tell");
    let mut addresses: Vec<_> = cards.iter().map(|it| it.address).collect();
    let second = Ipv4Addr::new(127, 0, 0, 2);
    if UdpSocket::bind((second, 0)).is_ok() {
        addresses.insert(0, second);
    }
    addresses
}

/// The one that is opened. macOS has no second address of its own, and nobody is asked there.
fn network_address() -> Ipv4Addr {
    let addresses = other_addresses();
    *addresses.first().expect("a second address")
}

/// `bsim-core serve`, as the app starts it.
struct Core {
    process: Child,
    api: u16,
    time: u16,
    /// Of each device over Modbus TCP: first that of the unit, and then that of the room unit.
    modbus: [u16; 2],
    /// Of the router.
    bacnet: u16,
    client: Client,
    _user: TempDir,
}

impl Core {
    fn start() -> Self {
        let user = TempDir::new().expect("a folder");
        let mut process = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
            .arg("serve")
            .arg(one_room())
            .args([
                "--followers",
                "--modbus-port",
                "0",
                "--bacnet-port",
                "0",
                "--opcua-port",
                "0",
            ])
            .env("BSIM_USER_FOLDER", user.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("bsim-core should start");
        let keys = format!("{KEY}\n{TIME_KEY}\n");
        let input = process.stdin.as_mut().expect("an input");
        input.write_all(keys.as_bytes()).expect("it reads the keys");
        let output = BufReader::new(process.stdout.take().expect("an output"));
        let mut lines = output.lines().map(|it| it.expect("a line"));
        let mut line = || lines.next().expect("another line");
        let (api, time) = (line(), line());
        let port = |line: &str| {
            let address = line.split(' ').nth(2).expect("an address");
            let address: SocketAddr = address.parse().expect(line);
            assert_eq!(address.ip(), HERE, "{line}");
            address.port()
        };
        let modbus = [port(&line()), port(&line())];
        let bacnet = line();
        assert!(bacnet.starts_with("room-unit-1 bacnet-ip"), "{bacnet}");
        let api = api.parse().expect("a port");
        Self {
            api,
            time: time.parse().expect("a port"),
            modbus,
            bacnet: port(&bacnet),
            client: Client::connect(api),
            process,
            _user: user,
        }
    }

    fn set_protocol(&mut self, equipment: &str, protocol: &str, on: bool) {
        self.client.command(json!({
            "type": "set-protocol", "equipment": equipment, "protocol": protocol, "on": on,
        }));
        // The servers follow a moment later.
        self.client.model_where(|network| {
            let of_device = |it: &&Value| it["device"] == equipment && it["protocol"] == protocol;
            network.iter().any(|it| of_device(&it)) == on
        });
    }

    fn open(&mut self, address: Ipv4Addr) {
        self.client
            .command(json!({ "type": "open-network", "address": address }));
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        // It is not asked to end: that is what the other tests are for.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// The app.
struct Client {
    socket: WebSocket<TcpStream>,
    model: Value,
    state: Value,
}

impl Client {
    fn connect(port: u16) -> Self {
        let stream = TcpStream::connect((HERE, port)).expect("a connection");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        let request = format!("ws://127.0.0.1:{port}").into_client_request();
        let mut request = request.expect("a request");
        let offer = format!("{SUBPROTOCOL}, {KEY}");
        let offer = HeaderValue::from_str(&offer).expect("a header");
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", offer);
        let (socket, _) = client(request, stream).expect("the key should be right");
        let mut client = Self {
            socket,
            model: Value::Null,
            state: Value::Null,
        };
        while client.state.is_null() {
            client.next();
        }
        client
    }

    fn next(&mut self) -> Value {
        loop {
            let Message::Text(text) = self.socket.read().expect("a message") else {
                continue;
            };
            let message: Value = serde_json::from_str(&text).expect("JSON");
            if message["type"] == "model" {
                self.model = message.clone();
            }
            if message["type"] == "state" {
                if let Some(changes) = message["model"].as_object() {
                    for (field, value) in changes {
                        self.model[field] = value.clone();
                    }
                }
                self.state = message.clone();
            }
            return message;
        }
    }

    fn ask(&mut self, command: Value) -> Value {
        let message = json!({ "id": 1, "command": command }).to_string();
        self.socket.send(Message::text(message)).expect("a core");
        loop {
            let answer = self.next();
            if answer["id"] == 1 {
                return answer;
            }
        }
    }

    #[track_caller]
    fn command(&mut self, command: Value) {
        let answer = self.ask(command);
        assert_eq!(answer["type"], "accepted", "{answer}");
        // The next state has it.
        while self.next()["type"] != "state" {}
    }

    /// Waits until the address lists are so.
    #[track_caller]
    fn model_where(&mut self, is_so: impl Fn(&[Value]) -> bool) {
        wait_for("the address lists follow", || {
            let is_there = is_so(self.model["network"].as_array().expect("lists"));
            if !is_there {
                self.next();
            }
            is_there
        });
    }

    fn equipment(&self, id: &str) -> &Value {
        let equipment = self.model["equipment"].as_array().expect("equipment");
        let found = equipment.iter().find(|it| it["id"] == id);
        found.expect("it should be there")
    }

    fn list(&self, device: &str, protocol: &str) -> &Value {
        let lists = self.model["network"].as_array().expect("lists");
        let mut lists = lists.iter();
        let list = lists.find(|it| it["device"] == device && it["protocol"] == protocol);
        list.unwrap_or_else(|| panic!("{device} is not on {protocol}"))
    }
}

/// A Modbus client that stays connected.
struct Modbus(TcpStream);

impl Modbus {
    fn connect(address: Ipv4Addr, port: u16) -> Self {
        let stream = TcpStream::connect((address, port)).expect("a connection");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        Self(stream)
    }

    /// The first input register, which is a temperature in both devices.
    fn read(&mut self) -> io::Result<i16> {
        self.0
            .write_all(&[0, 1, 0, 0, 0, 6, 0, 4, 0, 0, 0, 1])
            .and_then(|()| {
                let mut answer = [0; 11];
                self.0.read_exact(&mut answer)?;
                assert_eq!(answer[7..9], [4, 2], "it should not be an exception");
                Ok(i16::from_be_bytes([answer[9], answer[10]]))
            })
    }

    /// Whether the other side ends it by itself.
    fn has_ended(mut self) -> bool {
        use io::ErrorKind::{ConnectionAborted, ConnectionReset};
        match self.0.read(&mut [0]) {
            Ok(count) => count == 0,
            // Everything else is only the end of our patience.
            Err(error) => [ConnectionAborted, ConnectionReset].contains(&error.kind()),
        }
    }
}

fn listens(address: Ipv4Addr, port: u16) -> bool {
    TcpStream::connect_timeout(&(address, port).into(), SILENCE).is_ok()
}

/// Whether a BACnet router is there: it answers whoever wants to register for a minute.
fn has_router(address: Ipv4Addr, port: u16) -> bool {
    let socket = UdpSocket::bind((address, 0)).expect("a socket");
    socket.set_read_timeout(Some(SILENCE)).expect("a time");
    let _ = socket.send_to(&[0x81, 5, 0, 6, 0, 60], (address, port));
    // On Windows, an error says that nobody listens.
    let mut answer = [0; 6];
    let read = socket.recv(&mut answer);
    read.is_ok() && answer[..2] == [0x81, 0]
}

/// What can be reached over `address`.
fn reached(core: &Core, address: Ipv4Addr) -> Vec<&'static str> {
    let [unit, room_unit] = core.modbus;
    let tcp = [
        ("the local API", core.api),
        ("the time", core.time),
        ("the unit", unit),
        ("the room unit", room_unit),
    ];
    thread::scope(|scope| {
        let tcp = tcp.map(|(name, port)| (name, scope.spawn(move || listens(address, port))));
        let router = scope.spawn(|| has_router(address, core.bacnet));
        let all = tcp.into_iter().chain([("the router", router)]);
        let reached = all.filter_map(|(name, it)| it.join().expect("an answer").then_some(name));
        reached.collect()
    })
}

/// The same for several addresses at once.
fn reached_over(core: &Core, addresses: &[Ipv4Addr]) -> Vec<(Ipv4Addr, Vec<&'static str>)> {
    thread::scope(|scope| {
        let asked = addresses
            .iter()
            .map(|&address| (address, scope.spawn(move || reached(core, address))));
        let asked: Vec<_> = asked.collect();
        let answers = asked.into_iter();
        let answers = answers.map(|(address, it)| (address, it.join().expect("an answer")));
        answers.filter(|(_, it)| !it.is_empty()).collect()
    })
}

const DEVICES: [&str; 3] = ["the unit", "the room unit", "the router"];

#[test]
fn nobody_else_can_connect_until_a_person_allows_it_and_not_after_a_restart() {
    let network = network_address();
    let others = other_addresses();
    let mut core = Core::start();
    // Everything is there, so silence elsewhere means something.
    assert_eq!(reached(&core, HERE).len(), 5);
    assert_eq!(reached_over(&core, &others), []);
    assert_eq!(core.client.state["open_on"], Value::Null);

    core.open(network);
    assert_eq!(core.client.state["open_on"], json!(network));
    assert_eq!(core.client.state["not_served"], Value::Null);
    // One network card was chosen, and nobody chose the local API or the time of the clock.
    let devices = vec![(network, DEVICES.to_vec())];
    assert_eq!(reached_over(&core, &others), devices);
    assert_eq!(reached(&core, HERE).len(), 5);

    drop(core);
    let core = Core::start();
    assert_eq!(reached_over(&core, &others), []);
    assert_eq!(core.client.state["open_on"], Value::Null);
}

#[test]
fn others_read_the_same_until_the_network_is_closed_again() {
    let network = network_address();
    let mut core = Core::start();
    core.client
        .command(json!({ "type": "set-mode", "mode": { "type": "paused" } }));
    let [unit, room_unit] = core.modbus;
    let mut here = Modbus::connect(HERE, unit);
    let bacnet_here = Bacnet::connect(HERE, core.bacnet);
    let temperature = bacnet_here.room_temperature().expect("an answer");
    let supply_air = here.read().expect("an answer");

    core.open(network);
    for (device, protocol) in [
        (UNIT, "modbus-tcp"),
        (ROOM_UNIT, "modbus-tcp"),
        (ROOM_UNIT, "bacnet-ip"),
    ] {
        let list = core.client.list(device, protocol);
        assert_eq!(list["host"], "127.0.0.1", "it stays where it was");
        assert_eq!(list["network_host"], json!(network));
    }
    let mut there = Modbus::connect(network, unit);
    assert_eq!(there.read().ok(), Some(supply_air));
    let bacnet_there = Bacnet::connect(network, core.bacnet);
    assert_eq!(bacnet_there.room_temperature(), Some(temperature.clone()));

    // The file for the other computer has the address that it can use.
    let export = |device: &str| {
        json!({
            "type": "export-addresses", "device": device, "protocol": "bacnet-ip",
            "for_others": true, "format": "json",
        })
    };
    let file = core.client.ask(export(ROOM_UNIT));
    let file: Value = serde_json::from_str(file["text"].as_str().expect("a file")).expect("JSON");
    assert_eq!(file["host"], json!(network));
    assert_eq!(file["port"], json!(core.bacnet));
    assert_eq!(core.client.ask(export(UNIT))["type"], "refused");

    // A device that begins to speak a protocol is open too, and one that ceases is not.
    core.set_protocol(UNIT, "bacnet-ip", true);
    let list = core.client.list(UNIT, "bacnet-ip");
    assert_eq!(list["network_host"], json!(network));
    core.set_protocol(ROOM_UNIT, "modbus-tcp", false);
    assert!(!listens(network, room_unit));

    core.client.command(json!({ "type": "close-network" }));
    assert_eq!(core.client.state["open_on"], Value::Null);
    let list = core.client.list(UNIT, "modbus-tcp");
    assert_eq!(list["network_host"], Value::Null);
    assert!(there.has_ended(), "who was connected must not stay so");
    assert_eq!(bacnet_there.room_temperature(), None);
    assert_eq!(reached(&core, network), [""; 0]);
    // Programs on this computer have noticed nothing.
    assert_eq!(here.read().ok(), Some(supply_air));
    assert_eq!(bacnet_here.room_temperature(), Some(temperature.clone()));

    // It can be opened again at once.
    core.open(network);
    assert_eq!(core.client.state["not_served"], Value::Null);
    let again = Modbus::connect(network, unit).read();
    assert_eq!(again.ok(), Some(supply_air));
}

#[test]
fn only_an_address_of_one_network_card_can_be_opened() {
    let mut core = Core::start();
    // The last one is for examples in books.
    for address in ["0.0.0.0", "127.0.0.1", "255.255.255.255", "192.0.2.1"] {
        let command = json!({ "type": "open-network", "address": address });
        let answer = core.client.ask(command);
        assert_eq!(answer["type"], "refused", "{address}");
        assert!(
            answer["reason"]
                .as_str()
                .is_some_and(|it| it.contains(address))
        );
    }
    let cards = core
        .client
        .ask(json!({ "type": "list-network-interfaces" }));
    let expected = json!(interfaces().expect("the system should tell"));
    assert_eq!(cards["interfaces"], expected);
    assert_eq!(core.client.state["open_on"], Value::Null);
}

#[test]
fn changing_the_protocol_of_one_device_does_not_disturb_connections_to_the_others() {
    let mut core = Core::start();
    let [unit, room_unit] = core.modbus;
    let is_over = AtomicBool::new(false);
    let answers = [const { AtomicU32::new(0) }; 2];
    let bacnet = core.bacnet;
    thread::scope(|scope| {
        // Both talk to the room unit all the time, over one connection.
        scope.spawn(|| {
            let mut modbus = Modbus::connect(HERE, room_unit);
            while !is_over.load(Ordering::Relaxed) {
                modbus.read().expect("the connection should hold");
                answers[0].fetch_add(1, Ordering::Relaxed);
            }
        });
        scope.spawn(|| {
            let bacnet = Bacnet::connect(HERE, bacnet);
            while !is_over.load(Ordering::Relaxed) {
                bacnet.room_temperature().expect("it should answer");
                answers[1].fetch_add(1, Ordering::Relaxed);
            }
        });
        // Whatever happens here, those two must end.
        let _end = OnDrop(|| is_over.store(true, Ordering::Relaxed));
        let and_they_go_on = || {
            for answers in &answers {
                let before = answers.load(Ordering::Relaxed);
                wait_for("the others get answers", || {
                    answers.load(Ordering::Relaxed) > before + 3
                });
            }
        };
        and_they_go_on();

        let mut modbus = Modbus::connect(HERE, unit);
        modbus.read().expect("an answer");
        core.set_protocol(UNIT, "bacnet-ip", true);
        and_they_go_on();
        // Not even the unit itself loses those who are connected over the other protocol.
        modbus.read().expect("the connection should hold");
        assert_eq!(core.client.list(UNIT, "bacnet-ip")["device_number"], 1001);

        core.set_protocol(UNIT, "modbus-tcp", false);
        and_they_go_on();
        assert!(modbus.read().is_err(), "it does not speak Modbus any more");
        assert_eq!(
            core.client.equipment(UNIT)["protocols"],
            json!(["bacnet-ip"])
        );

        core.set_protocol(UNIT, "modbus-tcp", true);
        and_they_go_on();
        assert_eq!(core.client.list(UNIT, "modbus-tcp")["port"], unit);
        Modbus::connect(HERE, unit).read().expect("an answer");

        // It can be undone as every change, and is then as if nobody had chosen anything.
        for _ in 0..3 {
            core.client.command(json!({ "type": "undo" }));
        }
        core.client.model_where(|network| {
            let mut unit = network.iter().filter(|it| it["device"] == UNIT);
            unit.next().is_some_and(|it| it["protocol"] == "modbus-tcp") && unit.next().is_none()
        });
        assert_eq!(core.client.equipment(UNIT)["protocols"], Value::Null);
        and_they_go_on();
    });
}

struct OnDrop<F: Fn()>(F);

impl<F: Fn()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        self.0();
    }
}

#[test]
fn the_building_file_keeps_the_protocols_and_nothing_of_the_network() {
    let folder = TempDir::new().expect("a folder");
    let saved = folder.path().join("saved");
    let mut core = Core::start();
    core.set_protocol(UNIT, "bacnet-ip", true);
    core.set_protocol(UNIT, "modbus-tcp", false);
    core.open(network_address());
    core.client
        .command(json!({ "type": "save-as", "folder": saved }));
    for file in fs::read_dir(&saved).expect("a folder") {
        let text = fs::read_to_string(file.expect("a file").path()).expect("a file");
        let address = network_address().to_string();
        assert!(!text.contains(&address) && !text.contains("open_on"));
    }

    // No other device has moved when it is opened again.
    let printed = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("addresses")
        .arg(&saved)
        .args(["--format", "json"])
        .output()
        .expect("bsim-core should run");
    let error = String::from_utf8_lossy(&printed.stderr);
    assert!(printed.status.success(), "{error}");
    let lists: Value = serde_json::from_slice(&printed.stdout).expect("JSON");
    let lists = lists.as_array().expect("a list").iter();
    let lists: Vec<_> = lists
        .map(|it| {
            let of = |field: &str| it[field].as_str().unwrap_or_default().to_owned();
            (of("device"), of("protocol"), it["port"].clone())
        })
        .collect();
    let expected = [
        (ROOM_UNIT, "modbus-tcp", 5022),
        (UNIT, "bacnet-ip", 47808),
        (ROOM_UNIT, "bacnet-ip", 47808),
    ];
    let expected = expected
        .map(|(device, protocol, port)| (device.to_owned(), protocol.to_owned(), json!(port)));
    assert_eq!(lists, expected);
}

/// A BACnet client that stays registered with a router.
struct Bacnet {
    runtime: Runtime,
    client: BACnetClient<BipTransport>,
}

impl Bacnet {
    fn connect(address: Ipv4Addr, port: u16) -> Self {
        let runtime = Runtime::new().expect("a runtime");
        // From where the system sends to that address.
        let from = if address.is_loopback() { HERE } else { address };
        let client = runtime.block_on(async {
            let client = BACnetClient::bip_builder()
                .interface(from)
                .port(0)
                .broadcast_address(from)
                .mode(BipMode::Foreign(ForeignDeviceConfig {
                    bbmd: (address, port).into(),
                    ttl: 60,
                    renewal_interval: None,
                }))
                .apdu_timeout_ms(2_000)
                .apdu_retries(0);
            client.build().await.expect("a client")
        });
        let bacnet = Self { runtime, client };
        wait_for("the router lets it in", || {
            let registration = bacnet.client.foreign_registration();
            registration.expect("a client").registered
        });
        // It must have found the device before it can ask it something.
        let range = DeviceInstanceRange::new(0, 4_194_302).expect("a range");
        let asked = bacnet.client.who_is(Broadcast::Global, Some(range));
        bacnet.runtime.block_on(asked).expect("a question");
        wait_for("the room unit is found", || {
            let found = bacnet.client.resolve_device(ROOM_UNIT_NUMBER);
            bacnet.runtime.block_on(found).is_ok()
        });
        bacnet
    }

    /// As the room unit tells it. `None` when nobody answers.
    fn room_temperature(&self) -> Option<PropertyValue> {
        self.runtime.block_on(async {
            let station = self.client.resolve_device(ROOM_UNIT_NUMBER).await.ok()?;
            let object = ObjectIdentifier::new(ObjectType::ANALOG_INPUT, 1).expect("an object");
            let property = PropertyIdentifier::PRESENT_VALUE;
            let read = self.client.read_property(&station, object, property, None);
            let answer = read.await.ok()?;
            let (value, _) = decode_application_value(&answer.property_value, 0).expect("a value");
            Some(value)
        })
    }
}
