//! The alarm list, with small Modbus devices that are made for it.

mod common;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, SystemTime};

use bsim_bms::alarms::{Alarm, Alarms, State};
use bsim_bms::config::{Priority, Project};
use bsim_bms::modbus_client::Poller;
use common::{Behaviour, INTERVAL, TRIES, TestDevice, alarms, number, project, switch, write};
use serde_json::{Value as Json, json};

const ROOM: u16 = 0;
const FROST: u16 = 1;
const ACKNOWLEDGE: u16 = 3;

/// A unit that measures 21.0 °C and has a frost alarm, and a BMS with a clock that
/// only moves when the test says so.
struct Building {
    unit: TestDevice,
    poller: Poller,
    alarms: Alarms,
    now: SystemTime,
}

fn frost() -> Json {
    json!({
        "id": "frost", "text": "Frost", "priority": "high",
        "point": "unit/frost-alarm", "acknowledge": "unit/acknowledge",
    })
}

fn limits(delay_s: u64) -> Json {
    json!({
        "id": "room", "text": "The room is not as it should be", "priority": "low",
        "point": "unit/room", "below": 18, "above": 25, "delay_s": delay_s,
    })
}

fn points() -> Vec<Json> {
    vec![
        number("room", "input", ROOM, 0.1, "°C"),
        switch("frost-alarm", "input", FROST),
        switch("acknowledge", "holding", ACKNOWLEDGE),
    ]
}

impl Building {
    fn new(limits: &[Json], devices: &[Json]) -> Self {
        let unit = TestDevice::start(&[(ROOM, 210), (FROST, 0)], &[(ACKNOWLEDGE, 0)]);
        let folder = project(0.7, &[("unit", unit.address, points())]);
        write(folder.path(), "alarms.json", &alarms(limits, devices));
        let project = Project::load(folder.path()).expect("a project");
        let now = SystemTime::UNIX_EPOCH;
        Self {
            unit,
            poller: Poller::new(&project, now),
            alarms: Alarms::new(&project),
            now,
        }
    }

    async fn poll(&mut self) {
        self.now = self.poller.next();
        self.poller.poll(self.now).await;
        self.alarms.update(self.poller.points(), self.now);
    }

    /// Polls until `time` has passed.
    async fn run(&mut self, time: Duration) {
        let end = self.now + time;
        while self.now < end {
            self.poll().await;
        }
    }

    fn acknowledge(&mut self, id: &str) -> Result<(), String> {
        self.alarms.acknowledge(id, self.poller.points_mut())
    }

    /// The id and state of each alarm in the list.
    fn list(&self) -> Vec<(String, State)> {
        let list = self.alarms.list().into_iter();
        list.map(|it| (it.id, it.state)).collect()
    }

    #[track_caller]
    fn assert_list(&self, expected: &[(&str, State)]) {
        let expected = expected.iter().map(|&(id, state)| (id.to_owned(), state));
        assert_eq!(self.list(), expected.collect::<Vec<_>>());
    }

    #[track_caller]
    fn only(&self) -> Alarm {
        let mut list = self.alarms.list();
        assert_eq!(list.len(), 1, "{list:?}");
        list.remove(0)
    }
}

// A device that says it itself.

#[tokio::test]
async fn an_alarm_of_a_device_is_in_the_list_after_the_next_reading() {
    let mut it = Building::new(&[], &[frost()]);
    it.poll().await;
    it.assert_list(&[]);

    it.unit.set_input(FROST, 1);
    it.poll().await;
    let since = it.now;
    let expected = Alarm {
        id: "frost".to_owned(),
        text: "Frost".to_owned(),
        priority: Priority::High,
        device: "unit".to_owned(),
        point: Some("unit/frost-alarm".to_owned().try_into().expect("a point")),
        state: State::Active,
        since,
        refusal: None,
    };
    assert_eq!(it.only(), expected);
    it.poll().await;
    assert_eq!(it.only(), expected, "it began when it was found");
}

#[tokio::test]
async fn an_alarm_leaves_the_list_when_it_is_over_and_seen_in_either_order() {
    let mut it = Building::new(&[], &[frost()]);
    // Over first.
    it.unit.set_input(FROST, 1);
    it.poll().await;
    it.unit.set_input(FROST, 0);
    it.poll().await;
    it.assert_list(&[("frost", State::BackToNormal)]);
    it.poll().await;
    it.assert_list(&[("frost", State::BackToNormal)]);
    assert_eq!(it.acknowledge("frost"), Ok(()));
    it.assert_list(&[]);

    // Seen first.
    it.unit.set_input(FROST, 1);
    it.poll().await;
    assert_eq!(it.acknowledge("frost"), Ok(()));
    it.assert_list(&[("frost", State::Acknowledged)]);
    it.poll().await;
    it.assert_list(&[("frost", State::Acknowledged)]);
    it.unit.set_input(FROST, 0);
    it.poll().await;
    it.assert_list(&[]);
}

