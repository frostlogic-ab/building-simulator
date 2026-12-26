//! Notices of changed values over BACnet: how long a client gets them, and how much a value must
//! change.

#[path = "common/bacnet.rs"]
mod served;

use std::num::NonZeroU32;
use std::thread;
use std::time::Duration;

use bacnet_client::client::CovPropertySubscription;
use bacnet_types::enums::{ErrorCode, PropertyIdentifier as P};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bsim_core::clock::Mode;
use bsim_core::model::values::Value;
use bsim_core::points::Sender;
use bsim_core::simulation::Command;
use served::*;

const SETPOINT: &str = "supply-air-setpoint";

fn real(value: f32) -> PropertyValue {
    PropertyValue::Real(value)
}

/// Changes a point as another program would.
fn change(served: &Served, name: &str, value: f64) {
    served.change(Command::Write {
        who: Sender::Bms,
        point: point(UNIT, name),
        value: Value::Number(value),
    });
}

/// A client that asks for notices about a point of the air handling unit.
struct Listener {
    client: Client,
    device: u32,
    object: ObjectIdentifier,
}

impl Listener {
    fn new(served: &Served, name: &str) -> Self {
        let client = served.client();
        client.search();
        let list = served.list(UNIT, "bacnet-ip");
        Self {
            client,
            device: number(list),
            object: object_of(list, name),
        }
    }

    /// Asks for notices for so many seconds. The same request again starts the time anew.
    fn subscribe(&self, is_confirmed: bool, seconds: u32) {
        let station = self.client.station(self.device);
        let bacnet = &self.client.bacnet;
        let asked = bacnet.subscribe_cov(&station, 7, self.object, is_confirmed, Some(seconds));
        let answer = self.client.runtime.block_on(asked);
        answer.expect("the device agrees");
    }

    fn set_increment(&self, increment: f32) {
        let value = real(increment);
        let written = self
            .client
            .write(self.device, self.object, P::COV_INCREMENT, &value);
        written.expect("it is written");
    }
}

#[test]
fn a_change_larger_than_the_limit_gives_one_notice_and_a_smaller_one_none() {
    let served = Served::paused();
    let listener = Listener::new(&served, SETPOINT);
    listener.set_increment(1.0);
    let mut notices = listener.client.notices();
    for is_confirmed in [false, true] {
        listener.subscribe(is_confirmed, 60);
        // The first one says how it is now.
        let first = notices.next().expect("a first notice");
        assert_eq!((first.process, first.object), (7, listener.object));
        assert!((1..=60).contains(&first.time_left), "{first:?}");
        assert_eq!(first.present_value(), &real(24.0));
        assert_eq!(notices.next(), None);

        change(&served, SETPOINT, 24.6);
        assert_eq!(notices.next(), None, "it changed by 0.6 only");
        // By 1.2 since the last notice, and not by 0.6.
        change(&served, SETPOINT, 25.2);
        let notice = notices.next().expect("a notice");
        assert_eq!(notice.present_value(), &real(25.2));
        assert_eq!(notices.next(), None, "there is one for each change");

        change(&served, SETPOINT, 24.0);
        let notice = notices.next().expect("a notice");
        assert_eq!(notice.present_value(), &real(24.0));
    }
}

#[test]
fn a_client_can_choose_a_limit_of_its_own() {
    let served = Served::paused();
    let listener = Listener::new(&served, SETPOINT);
    // Every change of a setpoint counts, unless someone says otherwise.
    let increment = listener
        .client
        .read(listener.device, listener.object, P::COV_INCREMENT);
    assert_eq!(increment.ok(), Some(real(0.0)));

    let mut notices = listener.client.notices();
    let station = listener.client.station(listener.device);
    let asked = listener.client.bacnet.subscribe_cov_property(
        &station,
        CovPropertySubscription {
            subscriber_process_identifier: 8,
            monitored_object_identifier: listener.object,
            monitored_property_identifier: P::PRESENT_VALUE,
            monitored_property_array_index: None,
            confirmed: false,
            lifetime: NonZeroU32::new(60).expect("a time"),
            cov_increment: Some(2.0),
        },
    );
    let answer = listener.client.runtime.block_on(asked);
    answer.expect("the device agrees");
    notices.next().expect("a first notice");
    change(&served, SETPOINT, 25.5);
    assert_eq!(notices.next(), None);
    change(&served, SETPOINT, 27.0);
    let notice = notices.next().expect("a notice");
    assert_eq!((notice.process, notice.present_value()), (8, &real(27.0)));
}

