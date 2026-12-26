//! A small Modbus device that is made here, from the bytes up, so that a mistake in
//! the library or in the core cannot hide.

#![allow(dead_code, reason = "no test needs all of it")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::{Error, HandshakeError, Message, WebSocket, client};

pub const INTERVAL: Duration = Duration::from_secs(10);
pub const TRIES: u32 = 3;

/// What a device was asked for, except by [`TestDevice::set`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asked {
    Input { first: u16, count: u16 },
    Holding { first: u16, count: u16 },
    Write { address: u16, register: u16 },
}

#[derive(Clone, Copy, PartialEq)]
pub enum Behaviour {
    Answers,
    /// It takes requests and never answers.
    Hangs,
    /// It closes the connection at every request.
    Closes,
    /// It answers one request on each connection, and closes the next time.
    ClosesWhenIdle,
    /// It does what it is asked to, but the answer to a write is lost.
    LosesAnswersToWrites,
    /// A write is lost before it is done.
    LosesWrites,
    /// It has no time to write.
    Busy,
}

pub struct State {
    behaviour: Behaviour,
    input: BTreeMap<u16, u16>,
    holding: BTreeMap<u16, u16>,
    /// Holding registers that accept a write and keep their value, as in Hand.
    pub stuck: BTreeSet<u16>,
    /// The largest value that can be written.
    pub largest: u16,
    pub connections: usize,
    /// Where the last connection came from.
    pub client: Option<SocketAddr>,
    asked: Vec<Asked>,
    /// The unit number of each request.
    pub units: Vec<u8>,
    /// Those that a gateway gets no answer from.
    pub dead_units: BTreeSet<u8>,
}

/// A Modbus TCP server on a port of its own.
pub struct TestDevice {
    pub address: SocketAddr,
    state: Arc<Mutex<State>>,
}

impl TestDevice {
    pub fn start(input: &[(u16, u16)], holding: &[(u16, u16)]) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let address = listener.local_addr().expect("an address");
        let state = Arc::new(Mutex::new(State {
            behaviour: Behaviour::Answers,
            input: input.iter().copied().collect(),
            holding: holding.iter().copied().collect(),
            stuck: BTreeSet::new(),
            largest: u16::MAX,
            connections: 0,
            client: None,
            asked: Vec::new(),
            units: Vec::new(),
            dead_units: BTreeSet::new(),
        }));
        let shared = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = Arc::clone(&shared);
                {
                    let mut state = state.lock().expect("the state");
                    state.connections += 1;
                    state.client = stream.peer_addr().ok();
                }
                // An error means that the client is gone.
                thread::spawn(move || drop(serve(stream, &state)));
            }
        });
        Self { address, state }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the state")
    }

    pub fn behave(&self, behaviour: Behaviour) {
        self.state().behaviour = behaviour;
    }

    /// Changes a holding register as another client would.
    pub fn set(&self, address: u16, register: u16) {
        self.state().holding.insert(address, register);
    }

    /// Changes what an input register measures.
    pub fn set_input(&self, address: u16, register: u16) {
        self.state().input.insert(address, register);
    }

    pub fn holding(&self, address: u16) -> u16 {
        self.state().holding[&address]
    }

    /// What it was asked since the last time.
    pub fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut self.state().asked)
    }

    /// What was written since the last time, as address and register.
    pub fn writes(&self) -> Vec<(u16, u16)> {
        let asked = self.asked().into_iter();
        let writes = asked.filter_map(|it| match it {
            Asked::Write { address, register } => Some((address, register)),
            _ => None,
        });
        writes.collect()
    }
}

/// The exception of a gateway when the device does not answer.
const GATEWAY_TARGET_DEVICE: u8 = 11;

fn serve(mut stream: TcpStream, state: &Mutex<State>) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let mut answered = 0;
    loop {
        // Transaction, protocol, length and unit, then function and two numbers.
        let mut request = [0; 12];
        stream.read_exact(&mut request)?;
        let number = |at: usize| u16::from_be_bytes([request[at], request[at + 1]]);
        let (function, first, second) = (request[7], number(8), number(10));

        let answer = {
            let mut state = state.lock().expect("the state");
            match state.behaviour {
                Behaviour::Hangs => continue,
                Behaviour::Closes => return Ok(()),
                Behaviour::ClosesWhenIdle if answered > 0 => return Ok(()),
                _ => {}
            }
            state.units.push(request[6]);
            if state.dead_units.contains(&request[6]) {
                Err(GATEWAY_TARGET_DEVICE)
            } else {
                match state.answer(function, first, second) {
                    Some(answer) => answer,
                    None => continue,
                }
            }
        };
        let answer = answer.unwrap_or_else(|exception| vec![function | 0x80, exception]);
        let mut message = request[..4].to_vec();
        let length = u16::try_from(1 + answer.len()).expect("a short answer");
        message.extend(length.to_be_bytes());
        message.push(request[6]);
        message.extend(answer);
        stream.write_all(&message)?;
        answered += 1;
    }
}