#[tokio::test]
async fn a_cause_that_comes_back_is_a_new_alarm() {
    let mut it = Building::new(&[], &[frost()]);
    for _ in 0..2 {
        it.unit.set_input(FROST, 1);
        it.poll().await;
        assert_eq!(it.only().state, State::Active);
        assert_eq!(it.only().since, it.now);
        it.unit.set_input(FROST, 0);
        it.poll().await;
        assert_eq!(it.only().state, State::BackToNormal);
    }
}

/// A simulated building can go back, for example when someone leaves the film view.
#[tokio::test]
async fn alarms_from_a_time_that_does_not_count_any_more_are_forgotten() {
    let mut it = Building::new(&[limits(0)], &[frost()]);
    it.unit.set_input(FROST, 1);
    it.poll().await;
    it.poll().await;
    let (back, memory) = (it.now, it.alarms.memory());
    assert_eq!(it.acknowledge("frost"), Ok(()));
    it.unit.set_input(ROOM, 400);
    it.poll().await;
    assert_eq!(it.list().len(), 2);

    it.unit.set_input(ROOM, 210);
    it.alarms.go_back_to(Some(memory));
    assert!(it.only().since < back);
    it.assert_list(&[("frost", State::Active)]);
    it.poll().await;
    it.assert_list(&[("frost", State::Active)]);
}

#[tokio::test]
async fn an_acknowledge_is_written_to_the_device_each_time_and_only_once() {
    let mut it = Building::new(&[], &[frost()]);
    for _ in 0..2 {
        it.unit.set_input(FROST, 1);
        it.poll().await;
        assert_eq!(it.unit.writes(), []);
        assert_eq!(it.acknowledge("frost"), Ok(()));
        it.poll().await;
        assert_eq!(it.unit.writes(), [(ACKNOWLEDGE, 1)]);
        // The device takes it back and goes on.
        it.unit.set(ACKNOWLEDGE, 0);
        it.unit.set_input(FROST, 0);
        it.run(3 * INTERVAL).await;
        assert_eq!(it.unit.writes(), []);
        it.assert_list(&[]);
        // That it is off again is no difference.
        let switch = it.poller.points().point("unit", "acknowledge");
        assert_eq!(switch.expect("a point").difference(), None);
    }
}

#[tokio::test]
async fn an_alarm_whose_acknowledge_is_refused_is_active_again() {
    let mut it = Building::new(&[], &[frost()]);
    it.unit.set_input(FROST, 1);
    it.poll().await;
    it.unit.state().largest = 0;
    assert_eq!(it.acknowledge("frost"), Ok(()));
    assert_eq!(it.only().state, State::Acknowledged);
    it.poll().await;
    let alarm = it.only();
    assert_eq!(alarm.state, State::Active);
    assert!(alarm.refusal.is_some());

    it.unit.state().largest = 1;
    assert_eq!(it.acknowledge("frost"), Ok(()));
    it.poll().await;
    let alarm = it.only();
    assert_eq!((alarm.state, alarm.refusal), (State::Acknowledged, None));
}

#[tokio::test]
async fn only_an_alarm_in_the_list_can_be_acknowledged() {
    let mut it = Building::new(&[], &[frost()]);
    it.poll().await;
    for id in ["frost", "contact/unit", "other"] {
        let refused = it.acknowledge(id).expect_err("there is none");
        assert!(refused.contains(id), "{refused}");
    }
    it.poll().await;
    assert_eq!(it.unit.writes(), []);
}

// Limits.

#[tokio::test]
async fn a_number_out_of_its_limits_is_an_alarm_after_the_delay() {
    let delay = 3 * INTERVAL;
    let mut it = Building::new(&[limits(delay.as_secs())], &[]);
    for outside in [179, 251] {
        it.unit.set_input(ROOM, 210);
        it.poll().await;
        // The limits themselves are inside.
        for inside in [180, 250] {
            it.unit.set_input(ROOM, inside);
            it.run(2 * delay).await;
            it.assert_list(&[]);
        }

        it.unit.set_input(ROOM, outside);
        it.poll().await;
        it.run(delay - INTERVAL).await;
        it.assert_list(&[]);
        it.poll().await;
        it.assert_list(&[("room", State::Active)]);

        // Back for a moment does not count.
        it.unit.set_input(ROOM, 210);
        it.run(delay).await;
        it.unit.set_input(ROOM, outside);
        it.poll().await;
        it.assert_list(&[("room", State::Active)]);
        it.unit.set_input(ROOM, 210);
        it.poll().await;
        it.run(delay).await;
        it.assert_list(&[("room", State::BackToNormal)]);
        assert_eq!(it.acknowledge("room"), Ok(()));
        it.assert_list(&[]);
    }
    // There is nothing to tell the device.
    assert_eq!(it.unit.writes(), []);
}

#[tokio::test]
async fn without_a_delay_the_first_reading_counts() {
    let mut it = Building::new(&[limits(0)], &[]);
    it.unit.set_input(ROOM, 170);
    it.poll().await;
    it.assert_list(&[("room", State::Active)]);
}

// Lost contact.

