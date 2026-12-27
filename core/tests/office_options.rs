//! What people can choose for a copy of the office template, `templates/office`. Each option
//! changes what it says in the building that runs, and leaves every room within the limits of
//! `normal_temperatures` in `template.json`. `template.rs` tests how options are read, and which
//! fields of the files they change.
//!
//! The runs are short and without the BMS, so that the tests are quick. `templates/office/README.md`
//! has the same choices for a working week with it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::library;
use bsim_core::model::file;
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::template::Template;
use bsim_core::model::values::Value;
use bsim_core::points::PointId;
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// The rooms where people work, which the opening hours and the number of people are about.
const OFFICES: [&str; 7] = [
    "reception",
    "open-office-2",
    "meeting-room",
    "quiet-room",
    "open-office-3",
    "boardroom",
    "project-studio",
];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn json_in(folder: &Path, name: &str) -> Json {
    let text = fs::read_to_string(folder.join(name)).expect("a file");
    serde_json::from_str(&text).expect("JSON")
}

/// A copy of the template at work, from the Monday midnight of its saved moment.
struct Copy {
    folder: TempDir,
    clock: Clock<Simulation>,
    /// The lowest and the highest normal temperature of each room, in °C.
    limits: BTreeMap<String, (f64, f64)>,
}

impl Copy {
    fn with(options: &Json) -> Self {
        let template = Template::load(&repository().join("templates/office"));
        let template = template.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let folder = TempDir::new().expect("a temporary folder");
        let to = folder.path().join("office");
        let chosen = serde_json::from_value(options.clone()).expect("options");
        let copied = template.copy(&to, &chosen, &library());
        let copied = copied.unwrap_or_else(|wrong| panic!("{wrong}"));
        let building = file::load(&to, &library());
        let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let moment = SavedMoment::load(&copied.moment.expect("a moment")).expect("a moment");
        let clock = Simulation::start_from(building, &moment).expect("a moment of its own");
        clock.control().set_mode(Mode::Batch);

        let season = options["season"].as_str().unwrap_or("winter");
        let normal = json_in(template.folder(), "template.json");
        let normal = normal["normal_temperatures"].as_array().expect("a list");
        let mut of_season = normal
            .iter()
            .filter(|it| it["moment"] == format!("moments/{season}.json"));
        let rooms = of_season.next().expect("limits")["rooms"].clone();
        let limits = rooms.as_object().expect("rooms").iter().map(|(id, it)| {
            let of = |field: &str| it[field].as_f64().expect("a number");
            (id.clone(), (of("min_c"), of("max_c")))
        });
        Self {
            folder,
            clock,
            limits: limits.collect(),
        }
    }

    fn json(&self, name: &str) -> Json {
        json_in(&self.folder.path().join("office"), name)
    }

    /// From the start of its files, where the rooms and all walls are equally warm. The walls of
    /// the moment have the heat of the usual insulation, and it takes days until they show another.
    fn cold_start(mut self) -> Self {
        let building = file::load(&self.folder.path().join("office"), &library());
        self.clock = Simulation::start(building.expect("it was read before"));
        self.clock.control().set_mode(Mode::Batch);
        self
    }

    /// Goes on, and checks the rooms every ten minutes.
    fn run(&mut self, time: Duration) {
        let ten_minutes = 10 * MINUTE;
        for _ in 0..time.as_secs() / ten_minutes.as_secs() {
            let now = self.clock.control().status().now.step();
            self.clock.run_until(now + steps_in(ten_minutes));
            for room in self.clock.simulated().rooms() {
                let (min, max) = self.limits[room.id.as_str()];
                let is_normal = (min..=max).contains(&room.temperature);
                let now = self.clock.control().status().now.date_time();
                assert!(is_normal, "{}: {} °C at {now}", room.id, room.temperature);
            }
        }
    }

    /// Changes the weather by hand.
    fn make_it(&mut self, celsius: f64) {
        let id: PointId = "outdoor/temperature".parse().expect("a point");
        let command = Command::ChangePhysically {
            point: id,
            value: Value::Number(celsius),
        };
        let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(STEP));
    }

    /// What is true at a point, or what is measured there.
    #[track_caller]
    fn is(&self, id: &str) -> f64 {
        let values = self.clock.simulated().points();
        let values = values.values(&id.parse().expect("a point"));
        match values.and_then(|it| it.true_value.or(it.measured)) {
            Some(Value::Number(number)) => number,
            other => panic!("{id} is {other:?}"),
        }
    }

    /// Everyone in the offices.
    fn people(&self) -> f64 {
        let rooms = self.clock.simulated().rooms();
        let offices = rooms.filter(|it| OFFICES.contains(&it.id.as_str()));
        offices.map(|it| it.people).sum()
    }
}

