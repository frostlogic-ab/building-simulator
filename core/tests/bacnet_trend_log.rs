//! The trend logs of the devices over BACnet: they keep simulated time, and can be read by range.

#[path = "common/bacnet.rs"]
mod served;

use bacnet_encoding::constructed::decode_log_record;
use bacnet_services::read_range::RangeSpec;
use bacnet_types::constructed::{BACnetLogRecord, LogDatum};
use bacnet_types::enums::{ErrorCode, ObjectType, PropertyIdentifier as P};
use bacnet_types::primitives::{Date, ObjectIdentifier, PropertyValue, Time};
use bsim_core::clock::Mode;
use bsim_core::model::values::Value;
use bsim_core::points::{LOG_LENGTH, Sender};
use bsim_core::simulation::Command;
use served::*;

/// The run starts on Monday 12 January 2026, at midnight.
const MONDAY: Date = Date {
    year: 126,
    month: 1,
    day: 12,
    day_of_week: 1,
};

fn at(hour: u8, minute: u8) -> Time {
    Time {
        hour,
        minute,
        second: 0,
        hundredths: 0,
    }
}

/// The log of a point of the room unit: its number is the place of the point.
fn log_of(served: &Served, name: &str) -> (u32, ObjectIdentifier) {
    let list = served.list(ROOM_UNIT, "bacnet-ip");
    let mut points = list.points.iter();
    let place = points.position(|it| it.point.as_str() == name);
    let instance = place.expect(name) as u32 + 1;
    let log = ObjectIdentifier::new(ObjectType::TREND_LOG, instance);
    (number(list), log.expect("a trend log"))
}

/// The records in a range, and the number of the first one.
fn read(
    client: &Client,
    (device, log): (u32, ObjectIdentifier),
    range: RangeSpec,
) -> (Vec<BACnetLogRecord>, Option<u64>) {
    let station = client.station(device);
    let asked = client
        .bacnet
        .read_range(&station, log, P::LOG_BUFFER, None, Some(range));
    let answer = client.runtime.block_on(asked).expect("a range");
    let mut records = Vec::new();
    let mut read = 0;
    while read < answer.item_data.len() {
        let (record, next) = decode_log_record(&answer.item_data, read).expect("a record");
        records.push(record);
        read = next;
    }
    assert_eq!(records.len(), answer.item_count as usize);
    (records, answer.first_sequence_number)
}

fn after(time: Time, count: i32) -> RangeSpec {
    RangeSpec::ByTime {
        reference_time: (MONDAY, time),
        count,
    }
}

#[test]
fn a_log_is_read_by_simulated_time() {
    // All of this takes a moment in real time.
    let served = Served::after(60 * MINUTE, Mode::Paused, &all_on_bacnet());
    let client = served.client();
    client.search();
    let log = log_of(&served, "room-temperature");

    let (records, first) = read(&client, log, after(at(0, 19), 5));
    let times: Vec<_> = records.iter().map(|it| (it.date, it.time)).collect();
    let expected: Vec<_> = (20..25).map(|minute| (MONDAY, at(0, minute))).collect();
    assert_eq!(times, expected);
    // The first record of all has number 1, at 00:00.
    assert_eq!(first, Some(21));
    for record in &records {
        let LogDatum::RealValue(value) = record.log_datum else {
            panic!("{record:?}");
        };
        assert!((15.0..25.0).contains(&value), "{value} °C");
    }

    // Backwards from a time, and by number.
    let (records, _) = read(&client, log, after(at(0, 10), -3));
    let minutes: Vec<_> = records.iter().map(|it| it.time.minute).collect();
    assert_eq!(minutes, [7, 8, 9]);
    let by_number = RangeSpec::BySequenceNumber {
        reference_seq: 60,
        count: 10,
    };
    let (records, first) = read(&client, log, by_number);
    assert_eq!((records.len(), first), (1, Some(60)));
    assert_eq!(records[0].time, at(0, 59));

    let (records, _) = read(&client, log, after(at(23, 0), 5));
    assert!(records.is_empty(), "that is in the future");
}

#[test]
fn a_log_says_what_it_is_about_and_nobody_can_change_it() {
    let served = Served::after(3 * MINUTE, Mode::Paused, &all_on_bacnet());
    let client = served.client();
    client.search();
    let (device, log) = log_of(&served, "setpoint");
    let read = |property| client.read(device, log, property).expect("a value");
    let unsigned = PropertyValue::Unsigned;
    assert_eq!(read(P::OBJECT_NAME), text("setpoint-log"));
    // In hundredths of a second.
    assert_eq!(read(P::LOG_INTERVAL), unsigned(6000));
    assert_eq!(read(P::BUFFER_SIZE), unsigned(LOG_LENGTH as u64));
    assert_eq!(read(P::RECORD_COUNT), unsigned(3));
    assert_eq!(read(P::TOTAL_RECORD_COUNT), unsigned(3));
    // Which object, in the encoding of a reference.
    let setpoint = object_of(served.list(ROOM_UNIT, "bacnet-ip"), "setpoint");
    let station = client.station(device);
    let reference = client
        .bacnet
        .read_property(&station, log, P::LOG_DEVICE_OBJECT_PROPERTY, None);
    let reference = client.runtime.block_on(reference).expect("a reference");
    let mut expected = vec![0x0C];
    expected.extend(setpoint.encode());
    expected.extend([0x19, 85]);
    assert_eq!(reference.property_value, expected);

    for (property, value) in [
        (P::RECORD_COUNT, unsigned(0)),
        (P::ENABLE, PropertyValue::Boolean(false)),
        (P::LOG_INTERVAL, unsigned(100)),
    ] {
        let code = error_code(client.write(device, log, property, &value));
        assert_eq!(code, ErrorCode::WRITE_ACCESS_DENIED, "{property}");
    }
}

#[test]
fn a_log_keeps_the_last_day_and_what_was_written() {
    let served = Served::after(25 * 60 * MINUTE, Mode::Paused, &all_on_bacnet());
    let client = served.client();
    client.search();
    let log = log_of(&served, "setpoint");
    let count = client.read(log.0, log.1, P::RECORD_COUNT);
    assert_eq!(count.ok(), Some(PropertyValue::Unsigned(LOG_LENGTH as u64)));
    let first = RangeSpec::ByPosition {
        reference_index: 1,
        count: 1,
    };
    let (records, _) = read(&client, log, first);
    assert_eq!((records[0].date, records[0].time), (MONDAY, at(1, 0)));

    // The device looks at its log again for each question.
    served.change(Command::Write {
        who: Sender::You,
        point: point(ROOM_UNIT, "setpoint"),
        value: Value::Number(19.0),
    });
    served.control.set_mode(Mode::Batch);
    let end = real_time() + PATIENCE;
    let last = || {
        let last = RangeSpec::ByPosition {
            reference_index: LOG_LENGTH as u64,
            count: -1,
        };
        read(&client, log, last).0.remove(0)
    };
    while last().log_datum != LogDatum::RealValue(19.0) {
        assert!(real_time() < end, "{:?}", last());
    }
}
