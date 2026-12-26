//! The chiller with its cold water tank and its dry cooler, and a cooling load of the tests.
//!
//! ```text
//!   dry-cooler-1 ══ brine ══ chiller-1 ══ buffer-tank-1 ══ load-1 ══ warm-water-1
//!        │                       │              │
//!     group 10                group 3        group 3        of main-board-1
//! ```

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, steps_in};
use bsim_core::equipment::{library, load};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, file};
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(path: &Path) -> Json {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    serde_json::from_str(&text).expect("JSON")
}

fn quantity(value: f64, unit: &str) -> Json {
    json!({ "value": value, "unit": unit })
}

fn unit(id: &str, equipment_type: &str) -> Json {
    json!({
        "id": id,
        "name": id,
        "type": equipment_type,
        "position": { "x_m": 1, "y_m": 1, "z_m": 1 },
    })
}

/// A piece of equipment of a built-in type with its defaults.
fn usual(id: &str, equipment_type: &str) -> Json {
    let file = format!("equipment/{equipment_type}/equipment.json");
    let defaults = read_json(&repository().join(file))["defaults"].take();
    let mut unit = unit(id, equipment_type);
    for values in ["sizes", "settings"] {
        if defaults[values].is_object() {
            unit[values] = defaults[values].clone();
        }
    }
    unit
}

/// The main switchboard of the office, with 16 A in its groups 3 and 10.
fn main_board() -> Json {
    let office = read_json(&repository().join("templates/office/equipment.json"));
    let mut equipment = office["equipment"].as_array().expect("a list").iter();
    let board = equipment.find(|it| it["id"] == "main-board-1");
    let mut board = board.expect("a switchboard").clone();
    board.as_object_mut().expect("an object").remove("room");
    board
}

fn connection(id: &str, medium: &str, from: &str, to: &str, sizes: Json) -> Json {
    let end = |it: &str| {
        let (id, port) = it.split_once('/').expect("an end");
        json!({ "id": id, "port": port })
    };
    json!({ "id": id, "medium": medium, "from": end(from), "to": end(to), "sizes": sizes })
}

