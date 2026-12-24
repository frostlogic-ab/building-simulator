//! Who decides when several programs write to the same point: the 16 priorities of BACnet, and
//! above them the protection of the equipment.

#[path = "common/bacnet.rs"]
mod served;

use std::thread;
use std::time::Duration;

use bacnet_types::enums::{ErrorCode, PropertyIdentifier as P};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bsim_core::clock::{Mode, Speed};
use bsim_core::model::commands::Edit;
use bsim_core::model::values::Value;
use bsim_core::points::{Change, Decider, PointId, Priority, Sender, What, Written};
use bsim_core::protocols::Place;
use bsim_core::simulation::Command;
use served::*;
use tokio_modbus::client::sync::{Reader, Writer, tcp};

const RELEASE: PropertyValue = PropertyValue::Null;

fn real(value: f32) -> PropertyValue {
    PropertyValue::Real(value)
}

fn priority(number: u8) -> Priority {
    Priority::new(number).expect("a priority")
}

/// The setpoint for the supply air, which starts at 24 °C.
fn setpoint() -> PointId {
    point(UNIT, "supply-air-setpoint")
}

/// A client with the setpoint, which knows where that is.
struct Setpoint {
    client: Client,
    device: u32,
    object: ObjectIdentifier,
}

impl Setpoint {
    fn new(served: &Served) -> Self {
        let client = served.client();
        client.search();
        let list = served.list(UNIT, "bacnet-ip");
        Self {
            client,
            device: number(list),
            object: object_of(list, "supply-air-setpoint"),
        }
    }

    fn command(&self, priority: u8, value: &PropertyValue) {
        let outcome = self
            .client
            .command(self.device, self.object, priority, value);
        outcome.unwrap_or_else(|error| panic!("{priority}: {error}"));
    }

    fn read(&self, property: P) -> PropertyValue {
        let read = self.client.read(self.device, self.object, property);
        read.unwrap_or_else(|error| panic!("{property}: {error}"))
    }

    /// The whole priority array.
    fn array(&self) -> Vec<PropertyValue> {
        let station = self.client.station(self.device);
        let read = self
            .client
            .bacnet
            .read_property(&station, self.object, P::PRIORITY_ARRAY, None);
        let read = self.client.runtime.block_on(read).expect("an array");
        values(&read.property_value)
    }
}

#[test]
fn the_stronger_of_two_clients_wins_until_it_lets_go() {
    let served = Served::paused();
    let (strong, weak) = (Setpoint::new(&served), Setpoint::new(&served));
    assert_eq!(weak.read(P::PRESENT_VALUE), real(24.0));
    assert_eq!(weak.read(P::CURRENT_COMMAND_PRIORITY), PropertyValue::Null);

    strong.command(8, &real(18.0));
    weak.command(16, &real(26.0));
    for client in [&strong, &weak] {
        assert_eq!(client.read(P::PRESENT_VALUE), real(18.0));
        let in_force = client.read(P::CURRENT_COMMAND_PRIORITY);
        assert_eq!(in_force, PropertyValue::Unsigned(8));
    }
    let mut expected = vec![PropertyValue::Null; 16];
    expected[7] = real(18.0);
    expected[15] = real(26.0);
    assert_eq!(weak.array(), expected);

    // Everyone in the program knows who it was.
    let commands = served.look(|points| points.commands(&setpoint()).cloned());
    let commands = commands.expect("it can be written");
    let written: Vec<_> = commands.written().collect();
    let by = |who: &Setpoint, value| Written {
        value: Value::Number(value),
        who: who.client.address(),
    };
    let expected = [
        (priority(8), by(&strong, 18.0)),
        (priority(16), by(&weak, 26.0)),
    ];
    assert_eq!(written, expected);

    strong.command(8, &RELEASE);
    assert_eq!(strong.read(P::PRESENT_VALUE), real(26.0));
    let in_force = strong.read(P::CURRENT_COMMAND_PRIORITY);
    assert_eq!(in_force, PropertyValue::Unsigned(16));

    // Without anyone, the default is in force.
    weak.command(16, &RELEASE);
    assert_eq!(weak.read(P::PRESENT_VALUE), real(24.0));
    assert_eq!(weak.read(P::RELINQUISH_DEFAULT), real(24.0));
    assert_eq!(weak.read(P::CURRENT_COMMAND_PRIORITY), PropertyValue::Null);
    assert_eq!(weak.array(), vec![PropertyValue::Null; 16]);
}

