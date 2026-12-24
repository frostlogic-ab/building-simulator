//! The logs of a device, one trend log object for each of its points. Its number is the place
//! of the point in the device, from 1. The records are those of the simulation, see
//! [`TrendLogs`](crate::points::TrendLogs): the library makes none.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;

use bacnet_encoding::constructed::encode_log_record;
use bacnet_objects::log_buffer::{LogBufferRecords, LogRecordIdentity};
use bacnet_objects::property_metadata::{
    PropertyMetadata, PropertyWriteCapability, check_read_array_index, read_property_list,
};
use bacnet_objects::traits::{BACnetObject, LogBuffer};
use bacnet_objects::trend::TrendLogObject;
use bacnet_types::constructed::{BACnetDeviceObjectPropertyReference, BACnetLogRecord, LogDatum};
use bacnet_types::enums::{ErrorCode, LoggingType, PropertyIdentifier as P};
use bacnet_types::error::Error;
use bacnet_types::primitives::{Date, ObjectIdentifier, PropertyValue, Time};
use bytes::BytesMut;
use chrono::{Datelike, NaiveDateTime, Timelike};

use super::device::Door;
use super::object::{refused, status_flags};
use crate::model::Id;
use crate::model::values::{Value, ValueKind};
use crate::points::{LOG_INTERVAL, LOG_LENGTH, Record, TrendLog};

/// What a trend log says about itself. The library has more, for logs that a client may set up.
const PROPERTIES: [P; 16] = [
    P::OBJECT_IDENTIFIER,
    P::OBJECT_NAME,
    P::DESCRIPTION,
    P::OBJECT_TYPE,
    P::ENABLE,
    P::LOG_INTERVAL,
    P::STOP_WHEN_FULL,
    P::BUFFER_SIZE,
    P::LOG_BUFFER,
    P::RECORD_COUNT,
    P::TOTAL_RECORD_COUNT,
    P::STATUS_FLAGS,
    P::EVENT_STATE,
    P::LOGGING_TYPE,
    P::LOG_DEVICE_OBJECT_PROPERTY,
    P::PROPERTY_LIST,
];

/// What a device has seen of the log of one of its points.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    records: VecDeque<Record>,
    /// How many there have ever been.
    pub total: u64,
}

/// How far a device has seen the log of one of its points.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeenTo {
    total: u64,
    returns: u64,
}

impl Seen {
    /// Takes in what is new.
    pub fn add(&mut self, new: News) {
        if new.is_all {
            self.records.clear();
        }
        self.records.extend(new.records);
        let too_many = self.records.len().saturating_sub(LOG_LENGTH);
        self.records.drain(..too_many);
        self.total = new.to.total;
    }

    /// The number of a record that is kept. The last one has the number of all that there have
    /// ever been.
    fn number_of(&self, index: usize) -> u64 {
        self.total - (self.records.len() - 1 - index) as u64
    }
}

/// What was logged since a device last looked.
pub struct News {
    records: Vec<Record>,
    /// Whether these are in place of all that it has seen.
    is_all: bool,
    pub to: SeenTo,
}

impl News {
    /// For a device that has `seen` the log so far. After the run has gone back to an earlier
    /// moment, it gets all of the log anew.
    pub fn of(log: &TrendLog, seen: SeenTo) -> Self {
        let is_all = seen.returns != log.returns();
        let known = if is_all { 0 } else { seen.total };
        Self {
            records: log.since(known).copied().collect(),
            is_all,
            to: SeenTo {
                total: log.total(),
                returns: log.returns(),
            },
        }
    }
}

/// A trend log as the library asks for it. It cannot be written to.
pub struct ServedLog {
    /// Answers for everything but the records.
    about: TrendLogObject,
    kind: ValueKind,
    /// The place of its point in the device.
    index: usize,
    door: Arc<Door>,
    rows: Vec<PropertyMetadata>,
}

impl ServedLog {
    /// Of the point that is `object` in the same device.
    pub fn new(
        point: &Id,
        kind: &ValueKind,
        object: ObjectIdentifier,
        index: usize,
        door: Arc<Door>,
    ) -> Result<Self, Error> {
        // A device has far fewer points than there are numbers.
        let number = index as u32 + 1;
        let mut about = TrendLogObject::new(number, format!("{point}-log"), LOG_LENGTH as u32)?;
        about.set_description(format!("The last day of {point}, in simulated time"));
        about.set_logging_type(LoggingType::POLLED)?;
        // In hundredths of a second.
        about.set_log_interval(LOG_INTERVAL.as_secs() as u32 * 100)?;
        let value =
            BACnetDeviceObjectPropertyReference::new_local(object, P::PRESENT_VALUE.to_raw());
        about.set_log_device_object_property(Some(value))?;
        let rows = about.property_metadata().into_owned().into_iter();
        let rows = rows.filter(|it| PROPERTIES.contains(&it.property_identifier));
        let rows = rows.map(|mut it| {
            it.write_capability = PropertyWriteCapability::ReadOnly;
            it
        });
        Ok(Self {
            rows: rows.collect(),
            about,
            kind: kind.clone(),
            index,
            door,
        })
    }