impl State {
    /// `None` when there is no answer. An error is the number of an exception.
    fn answer(&mut self, function: u8, first: u16, second: u16) -> Option<Result<Vec<u8>, u8>> {
        const ILLEGAL_ADDRESS: u8 = 2;
        const ILLEGAL_VALUE: u8 = 3;
        const BUSY: u8 = 6;

        let read = |table: &BTreeMap<u16, u16>| {
            let addresses = (0..second).map(|i| first + i);
            let registers: Option<Vec<_>> = addresses.map(|it| table.get(&it).copied()).collect();
            let bytes: Vec<_> = registers
                .ok_or(ILLEGAL_ADDRESS)?
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect();
            let count = u8::try_from(bytes.len()).map_err(|_| ILLEGAL_VALUE)?;
            Ok([vec![function, count], bytes].concat())
        };
        match function {
            3 => {
                let answer = read(&self.holding);
                let count = second;
                self.asked.push(Asked::Holding { first, count });
                Some(answer)
            }
            4 => {
                let answer = read(&self.input);
                let count = second;
                self.asked.push(Asked::Input { first, count });
                Some(answer)
            }
            6 => {
                self.asked.push(Asked::Write {
                    address: first,
                    register: second,
                });
                match self.behaviour {
                    Behaviour::LosesWrites => return None,
                    Behaviour::Busy => return Some(Err(BUSY)),
                    _ => {}
                }
                if second > self.largest {
                    return Some(Err(ILLEGAL_VALUE));
                }
                if !self.stuck.contains(&first) {
                    self.holding.insert(first, second);
                }
                if self.behaviour == Behaviour::LosesAnswersToWrites {
                    return None;
                }
                let bytes = [first.to_be_bytes(), second.to_be_bytes()].concat();
                Some(Ok([vec![function], bytes].concat()))
            }
            _ => panic!("the BMS should not use function {function}"),
        }
    }
}

pub fn number(id: &str, table: &str, address: u16, scale: f64, unit: &str) -> Json {
    let access = if table == "input" {
        "read"
    } else {
        "read-write"
    };
    json!({
        "point": id, "access": access, "table": table, "register": 30001,
        "address": address, "data_type": "int16", "kind": "number", "scale": scale,
        "unit": unit, "min": -50.0, "max": 100.0,
    })
}

pub fn switch(id: &str, table: &str, address: u16) -> Json {
    let mut point = number(id, table, address, 1.0, "");
    point["kind"] = json!("switch");
    point["unit"] = Json::Null;
    point["min"] = json!(0.0);
    point["max"] = json!(1.0);
    point
}

/// Writes a file to a project folder.
pub fn write(folder: &Path, file: &str, content: &Json) {
    fs::write(folder.join(file), content.to_string()).expect("a file");
}

/// The content of `alarms.json`.
pub fn alarms(limits: &[Json], devices: &[Json]) -> Json {
    json!({ "format_version": 1, "limits": limits, "devices": devices })
}

pub const KEY: &str = "a-key-for-tests-with-40-characters-in-it";
pub const SUBPROTOCOL: &str = "building-simulator-bms";

/// Longer than anything takes, also on a busy computer.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// An app that is connected to the local API of the BMS.
pub struct Client {
    socket: WebSocket<TcpStream>,
    requests: u32,
    /// All that it was told in states, put together.
    pub state: Json,
}

impl Client {
    pub fn connect(port: u16) -> Self {
        let offers = format!("{SUBPROTOCOL}, {KEY}");
        Self::connect_with(port, &[("Sec-WebSocket-Protocol", &offers)])
            .unwrap_or_else(|status| panic!("refused with {status}"))
    }