#[test]
fn the_activity_list_says_with_which_priority() {
    let served = Served::paused();
    let client = Setpoint::new(&served);
    let before = served.activity().len();
    client.command(8, &real(18.0));
    client.command(16, &real(26.0));
    client.command(8, &RELEASE);
    // There is nothing left to release, which is no mistake and no change.
    client.command(8, &RELEASE);

    let new = served.activity().split_off(before);
    let listed: Vec<_> = new
        .iter()
        .map(|it| {
            assert_eq!(it.who, client.client.address());
            let What::Point {
                change, old, new, ..
            } = &it.what
            else {
                panic!("{it:?}");
            };
            (it.priority.map(Priority::get), *change, *old, *new)
        })
        .collect();
    let number = Value::Number;
    let expected = [
        (Some(8), Change::Write, number(24.0), number(18.0)),
        // The lowest is that of everyone who cannot choose.
        (None, Change::Write, number(24.0), number(26.0)),
        (Some(8), Change::Release, number(18.0), number(26.0)),
    ];
    assert_eq!(listed, expected);
}

#[test]
fn modbus_and_a_write_without_a_priority_have_the_lowest() {
    let served = Served::paused();
    let client = Setpoint::new(&served);
    let list = served.list(UNIT, "modbus-tcp");
    let mut points = list.points.iter();
    let register = points.find(|it| it.point.as_str() == "supply-air-setpoint");
    let Some(Place::Register { address, .. }) = register.map(|it| &it.place) else {
        panic!("the setpoint has a register");
    };
    let mut modbus = tcp::connect((list.host, list.port).into()).expect("a connection");
    let mut write = |value| {
        let written = modbus.write_single_register(*address, value);
        written.expect("an answer").expect("it is written");
        let read = modbus.read_holding_registers(*address, 1);
        read.expect("an answer").expect("a register")[0]
    };

    assert_eq!(write(200), 200);
    assert_eq!(client.array()[15], real(20.0));
    // The last one without a priority wins.
    let written = client
        .client
        .write(client.device, client.object, P::PRESENT_VALUE, &real(21.0));
    written.expect("it is written");
    assert_eq!(client.array()[15], real(21.0));

    client.command(8, &real(18.0));
    assert_eq!(write(220), 180, "a register shows what is in force");
    client.command(8, &RELEASE);
    assert_eq!(client.read(P::PRESENT_VALUE), real(22.0));
}

#[test]
fn a_change_in_the_app_wins_over_the_lowest_priority_only() {
    let served = Served::paused();
    let client = Setpoint::new(&served);
    let write = |value| {
        served.change(Command::Write {
            who: Sender::You,
            point: setpoint(),
            value: Value::Number(value),
        });
    };
    client.command(16, &real(26.0));
    write(20.0);
    assert_eq!(client.read(P::PRESENT_VALUE), real(20.0));
    client.command(8, &real(18.0));
    write(21.0);
    assert_eq!(client.read(P::PRESENT_VALUE), real(18.0));

    // Undo gives back what was there with the lowest priority, and leaves the others.
    served.change(Command::Undo);
    served.change(Command::Undo);
    assert_eq!(client.read(P::PRESENT_VALUE), real(18.0));
    client.command(8, &RELEASE);
    assert_eq!(client.read(P::PRESENT_VALUE), real(26.0));
}

/// The setpoint of a room is a setting of the building, which is its default value.
#[test]
fn a_changed_setting_is_the_new_default() {
    let served = Served::paused();
    let client = served.client();
    client.search();
    let list = served.list(ROOM_UNIT, "bacnet-ip");
    let (device, object) = (number(list), object_of(list, "setpoint"));
    let read = |property| client.read(device, object, property).expect("a value");
    let command = |priority, value| {
        let outcome = client.command(device, object, priority, &value);
        outcome.expect("it is written");
    };
    command(16, real(19.0));
    command(8, real(18.0));
    served.change(Command::Edit(Edit::ChangeSetting {
        equipment: ROOM_UNIT.to_owned().try_into().expect("an id"),
        setting: "setpoint".to_owned().try_into().expect("an id"),
        value: Value::Number(23.0),
    }));
    assert_eq!(read(P::RELINQUISH_DEFAULT), real(23.0));
    assert_eq!(read(P::PRESENT_VALUE), real(18.0));
    command(8, RELEASE);
    assert_eq!(read(P::PRESENT_VALUE), real(23.0));

    served.change(Command::Undo);
    assert_eq!(read(P::RELINQUISH_DEFAULT), real(21.0));
    assert_eq!(read(P::PRESENT_VALUE), real(19.0));
}

