//! The cold room and the freezer room of the office template: goods, frost, defrost, and the
//! water that comes in through the doors.
//!
//! The runs of a week and more are `#[ignore]`d. To run all of them:
//!
//! ```text
//! cargo test -p bsim-core --release --test cold_rooms -- --include-ignored --nocapture
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use bsim_core::clock::{Clock, Mode, STEP, steps_in};
use bsim_core::equipment::{RoomState, library};
use bsim_core::model::moment::SavedMoment;
use bsim_core::model::room::Goods;
use bsim_core::model::template::{Chosen, Template};
use bsim_core::model::values::Value;
use bsim_core::model::{Building, Id, file};
use bsim_core::physics::balance::{Balance, TOLERANCE};
use bsim_core::points::{PointId, Sender};
use bsim_core::simulation::{Command, Request, Simulation};
use serde_json::{Value as Json, json};
use tempfile::TempDir;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const PLANT: &str = "refrigeration-plant-1";

/// A room with its evaporator.
#[derive(Clone, Copy)]
struct ColdRoom {
    room: &'static str,
    evaporator: &'static str,
    /// Where its evaporator stops, in °C. It starts at `BAND` more.
    setpoint: f64,
    /// How often its evaporator is defrosted, in h.
    interval: u64,
}

const COLD: ColdRoom = ColdRoom {
    room: "cold-room",
    evaporator: "evaporator-1",
    setpoint: 2.0,
    interval: 12,
};
const FREEZER: ColdRoom = ColdRoom {
    room: "freezer-room",
    evaporator: "evaporator-2",
    setpoint: -21.0,
    interval: 8,
};

/// Of the thermostat in an evaporator, in K.
const BAND: f64 = 1.5;

/// How far the air may be from there, in K: the sensor is 0.1 K off and half a minute late,
/// and a door may be open.
const NEAR: f64 = 1.0;

fn templates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates")
}

fn id(text: &str) -> Id {
    text.to_owned().try_into().expect("a valid id")
}

fn point(id: &str) -> PointId {
    id.parse().expect("a point")
}

/// The office at work, without its BMS.
struct Run {
    clock: Clock<Simulation>,
}

impl Run {
    /// From the saved moment of this season. The rooms have been cold for a week then.
    fn in_season(season: &str) -> Self {
        Self::changed(season, |_| ())
    }

    /// The same with a change of its `rooms.json`.
    fn changed(season: &str, change: impl FnOnce(&mut Json)) -> Self {
        let folder = TempDir::new().expect("a temporary folder");
        let template = Template::load(&templates().join("office"));
        let template = template.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let options = BTreeMap::from([(id("season"), Chosen::Text(season.to_owned()))]);
        let copied = template.copy(&folder.path().join("office"), &options, &library());
        let copied = copied.unwrap_or_else(|wrong| panic!("{wrong}"));
        let rooms = copied.folder.join("rooms.json");
        let text = fs::read_to_string(&rooms).expect("the rooms");
        let mut json = serde_json::from_str(&text).expect("JSON");
        change(&mut json);
        fs::write(&rooms, json.to_string()).expect("a file");
        let building = file::load(&copied.folder, &library());
        let building = building.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        let moment = SavedMoment::load(&copied.moment.expect("each season has one"));
        let moment = moment.unwrap_or_else(|wrong| panic!("{wrong:#?}"));
        Self::from(building, &moment)
    }

    fn from(building: Building, moment: &SavedMoment) -> Self {
        let clock = Simulation::start_from(building, moment).expect("its own moment");
        clock.control().set_mode(Mode::Batch);
        assert_eq!(clock.simulated().differences().map(|it| it.len()), Some(0));
        Self { clock }
    }

    fn run(&mut self, time: Duration) {
        let now = self.clock.control().status().now.step();
        self.clock.run_until(now + steps_in(time));
    }

    #[track_caller]
    fn write(&mut self, point_id: &str, value: Value) {
        let command = Command::Write {
            who: Sender::You,
            point: point(point_id),
            value,
        };
        let answer = Box::new(|outcome| assert_eq!(outcome, Ok(())));
        self.clock.control().send(Request::Change(command, answer));
        self.run(STEP);
    }

    fn building(&self) -> &Building {
        self.clock.simulated().building()
    }