    /// Fails with the status when the server refuses.
    pub fn connect_with(port: u16, headers: &[(&'static str, &str)]) -> Result<Self, StatusCode> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("a connection");
        stream.set_read_timeout(Some(PATIENCE)).expect("a time");
        let address = format!("ws://127.0.0.1:{port}");
        let mut request = address.into_client_request().expect("a request");
        for (name, value) in headers {
            let value = value.parse().expect("a header");
            request.headers_mut().insert(*name, value);
        }
        match client(request, stream) {
            Ok((socket, _)) => Ok(Self {
                socket,
                requests: 0,
                state: json!({ "devices": {}, "points": {}, "requests": [] }),
            }),
            Err(HandshakeError::Failure(Error::Http(response))) => Err(response.status()),
            Err(error) => panic!("no answer to the handshake: {error}"),
        }
    }

    /// The next message. A state is also added to [`Self::state`].
    pub fn next(&mut self) -> Json {
        let message = self.socket.read().expect("a message");
        let message = message.into_text().expect("text");
        let message: Json = serde_json::from_str(&message).expect("JSON");
        if message["type"] == "state" {
            for (field, new) in message.as_object().expect("fields") {
                match (&mut self.state[field], new) {
                    (Json::Object(old), Json::Object(new)) if field != "control" => {
                        old.extend(new.clone());
                    }
                    (Json::Array(old), Json::Array(new)) if field == "requests" => {
                        old.extend(new.iter().cloned());
                    }
                    (old, new) => *old = new.clone(),
                }
            }
        }
        message
    }

    /// Reads on until `is_it` holds for all that is known.
    pub fn wait_until(&mut self, what: &str, is_it: impl Fn(&Json) -> bool) {
        let begun = Instant::now();
        while !is_it(&self.state) {
            let state = &self.state;
            assert!(begun.elapsed() < PATIENCE, "never {what}: {state}");
            self.next();
        }
    }

    /// The alarm with this id, or `null`.
    pub fn alarm(state: &Json, id: &str) -> Json {
        let alarms = state["alarms"].as_array();
        let mut alarms = alarms.into_iter().flatten();
        alarms
            .find(|it| it["id"] == id)
            .cloned()
            .unwrap_or(Json::Null)
    }

    pub fn send(&mut self, text: String) {
        self.socket.send(Message::text(text)).expect("a connection");
    }

    /// Sends a command, and returns the answer, or why it was refused.
    pub fn command(&mut self, command: &Json) -> Result<Json, String> {
        self.requests += 1;
        let id = self.requests;
        self.send(json!({ "id": id, "command": command }).to_string());
        loop {
            let answer = self.next();
            if answer["type"] == "state" || answer["type"] == "project" {
                continue;
            }
            assert_eq!(answer["id"], id, "{answer}");
            return match answer["reason"].as_str() {
                None => Ok(answer),
                Some(reason) => Err(reason.to_owned()),
            };
        }
    }

    /// Waits until the server ends the connection, and returns why it did.
    pub fn end(&mut self) -> Option<String> {
        loop {
            match self.socket.read() {
                Ok(Message::Close(frame)) => return frame.map(|it| it.reason.to_string()),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
}

/// `bsim-bms run --api`, which ends when it is dropped.
pub struct Program {
    pub child: Child,
    pub port: u16,
}

impl Program {
    pub fn start(folder: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bsim-bms"))
            .arg("run")
            .arg(folder)
            .arg("--api")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("bsim-bms should start");
        let stdin = child.stdin.as_mut().expect("standard input");
        writeln!(stdin, "{KEY}").expect("the key should be taken");
        let stdout = child.stdout.take().expect("standard output");
        let mut lines = BufReader::new(stdout).lines().map_while(Result::ok);
        let port = lines.next().expect("a line").parse().expect("a port");
        // It must always be able to print.
        thread::spawn(move || lines.for_each(drop));
        Self { child, port }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A project folder with these devices, which goes when it is dropped.
pub fn project(timeout_s: f64, devices: &[(&str, SocketAddr, Vec<Json>)]) -> TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let write = |file: &str, content: Json| {
        let path = folder.path().join(file);
        fs::write(path, content.to_string()).expect("a file");
    };
    let poll = json!({
        "interval_s": INTERVAL.as_secs(), "timeout_s": timeout_s, "tries": TRIES,
    });
    write(
        "project.json",
        json!({ "format_version": 1, "name": "Test", "poll": poll }),
    );
    fs::create_dir(folder.path().join("devices")).expect("a folder");
    for (id, address, points) in devices {
        let list = json!({
            "device": id, "name": format!("Device {id}"), "protocol": "modbus-tcp",
            "host": address.ip(), "port": address.port(), "points": points,
        });
        write(&format!("devices/{id}.json"), list);
    }
    folder
}