#[test]
fn a_write_that_makes_no_sense_is_refused() {
    let served = Served::paused();
    let client = Setpoint::new(&served);
    let list = served.list(UNIT, "bacnet-ip");
    let refused = |object, priority, value: &PropertyValue| {
        let outcome = client
            .client
            .command(client.device, object, priority, value);
        error_code(outcome)
    };
    let before = served.activity().len();
    let sensor = object_of(list, "supply-air");
    for value in [&real(20.0), &RELEASE] {
        assert_eq!(refused(sensor, 8, value), ErrorCode::WRITE_ACCESS_DENIED);
        // The standard keeps this one for shortest running times.
        let code = refused(client.object, 6, value);
        assert_eq!(code, ErrorCode::WRITE_ACCESS_DENIED);
    }
    let code = refused(client.object, 8, &real(99.0));
    assert_eq!(code, ErrorCode::VALUE_OUT_OF_RANGE);
    assert_eq!(served.activity().len(), before);
}

#[test]
fn frost_protection_stops_the_unit_whatever_the_priority() {
    let fast = Mode::Fast(Speed::new(600.0).expect("a speed"));
    let served = Served::after(20 * MINUTE, fast, &all_on_bacnet());
    let client = served.client();
    client.search();
    let list = served.list(UNIT, "bacnet-ip");
    let run_at_full_speed = || {
        for (name, value) in [
            ("auto", PropertyValue::Enumerated(1)),
            ("fan-speed-setpoint", real(100.0)),
        ] {
            let outcome = client.command(number(list), object_of(list, name), 1, &value);
            outcome.expect("it is written");
        }
    };
    let values = |name: &str| {
        let id = point(UNIT, name);
        served.look(move |points| points.values(&id).expect("a point"))
    };
    let wait_until = |what: &str, is_so: &dyn Fn() -> bool| {
        let end = real_time() + PATIENCE;
        while !is_so() {
            assert!(real_time() < end, "never: {what}");
            thread::sleep(Duration::from_millis(20));
        }
    };
    let measured = |name: &str| match values(name).measured {
        Some(Value::Number(it)) => it,
        other => panic!("{name} is {other:?}"),
    };

    run_at_full_speed();
    wait_until("the fan turns", &|| measured("supply-fan") > 99.0);
    // Cold air reaches a coil without warm water.
    served.change(Command::ChangePhysically {
        point: point("shut-off-valve-1", "open"),
        value: Value::Switch(false),
    });
    served.change(Command::SetHand {
        point: point(UNIT, "wheel"),
        value: Value::Number(0.0),
    });
    let is_tripped = || values("frost-alarm").measured == Some(Value::Switch(true));
    wait_until("the protection trips", &is_tripped);

    run_at_full_speed();
    wait_until("the fans stand still", &|| {
        measured("supply-fan") < 1.0 && measured("extract-fan") < 1.0
    });
    for fan in ["supply-fan", "extract-fan"] {
        let values = values(fan);
        assert_eq!(values.decider, Some(Decider::Protection), "{fan}");
        assert_eq!(values.commanded, Some(Value::Number(0.0)), "{fan}");
    }
    // The write is still there. It just does not decide.
    let object = object_of(list, "fan-speed-setpoint");
    let in_force = client.read(number(list), object, P::CURRENT_COMMAND_PRIORITY);
    assert_eq!(in_force.ok(), Some(PropertyValue::Unsigned(1)));
}

#[test]
fn an_acknowledge_is_taken_back_at_every_priority() {
    let served = Served::after(20 * MINUTE, Mode::Live, &all_on_bacnet());
    let client = served.client();
    client.search();
    let list = served.list(UNIT, "bacnet-ip");
    let object = object_of(list, "alarm-acknowledge");
    let on = PropertyValue::Enumerated(1);
    let outcome = client.command(number(list), object, 3, &on);
    outcome.expect("it is written");
    let end = real_time() + PATIENCE;
    let id = point(UNIT, "alarm-acknowledge");
    loop {
        let commands = served.look({
            let id = id.clone();
            move |points| points.commands(&id).cloned()
        });
        let commands = commands.expect("it can be written");
        if commands.in_force() == Value::Switch(false) {
            assert_eq!(commands.written().count(), 0);
            return;
        }
        assert!(real_time() < end, "nobody took it back");
        thread::sleep(Duration::from_millis(20));
    }
}