#[test]
fn notices_end_with_their_time_unless_they_are_renewed() {
    let served = Served::paused();
    let listener = Listener::new(&served, SETPOINT);
    let mut notices = listener.client.notices();
    listener.subscribe(false, 2);
    let asked = real_time();
    notices.next().expect("a first notice");

    // Renewed, it goes on when the first time is over.
    listener.subscribe(false, 60);
    let first = notices.next().expect("a first notice again");
    assert!(first.time_left > 2, "{first:?}");
    let over = Duration::from_millis(3500);
    thread::sleep(over.saturating_sub(asked.elapsed()));
    change(&served, SETPOINT, 25.0);
    let notice = notices.next().expect("a notice");
    assert_eq!(notice.present_value(), &real(25.0));
    assert_eq!(notices.next(), None, "it is one request and not two");

    // Not renewed, it ends.
    listener.subscribe(false, 1);
    notices.next().expect("a first notice");
    thread::sleep(Duration::from_millis(2500));
    change(&served, SETPOINT, 26.0);
    assert_eq!(notices.next(), None);
}

#[test]
fn a_measured_value_gives_notices_while_the_building_runs() {
    let served = Served::after(20 * MINUTE, Mode::Live, &all_on_bacnet());
    let listener = Listener::new(&served, "supply-fan");
    let mut notices = listener.client.notices();
    listener.subscribe(false, 60);
    let first = notices.next().expect("a first notice");
    let of = |value: &PropertyValue| match value {
        PropertyValue::Real(it) => *it,
        other => panic!("{other:?}"),
    };
    let mut last = of(first.present_value());
    assert!(last > 10.0, "the fan turns at {last} %");

    // It slows down, and says so for each hundredth of its range.
    change(&served, "fan-speed-setpoint", 0.0);
    let mut count = 0;
    let end = real_time() + PATIENCE;
    while count < 5 {
        assert!(real_time() < end, "only {count} notices");
        let Some(notice) = notices.next() else {
            continue;
        };
        let now = of(notice.present_value());
        assert!((now - last).abs() >= 1.0, "from {last} to {now}");
        (last, count) = (now, count + 1);
    }
}

/// The clock of the building waits for the answers to a BMS. This makes it wait for the notices
/// too, so that a BMS that only gets notices does the same in every run, at any speed.
#[test]
fn a_notice_of_a_change_is_there_before_the_answer_to_a_later_question() {
    let served = Served::paused();
    let listener = Listener::new(&served, SETPOINT);
    let mut notices = listener.client.notices();
    listener.subscribe(false, 60);
    notices.next().expect("a first notice");
    // Something that has not changed.
    let other = object_of(served.list(UNIT, "bacnet-ip"), "supply-air");
    for round in 0..50 {
        let value = 20.0 + f64::from(round % 2);
        change(&served, SETPOINT, value);
        let read = listener
            .client
            .read(listener.device, other, P::PRESENT_VALUE);
        read.expect("an answer");
        assert_eq!(notices.waiting(), 1, "in round {round}");
        let notice = notices.next().expect("a notice");
        assert_eq!(notice.present_value(), &real(value as f32));
    }
}

#[test]
fn a_status_that_is_overridden_gives_a_notice_too() {
    let served = Served::paused();
    let listener = Listener::new(&served, "heating-valve");
    let mut notices = listener.client.notices();
    listener.subscribe(false, 60);
    notices.next().expect("a first notice");
    served.change(Command::SetHand {
        point: point(UNIT, "heating-valve"),
        value: Value::Number(30.0),
    });
    let notice = notices.next().expect("a notice");
    let flags = notice.values.iter().find(|it| it.0 == P::STATUS_FLAGS);
    let Some((_, PropertyValue::BitString { data, .. })) = flags else {
        panic!("{notice:?}");
    };
    assert_eq!(data, &[0b0010_0000]);
}

#[test]
fn a_limit_below_zero_is_refused() {
    let served = Served::paused();
    let listener = Listener::new(&served, SETPOINT);
    let write = |value| {
        let written =
            listener
                .client
                .write(listener.device, listener.object, P::COV_INCREMENT, &value);
        error_code(written)
    };
    for value in [real(-1.0), real(f32::INFINITY)] {
        assert_eq!(write(value), ErrorCode::VALUE_OUT_OF_RANGE);
    }
    let code = write(PropertyValue::Unsigned(1));
    assert_eq!(code, ErrorCode::INVALID_DATA_TYPE);
}