    fn seen<T>(&self, look: impl FnOnce(&Seen) -> T) -> T {
        self.door.log(self.index, look)
    }
}

impl BACnetObject for ServedLog {
    fn object_identifier(&self) -> ObjectIdentifier {
        self.about.object_identifier()
    }

    fn object_name(&self) -> &str {
        self.about.object_name()
    }

    fn read_property(&self, property: P, index: Option<u32>) -> Result<PropertyValue, Error> {
        check_read_array_index(self, property, index)?;
        match property {
            P::RECORD_COUNT => Ok(PropertyValue::Unsigned(self.record_count() as u64)),
            P::TOTAL_RECORD_COUNT => Ok(PropertyValue::Unsigned(self.seen(|it| it.total))),
            P::PROPERTY_LIST => read_property_list(&self.rows, index),
            _ if !PROPERTIES.contains(&property) => Err(refused(ErrorCode::UNKNOWN_PROPERTY)),
            _ => self.about.read_property(property, index),
        }
    }

    fn write_property(
        &mut self,
        _: P,
        _: Option<u32>,
        _: PropertyValue,
        _: Option<u8>,
    ) -> Result<(), Error> {
        Err(refused(ErrorCode::WRITE_ACCESS_DENIED))
    }

    fn property_metadata(&self) -> Cow<'_, [PropertyMetadata]> {
        Cow::Borrowed(&self.rows)
    }

    /// The library adds records of its own to a log that also lends the other half, which it
    /// would take at the pace of the computer.
    fn log_buffer(&self) -> Option<&dyn LogBuffer> {
        Some(self)
    }
}

impl LogBuffer for ServedLog {
    fn record_identities(&self) -> Vec<LogRecordIdentity> {
        let all = 0..self.record_count();
        all.map(|index| self.record_identity(index)).collect()
    }

    fn buffer_records(&self) -> Option<&dyn LogBufferRecords> {
        Some(self)
    }
}

/// The library holds the objects while it reads, so that no record can come or go between two
/// of these.
impl LogBufferRecords for ServedLog {
    fn record_count(&self) -> usize {
        self.seen(|it| it.records.len())
    }

    fn encode_record(&self, index: usize, to: &mut BytesMut) {
        let record = self.seen(|it| it.records[index]);
        let (date, time) = date_and_time(record.at);
        let log_datum = match record.value {
            Value::Switch(on) => LogDatum::EnumValue(on.into()),
            Value::Number(number) if !self.kind.states().is_empty() => {
                LogDatum::UnsignedValue(number as u64)
            }
            Value::Number(number) => LogDatum::RealValue(number as f32),
        };
        let record = BACnetLogRecord {
            date,
            time,
            log_datum,
            status_flags: Some(status_flags(record.is_overridden)),
        };
        encode_log_record(&record, to).expect("one value always fits");
    }

    fn record_identity(&self, index: usize) -> LogRecordIdentity {
        let (number, at) = self.seen(|it| (it.number_of(index), it.records[index].at));
        let (date, time) = date_and_time(at);
        LogRecordIdentity::new(number, date, time).expect("the first record has number 1")
    }

    fn record_position(&self, number: u64) -> Option<usize> {
        self.seen(|it| {
            let first = it.total - it.records.len() as u64 + 1;
            let is_kept = (first..=it.total).contains(&number);
            is_kept.then(|| (number - first) as usize)
        })
    }
}

/// As BACnet writes them.
pub fn date_and_time(at: NaiveDateTime) -> (Date, Time) {
    let date = Date {
        // It has one byte for the years since 1900.
        year: u8::try_from(at.year() - 1900).unwrap_or(Date::UNSPECIFIED),
        month: at.month() as u8,
        day: at.day() as u8,
        day_of_week: at.weekday().number_from_monday() as u8,
    };
    let time = Time {
        hour: at.hour() as u8,
        minute: at.minute() as u8,
        second: at.second() as u8,
        hundredths: (at.nanosecond() / 10_000_000) as u8,
    };
    (date, time)
}