#[tokio::test]
async fn a_silent_device_is_an_alarm_and_does_not_change_its_others() {
    let mut it = Building::new(&[limits(0)], &[frost()]);
    it.unit.set_input(FROST, 1);
    it.poll().await;
    it.assert_list(&[("frost", State::Active)]);

    it.unit.behave(Behaviour::Closes);
    for _ in 1..TRIES {
        it.poll().await;
        it.assert_list(&[("frost", State::Active)]);
    }
    it.poll().await;
    // Nobody knows if there is still frost.
    let both = [("frost", State::Active), ("contact/unit", State::Active)];
    it.assert_list(&both);
    let contact = it.alarms.list().remove(1);
    assert_eq!(contact.text, "No contact with Device unit");
    assert_eq!((contact.device.as_str(), contact.point), ("unit", None));

    it.unit.set_input(FROST, 0);
    it.unit.behave(Behaviour::Answers);
    it.poll().await;
    it.assert_list(&[
        ("frost", State::BackToNormal),
        ("contact/unit", State::BackToNormal),
    ]);
    assert_eq!(it.acknowledge("contact/unit"), Ok(()));
    it.assert_list(&[("frost", State::BackToNormal)]);
}

#[tokio::test]
async fn time_without_contact_does_not_count_for_a_limit() {
    let mut it = Building::new(&[limits(3 * INTERVAL.as_secs())], &[]);
    it.unit.set_input(ROOM, 170);
    it.poll().await;
    it.unit.behave(Behaviour::Closes);
    it.run(10 * INTERVAL).await;
    it.unit.behave(Behaviour::Answers);
    it.poll().await;
    it.run(2 * INTERVAL).await;
    it.assert_list(&[("contact/unit", State::BackToNormal)]);
    it.poll().await;
    assert_eq!(it.list().len(), 2);
}

// The settings.

#[test]
fn the_alarms_of_one_room_are_valid() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room/bms");
    let project = Project::load(&folder).expect("a project");
    let ids: Vec<_> = project.alarms.iter().map(|it| it.id.as_str()).collect();
    let expected = [
        "room-cold",
        "room-warm",
        "ahu-1-frost",
        "ahu-1-low-air-flow",
        "ahu-1-filter",
    ];
    assert_eq!(ids, expected);
}

#[test]
fn alarms_with_a_mistake_say_where_it_is() {
    let address = SocketAddr::from(([127, 0, 0, 1], 5021));
    let twice = alarms(&[], &[frost(), frost()]);
    let limits = |field: &str, value: Json| {
        let mut it = limits(0);
        it[field] = value;
        alarms(&[it], &[])
    };
    let frost = |field: &str, value: Json| {
        let mut it = frost();
        it[field] = value;
        alarms(&[], &[it])
    };
    let mut endless = limits("below", Json::Null);
    endless["limits"][0]["above"] = Json::Null;
    for (content, expected) in [
        (
            limits("point", json!("unit/x")),
            "limits: room: unit/x: there is no",
        ),
        (
            limits("point", json!("unit/frost-alarm")),
            "must be a number",
        ),
        (limits("below", json!(25)), "below must be less than above"),
        (limits("delay_s", json!(-1)), "delay_s: "),
        (endless, "it needs below, above or both"),
        (frost("point", json!("unit/room")), "must be a switch"),
        (
            frost("acknowledge", json!("unit/frost-alarm")),
            "can only be read",
        ),
        (frost("id", json!("contact/unit")), "no \"/\""),
        (frost("priority", json!("huge")), "devices[0].priority: "),
        (twice, "two alarms with this id"),
    ] {
        let folder = project(1.0, &[("unit", address, points())]);
        write(folder.path(), "alarms.json", &content);
        let problem = Project::load(folder.path()).expect_err(expected);
        assert!(problem.file.ends_with("alarms.json"), "{problem}");
        assert!(problem.text.contains(expected), "{problem}");
    }
}

// Compared with another point.

#[tokio::test]
async fn a_number_can_be_too_far_from_another_one() {
    const WATER: u16 = 0;
    const SETPOINT: u16 = 0;
    let device = TestDevice::start(&[(WATER, 420)], &[(SETPOINT, 450)]);
    let points = vec![
        number("water", "input", WATER, 0.1, "°C"),
        number("setpoint", "holding", SETPOINT, 0.1, "°C"),
    ];
    let folder = project(0.7, &[("substation", device.address, points)]);
    let cold = json!({
        "id": "cold", "text": "The water is too cold", "priority": "high",
        "point": "substation/water", "compared_to": "substation/setpoint",
        "below": -8, "delay_s": 0,
    });
    write(folder.path(), "alarms.json", &alarms(&[cold], &[]));
    let project = Project::load(folder.path()).expect("a project");
    let mut poller = Poller::new(&project, SystemTime::UNIX_EPOCH);
    let mut list = Alarms::new(&project);
    for (water, setpoint, is_alarm) in [
        (420, 450, false),
        (360, 450, true),
        // The same water is right on a milder day.
        (360, 380, false),
    ] {
        device.set_input(WATER, water);
        device.set(SETPOINT, setpoint);
        let now = poller.next();
        poller.poll(now).await;
        list.update(poller.points(), now);
        let is_active = list.list().iter().any(|it| it.state == State::Active);
        assert_eq!(is_active, is_alarm, "{water} for {setpoint}");
    }
}