    fn room(&self, id: &str) -> RoomState<'_> {
        let mut rooms = self.clock.simulated().rooms();
        rooms.find(|it| it.id.as_str() == id).expect("a room")
    }

    /// Of the air, in °C.
    fn air(&self, room: ColdRoom) -> f64 {
        self.room(room.room).temperature
    }

    /// In °C.
    fn goods(&self, room: ColdRoom) -> f64 {
        self.room(room.room).goods.expect("it has goods")
    }

    fn limits(&self, room: ColdRoom) -> Goods {
        let mut rooms = self.building().rooms().iter();
        let room = rooms.find(|it| it.id.as_str() == room.room);
        room.and_then(|it| it.goods.clone()).expect("it has goods")
    }

    /// The frost on its evaporator, what has run off that so far, and how open it is: in kg,
    /// in kg and as a share.
    fn coil(&self, room: ColdRoom) -> (f64, f64, f64) {
        let mut coils = self.clock.simulated().coils();
        let coil = coils.find(|it| it.id.equipment.as_str() == room.evaporator);
        let coil = coil.expect("its evaporator");
        (coil.frost, coil.drained, coil.open)
    }

    fn is_on(&self, id: &str) -> bool {
        match self.value(id) {
            Value::Switch(is_on) => is_on,
            Value::Number(_) => panic!("{id} is a number"),
        }
    }

    fn number(&self, id: &str) -> f64 {
        match self.value(id) {
            Value::Number(number) => number,
            Value::Switch(_) => panic!("{id} is a switch"),
        }
    }

    /// The true value, or what is reported.
    fn value(&self, id: &str) -> Value {
        let values = self.clock.simulated().points().values(&point(id));
        let values = values.unwrap_or_else(|| panic!("there is no point {id}"));
        let value = values.true_value.or(values.measured).or(values.commanded);
        value.expect("a value")
    }

    fn is_defrosting(&self, room: ColdRoom) -> bool {
        self.is_on(&format!("{}/defrosting", room.evaporator))
    }
}

/// How warm a room and its goods got in a run.
#[derive(Clone, Copy, Debug)]
struct Seen {
    coldest: f64,
    warmest: f64,
    /// Also in and after a defrost.
    warmest_in_defrost: f64,
    goods: f64,
    goods_in_defrost: f64,
    defrosts: u64,
    /// The most frost that a defrost left, in kg.
    left: f64,
    /// The most frost, in kg.
    most: f64,
    was_defrosting: bool,
    /// The minutes since the last defrost ended.
    since: u32,
}

impl Seen {
    const NOTHING: Self = Self {
        coldest: f64::INFINITY,
        warmest: f64::NEG_INFINITY,
        warmest_in_defrost: f64::NEG_INFINITY,
        goods: f64::NEG_INFINITY,
        goods_in_defrost: f64::NEG_INFINITY,
        defrosts: 0,
        left: 0.0,
        most: 0.0,
        was_defrosting: false,
        since: u32::MAX,
    };

    /// A defrost has warmed the room, and the plant needs this long to cool it again.
    const RECOVERY: u32 = 30;

    /// Looks once in a minute.
    fn look(&mut self, run: &Run, room: ColdRoom) {
        let (air, goods) = (run.air(room), run.goods(room));
        let (frost, _, _) = run.coil(room);
        self.most = self.most.max(frost);
        let is_defrosting = run.is_defrosting(room);
        if is_defrosting && !self.was_defrosting {
            self.defrosts += 1;
        }
        if !is_defrosting && self.was_defrosting {
            self.left = self.left.max(frost);
            self.since = 0;
        }
        self.was_defrosting = is_defrosting;
        if is_defrosting || self.since < Self::RECOVERY {
            self.warmest_in_defrost = self.warmest_in_defrost.max(air);
            self.goods_in_defrost = self.goods_in_defrost.max(goods);
        } else {
            self.coldest = self.coldest.min(air);
            self.warmest = self.warmest.max(air);
            self.goods = self.goods.max(goods);
        }
        self.since = self.since.saturating_add(1);
    }
}