fn building() -> Building {
    let mut library = library();
    let fixture = repository().join("core/tests/fixtures/cooling-load");
    let (id, load_type) = load(&fixture).unwrap_or_else(|wrong| panic!("{wrong:#?}"));
    library.insert(id, load_type);

    let mut warm = unit("warm-water-1", "heat-source");
    warm["settings"] = json!({
        "supply-temperature": quantity(40.0, "°C"),
        "pressure": quantity(20.0, "kPa"),
    });
    let equipment = [
        main_board(),
        usual("chiller-1", "chiller"),
        usual("buffer-tank-1", "buffer-tank"),
        usual("dry-cooler-1", "dry-cooler"),
        unit("load-1", "cooling-load"),
        warm,
    ];
    let pipe = |id: &str, from: &str, to: &str, length: f64| {
        let sizes = json!({ "length": quantity(length, "m"), "diameter": quantity(50.0, "mm") });
        connection(id, "water", from, to, sizes)
    };
    let duct = |id: &str, from: &str, to: &str| {
        let sizes = json!({ "length": quantity(0.3, "m"), "diameter": quantity(1400.0, "mm") });
        connection(id, "air", from, to, sizes)
    };
    let cable = |id: &str, from: &str, to: &str| {
        let sizes = json!({
            "length": quantity(20.0, "m"),
            "cross-section": quantity(2.5, "mm²"),
        });
        connection(id, "electricity", from, to, sizes)
    };
    let connections = [
        duct("cooler-in", "outdoor/air", "dry-cooler-1/outdoor-air"),
        duct("cooler-out", "dry-cooler-1/exhaust-air", "outdoor/air"),
        pipe("brine-1", "chiller-1/brine-out", "dry-cooler-1/brine-in", 25.0),
        pipe("brine-2", "dry-cooler-1/brine-out", "chiller-1/brine-back", 25.0),
        pipe("tank-1", "chiller-1/cold-water-out", "buffer-tank-1/from-chiller", 3.0),
        pipe("tank-2", "buffer-tank-1/to-chiller", "chiller-1/cold-water-back", 3.0),
        pipe("load-1", "buffer-tank-1/cold-water-supply", "load-1/cold-in", 10.0),
        pipe("load-2", "load-1/cold-out", "buffer-tank-1/cold-water-return", 10.0),
        pipe("warm-1", "warm-water-1/supply", "load-1/warm-in", 2.0),
        pipe("warm-2", "load-1/warm-out", "warm-water-1/return", 2.0),
        cable("board", "electricity-supply-1/out", "main-board-1/supply"),
        cable("chiller", "main-board-1/group-3", "chiller-1/power"),
        cable("tank", "main-board-1/group-3", "buffer-tank-1/power"),
        cable("cooler", "main-board-1/group-10", "dry-cooler-1/power"),
    ];

    let from = repository().join("buildings/one-room");
    let folder = TempDir::new().expect("a temporary folder");
    for file in ["building.json", "constructions.json", "rooms.json"] {
        fs::copy(from.join(file), folder.path().join(file)).expect("a copy");
    }
    for (list, new) in [
        ("equipment", equipment.to_vec()),
        ("connections", connections.to_vec()),
    ] {
        let name = format!("{list}.json");
        let mut json = read_json(&from.join(&name));
        json[list].as_array_mut().expect("a list").extend(new);
        fs::write(folder.path().join(name), json.to_string()).expect("a file");
    }
    file::load(folder.path(), &library).unwrap_or_else(|wrong| panic!("{wrong:#?}"))
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// The plant at `outdoors`, in °C, with a load in % of 26 kW.
    fn new(outdoors: f64, load: f64) -> Self {
        let clock = Simulation::start(building());
        clock.control().set_mode(Mode::Batch);
        let run = Self { clock };
        run.set_outdoors(outdoors);
        run.set_load(load);
        run
    }

    fn send(&self, command: Command) {
        let answer = Box::new(|outcome: Result<(), _>| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
    }

    fn set_outdoors(&self, temperature: f64) {
        self.send(Command::ChangePhysically {
            point: point("outdoor/temperature"),
            value: Value::Number(temperature),
        });
    }

    fn switch(&self, breaker: &str, on: bool) {
        self.send(Command::ChangePhysically {
            point: point(breaker),
            value: Value::Switch(on),
        });
    }

    fn write(&self, to: &str, value: Value) {
        self.send(Command::Write {
            who: Sender::You,
            point: point(to),
            value,
        });
    }

    fn set_load(&self, percent: f64) {
        self.write("load-1/load", Value::Number(percent));
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    /// The true value.
    fn is(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.true_value) {
            Some(Value::Number(number)) => number,
            other => panic!("{id} is {other:?}"),
        }
    }

    fn reports(&self, id: &str) -> bool {
        let values = self.clock.simulated().points().values(&point(id));
        match values.and_then(|it| it.measured) {
            Some(Value::Switch(is_on)) => is_on,
            other => panic!("{id} is {other:?}"),
        }
    }

    fn show(&self) {
        let at = self.clock.control().status().now.step() / 2;
        println!(
            "{at:6} s: supply {:5.2} out {:5.2} back {:5.2} top {:5.2} n {:5.1} v {:4.1} sh {:5.2} pe {:5.2} pc {:5.2} P {:4.2} brine {:5.1}/{:5.1} fan {:5.1} hot {:5.1} flow {:4.2} liq {:4.1}",
            self.is("load-1/supply"),
            self.is("chiller-1/cold-water-out"),
            self.is("chiller-1/cold-water-back"),
            self.is("buffer-tank-1/top"),
            self.is("chiller-1/compressor"),
            self.is("chiller-1/expansion-valve"),
            self.is("chiller-1/suction-gas") - self.is("chiller-1/evaporating"),
            self.is("chiller-1/evaporating-pressure"),
            self.is("chiller-1/condensing-pressure"),
            self.is("chiller-1/power"),
            self.is("dry-cooler-1/brine-in"),
            self.is("dry-cooler-1/brine-out"),
            self.is("dry-cooler-1/fans"),
            self.is("chiller-1/hot-gas"),
            self.is("load-1/flow"),
            self.is("chiller-1/liquid"),
        );
    }
}

#[test]
fn explore() {
    let var = |name: &str, or: f64| {
        std::env::var(name).map_or(or, |it| it.parse().expect("a number"))
    };
    let mut run = Run::new(var("OUT", 25.0), var("LOAD", 100.0));
    let loads = std::env::var("LOADS").unwrap_or_default();
    let mut loads = loads.split_whitespace();
    for i in 0..var("N", 60.0) as u32 {
        if i % 60 == 0 {
            if let Some(load) = loads.next() {
                run.set_load(load.parse().unwrap());
            }
        }
        run.show();
        run.run(Duration::from_secs_f64(var("DT", 60.0)));
    }
}
