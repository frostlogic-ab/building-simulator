//! A small Modbus device that is made here, from the bytes up, so that a mistake in
//! the library or in the core cannot hide.

#![allow(dead_code, reason = "no test needs all of it")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{Value as Json, json};
use tempfile::TempDir;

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
    asked: Vec<Asked>,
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
            asked: Vec::new(),
        }));
        let shared = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = Arc::clone(&shared);
                state.lock().expect("the state").connections += 1;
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
            match state.answer(function, first, second) {
                Some(answer) => answer,
                None => continue,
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