/// Criterion: the rooms hold their setpoints for a week, and the goods stay within their
/// limits also during defrost.
fn hold_for_a_week(season: &str) {
    let mut run = Run::in_season(season);
    let rooms = [COLD, FREEZER];
    let mut seen = [Seen::NOTHING; 2];
    let days = 7;
    for _ in 0..days * 24 * 60 {
        run.run(MINUTE);
        for (room, seen) in rooms.iter().zip(&mut seen) {
            seen.look(&run, *room);
        }
    }
    for (room, seen) in rooms.into_iter().zip(seen) {
        println!("{season}, {}: {seen:.2?}", room.room);
        assert!(seen.coldest > room.setpoint - NEAR, "{seen:?}");
        assert!(seen.warmest < room.setpoint + BAND + NEAR, "{seen:?}");
        let limits = run.limits(room);
        assert!(seen.goods <= limits.at_most_c, "{seen:?}");
        let in_defrost = limits.at_most_in_defrost_c.unwrap_or(limits.at_most_c);
        assert!(seen.goods_in_defrost <= in_defrost, "{seen:?}");
        // The week can begin right before or right after one.
        let expected = days * 24 / room.interval;
        assert!(seen.defrosts.abs_diff(expected) <= 1, "{seen:?}");
        // Each of them melts the frost, but for a few grams that the next one takes. In winter
        // the cold room gets only about 60 g of it between two defrosts.
        assert!(seen.most > 0.02, "{seen:?}");
        assert!(seen.left < 0.1 * seen.most, "{seen:?}");
    }
    for alarm in ["high", "low"] {
        for part in ["chilled", "frozen"] {
            let alarm = format!("{PLANT}/{part}-{alarm}-pressure-alarm");
            assert!(!run.is_on(&alarm), "{alarm}");
        }
    }
}

#[test]
#[ignore = "it takes minutes: a week of the whole office"]
fn the_rooms_and_their_goods_stay_cold_for_a_week_in_winter() {
    hold_for_a_week("winter");
}

#[test]
#[ignore = "it takes minutes: a week of the whole office"]
fn the_rooms_and_their_goods_stay_cold_for_a_week_in_summer() {
    hold_for_a_week("summer");
}

/// Where the water in both rooms is, in kg.
struct Water {
    frost: f64,
    drained: f64,
    /// In the air and on the surfaces of the rooms.
    in_rooms: f64,
}

impl Water {
    fn of(run: &Run) -> Self {
        let rooms = [COLD, FREEZER];
        let coils = rooms.map(|it| run.coil(it));
        Self {
            frost: coils.iter().map(|it| it.0).sum(),
            drained: coils.iter().map(|it| it.1).sum(),
            in_rooms: rooms.map(|it| run.room(it.room).water).iter().sum(),
        }
    }

    /// What came through the door from the kitchen in the last step, less what went out there,
    /// in kg. Nothing else brings any water.
    fn through_the_door(run: &Run) -> f64 {
        let doors = run.clock.simulated().doors();
        let from_outside = doors.filter(|it| it.rooms[1].as_str() == "kitchen");
        from_outside.map(|it| it.water).sum::<f64>() * STEP.as_secs_f64()
    }
}

/// How much water may be missing, as a share of what came in.
const WATER_TOLERANCE: f64 = 0.001;

/// The same when the little is left out that is still in the air and on the floor of the rooms.
const TOLERANCE_WITH_AIR: f64 = 0.02;

/// Criterion: water in equals water in frost plus water drained away, within 2%, and within
/// 0.1% together with what is in the air. Also the heat adds up, with that of the frost, the
/// goods and the doors.
///
/// From midnight to 16:30 on a day in summer. The door is opened from 07:00 to 15:00, and there
/// are defrosts at 08:00, 12:00 and 16:00.
#[test]
fn all_water_that_comes_in_becomes_frost_or_runs_off() {
    let mut run = Run::in_season("summer");
    let before = Water::of(&run);
    let mut balance = Balance::default();
    balance.record(run.clock.simulated());
    let mut came_in = 0.0;
    for _ in 0..steps_in(16 * HOUR + 30 * MINUTE) {
        run.run(STEP);
        came_in += Water::through_the_door(&run);
        balance.record(run.clock.simulated());
    }
    let after = Water::of(&run);
    let frost = after.frost - before.frost;
    let drained = after.drained - before.drained;
    let in_rooms = after.in_rooms - before.in_rooms;
    println!(
        "{came_in:.3} kg came in: {drained:.3} kg ran off, {frost:.3} kg more frost, and \
         {in_rooms:.3} kg more in the air and on the floor"
    );
    assert!(came_in > 0.5, "{came_in} kg");
    let missing = came_in - frost - drained - in_rooms;
    assert!(missing.abs() < WATER_TOLERANCE * came_in, "{missing} kg");
    assert!((came_in - frost - drained).abs() < TOLERANCE_WITH_AIR * came_in);
    if let Err(wrong) = balance.check(TOLERANCE) {
        panic!("the heat does not add up: {wrong:#?}");
    }
}