/// Does the same with a copy for each of the choices, all at the same time.
fn with_each<T: Send, const N: usize>(
    choices: [Json; N],
    work: impl Fn(Copy) -> T + Sync,
) -> [T; N] {
    let work = &work;
    thread::scope(|scope| {
        let runs = choices.map(|it| scope.spawn(move || work(Copy::with(&it))));
        runs.map(|it| it.join().unwrap_or_else(|_| panic!("a run failed")))
    })
}

#[test]
fn the_season_and_the_weather_decide_what_it_is_like_outdoors() {
    let choices = ["winter", "summer"].map(|it| json!({ "season": it, "name": it }));
    let [winter, summer] = with_each(choices, |mut copy| {
        copy.run(HOUR);
        let building = copy.json("building.json");
        assert_eq!(building["weather"]["year"], "stockholm-2019");
        (building, copy.is("outdoor/temperature"))
    });
    println!(
        "{:.1} °C in winter, and {:.1} °C in summer",
        winter.1, summer.1
    );
    assert_eq!(
        (&winter.0["name"], &summer.0["name"]),
        (&json!("winter"), &json!("summer"))
    );
    assert!(winter.1 < 5.0 && summer.1 > 10.0);
}

/// In the hours before people come, on the coldest night.
#[test]
fn less_insulation_takes_more_heat_and_better_insulation_less() {
    let choices = ["less", "normal", "better"].map(|it| json!({ "insulation": it }));
    let heat = with_each(choices, |copy| {
        let mut copy = copy.cold_start();
        copy.make_it(-13.3);
        copy.run(3 * HOUR);
        let before = copy.is("substation-1/energy");
        copy.run(4 * HOUR);
        // The meter counts MWh.
        1000.0 * (copy.is("substation-1/energy") - before)
    });
    println!("{heat:.1?} kWh in four hours at −13.3 °C");
    let [less, normal, better] = heat;
    assert!(less > 1.05 * normal, "{heat:?}");
    assert!(better < 0.95 * normal, "{heat:?}");
}

/// The usual hours begin at seven.
#[test]
fn people_and_light_come_when_the_building_opens() {
    let hours = |start: &str| json!({ "opening-hours": { "start": start, "end": "21:00" } });
    let [early, usual] = with_each([hours("05:00"), hours("07:00")], |mut copy| {
        // The BMS runs the ventilation at the same time.
        let monday = copy.json("bms/control.json")["schedule"]["monday"].clone();
        copy.run(5 * HOUR + 30 * MINUTE);
        (monday, copy.people(), copy.is("floor-board-3/power"))
    });
    println!("{:.1} and {:.1} people at half past five", early.1, usual.1);
    println!("{:.2} and {:.2} kW on floor 3", early.2, usual.2);
    assert_eq!(
        (&early.0["start"], &early.0["end"]),
        (&json!("05:00"), &json!("21:00"))
    );
    assert_eq!(usual.0["start"], "07:00");
    assert!(early.1 > 40.0, "{} people", early.1);
    assert_eq!(usual.1, 0.0);
    assert!(early.2 > 2.0 * usual.2, "{} and {} kW", early.2, usual.2);
}

/// On a winter morning.
#[test]
fn more_people_breathe_out_more_and_get_more_air() {
    let choices = [7, 150].map(|it| json!({ "people": it }));
    let [few, many] = with_each(choices, |mut copy| {
        copy.run(10 * HOUR);
        let co2 = copy.is("room-unit-11/co2");
        (copy.people(), copy.is("ahu-1/air-flow"), co2)
    });
    println!("people, l/s and ppm: {few:.0?} and {many:.0?}");
    assert!((few.0 - 7.0).abs() < 0.01 && (many.0 - 150.0).abs() < 0.01);
    assert!(many.1 > 1.3 * few.1, "{} and {} l/s", few.1, many.1);
    assert!(many.2 > few.2 + 200.0, "{} and {} ppm", few.2, many.2);
}