/// Criterion: with the plant off, the air warms within minutes and the goods over hours.
///
/// In summer, from midnight. The fans go on, and nobody opens a door before 07:00.
#[test]
#[ignore = "it takes a minute: a day of the whole office"]
fn without_the_plant_the_air_warms_in_minutes_and_the_goods_in_hours() {
    /// K.
    const WARMER: f64 = 2.0;

    let mut run = Run::in_season("summer");
    let rooms = [COLD, FREEZER];
    // The air goes up and down with the thermostat, so count from the end of a cooling.
    while !(run.number("evaporator-1/room-air") < COLD.setpoint + 0.3
        && run.number("evaporator-2/room-air") < FREEZER.setpoint + 0.8)
    {
        run.run(MINUTE / 4);
    }
    run.write(&format!("{PLANT}/on"), Value::Switch(false));
    let before = rooms.map(|it| (run.air(it), run.goods(it)));
    let mut air = [None; 2];
    let mut goods = [None; 2];
    for minute in 1..=36 * 60_u32 {
        run.run(MINUTE);
        for (index, room) in rooms.into_iter().enumerate() {
            if run.air(room) > before[index].0 + WARMER {
                air[index].get_or_insert(minute);
            }
            if run.goods(room) > before[index].1 + WARMER {
                goods[index].get_or_insert(minute);
            }
        }
        if goods.iter().all(Option::is_some) {
            break;
        }
    }
    for (index, room) in rooms.into_iter().enumerate() {
        let air = air[index].expect("the air warms");
        let goods = goods[index].expect("the goods warm");
        println!(
            "{}: {WARMER} K warmer after {air} minutes for the air, and {:.1} hours for the goods",
            room.room,
            f64::from(goods) / 60.0
        );
        assert!((2..=45).contains(&air), "{air} minutes");
        assert!((3 * 60..=36 * 60).contains(&goods), "{goods} minutes");
        assert!(goods > 10 * air);
    }
}

/// A summer in which the kitchen opens the door of the freezer room every five minutes. The
/// frost then grows in a week as it does in a month otherwise.
fn in_a_busy_kitchen() -> Run {
    Run::changed("summer", |json| {
        let rooms = json["rooms"].as_array_mut().expect("a list");
        for (id, openings) in [(COLD.room, 12), (FREEZER.room, 12)] {
            let room = rooms.iter_mut().find(|it| it["id"] == id);
            let door = &mut room.expect("the room")["sides"]["west"]["doors"][0];
            assert!(door["openings_per_h"].is_number());
            door["openings_per_h"] = json!(openings);
        }
    })
}

/// Runs a day, and gives the warmest air in the freezer room in its last four hours, when
/// nobody has opened a door for a long time.
fn warmest_in_the_evening(run: &mut Run) -> f64 {
    run.run(20 * HOUR);
    let minutes = (0..4 * 60).map(|_| {
        run.run(MINUTE);
        run.air(FREEZER)
    });
    minutes.fold(f64::NEG_INFINITY, f64::max)
}

/// Criterion: without defrost, the frost grows until the room can no longer hold its
/// temperature. With defrost, the same room holds it.
#[test]
#[ignore = "it takes minutes: a week or two of the whole office"]
fn without_defrost_the_frost_grows_until_the_room_gets_warm() {
    /// Longer than it takes.
    const DAYS: u32 = 21;
    /// °C. The room is lost when it is warmer in the evening.
    const LOST: f64 = FREEZER.setpoint + BAND + 3.0;

    let with_defrost = thread::spawn(|| {
        let mut run = in_a_busy_kitchen();
        let evenings = (0..10).map(|_| warmest_in_the_evening(&mut run));
        evenings.fold(f64::NEG_INFINITY, f64::max)
    });

    let mut run = in_a_busy_kitchen();
    for room in [COLD, FREEZER] {
        let interval = format!("{}/defrost-interval", room.evaporator);
        run.write(&interval, Value::Number(0.0));
    }
    let mut before = run.coil(FREEZER).0;
    let lost = (1..=DAYS).find(|day| {
        let warmest = warmest_in_the_evening(&mut run);
        let (frost, _, open) = run.coil(FREEZER);
        println!(
            "day {day}: {frost:.1} kg of frost, {:.0}% open, {warmest:.1} °C at most from 20:00",
            open * 100.0
        );
        let is_lost = warmest > LOST;
        assert!(is_lost || frost > before, "day {day}: the frost must grow");
        before = frost;
        is_lost
    });
    let lost = lost.expect("the room gets warm");
    assert!((3..=10).contains(&lost), "after {lost} days");
    assert!(run.goods(FREEZER) > run.limits(FREEZER).at_most_c - 2.0);

    // One defrost, and it is cold again.
    run.write("evaporator-2/start-defrost", Value::Switch(true));
    run.run(12 * HOUR);
    let frost = run.coil(FREEZER).0;
    assert!(frost < 0.2 * before, "{frost} kg");
    let air = run.air(FREEZER);
    assert!(air < FREEZER.setpoint + BAND + NEAR, "{air} °C");

    let warmest = with_defrost.join().expect("the other run");
    println!("with defrost: {warmest:.1} °C at most in ten evenings");
    // One of its defrosts is at midnight, so none is in these hours.
    assert!(warmest < FREEZER.setpoint + BAND + NEAR, "{warmest} °C");
}

/// Someone asks for a defrost over the network. The fan and the valve stop, the heater melts
/// the frost, the water runs off, and the fan waits until the coil is cold again.
#[test]
fn a_defrost_melts_the_frost_and_blows_no_warm_air_into_the_room() {
    let mut run = Run::in_season("summer");
    // Right before it defrosts by itself, after an hour with an open door now and then.
    run.run(7 * HOUR + 50 * MINUTE);
    let (frost, drained, _) = run.coil(FREEZER);
    assert!(frost > 0.05, "{frost} kg");
    let goods = run.goods(FREEZER);
    run.write("evaporator-2/start-defrost", Value::Switch(true));
    run.run(MINUTE);
    assert!(run.is_defrosting(FREEZER));
    assert!(!run.is_on("evaporator-2/start-defrost"), "it is set back");
    assert_eq!(run.number("evaporator-2/defrost-heater"), 100.0);
    assert_eq!(run.number("evaporator-2/fan"), 0.0);
    assert_eq!(run.number("evaporator-2/expansion-valve"), 0.0);

    let mut minutes = 0;
    while run.is_defrosting(FREEZER) {
        run.run(MINUTE);
        minutes += 1;
        assert!(minutes < 45, "it must end");
    }
    let (left, now_drained, _) = run.coil(FREEZER);
    println!("{minutes} minutes for {frost:.3} kg");
    assert!(left < 0.01 * frost, "{left} kg are left");
    assert!((now_drained - drained) > 0.9 * frost);
    assert_eq!(run.number("evaporator-2/defrost-heater"), 0.0);
    // The coil is still warm.
    assert!(run.is_on("evaporator-2/cooling"));
    assert_eq!(run.number("evaporator-2/fan"), 0.0);
    while run.number("evaporator-2/fan") == 0.0 {
        run.run(STEP);
        assert!(minutes < 60);
    }
    assert!(run.number("evaporator-2/coil") < run.air(FREEZER));
    assert!(run.goods(FREEZER) < goods + 0.2, "the goods hardly feel it");
}

/// What is saved has the frost, the goods and the timers of the defrost, so a run goes on as
/// if it had never stopped.
#[test]
fn frost_and_goods_go_on_from_a_saved_moment() {
    let mut run = Run::in_season("winter");
    run.run(HOUR);
    let now = run.clock.control().status().now;
    let moment = run.clock.simulated().save_moment(now);
    let mut again = Run::from(run.building().clone(), &moment);
    // It takes hours to the next defrost, so this one is asked for.
    for it in [&mut run, &mut again] {
        it.write("evaporator-2/start-defrost", Value::Switch(true));
        it.run(20 * MINUTE);
    }
    for room in [COLD, FREEZER] {
        assert_eq!(run.coil(room), again.coil(room));
        assert_eq!(run.goods(room), again.goods(room));
        assert_eq!(run.air(room), again.air(room));
        assert_eq!(run.room(room.room).water, again.room(room.room).water);
    }
}

/// Goods and frost must work in any building and with any refrigerant.
#[test]
fn goods_and_frost_name_no_building_and_no_refrigerant() {
    let sources = [
        ("goods.rs", include_str!("../src/physics/goods.rs")),
        ("frost.rs", include_str!("../src/physics/frost.rs")),
    ];
    let mut names: Vec<_> = [
        "refrigerant",
        "propane",
        "carbon dioxide",
        "ammonia",
        "r290",
        "r744",
        "co2",
        "co₂",
        "supermarket",
        "restaurant",
        "kitchen",
    ]
    .map(str::to_owned)
    .into();
    let folders = std::fs::read_dir(templates()).expect("the templates");
    let folders = folders.map(|it| it.expect("an entry").path());
    let folders = folders.filter(|it| it.is_dir());
    names.extend(folders.map(|it| {
        it.file_name()
            .expect("a name")
            .to_string_lossy()
            .to_string()
    }));
    assert!(names.contains(&"office".to_owned()));
    for (file, source) in sources {
        let source = source.to_lowercase();
        for name in &names {
            assert!(!source.contains(name.as_str()), "{file} names {name}");
        }
    }
}
