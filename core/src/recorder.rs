//! Run data for trends, replay, film and tests.
//!
//! A [`Recorder`] keeps chosen values in memory, sampled at a fixed interval of
//! simulated time. It knows the true values, so no controller and no protocol
//! server may have one.
//!
//! A [`Recording`] writes everything that the 3D view needs to a
//! [`run file`](run_file) while the building runs, for playback and film.

mod channel;
mod recording;
pub mod run_file;

use std::fmt;
use std::io::{self, Write};
use std::path::PathBuf;

pub use channel::{Channel, Version};
pub(crate) use recording::look;
pub use recording::{Progress, Recording};

use crate::clock::{Moment, STEP};
use crate::link::user_folder;
use crate::model::values::{Value, ValueKind};
use crate::points::{PointId, Points};

/// Where the user of this computer keeps recordings. It may not be there yet.
pub fn folder_of_user() -> Option<PathBuf> {
    Some(user_folder()?.join("recordings"))
}

/// The simulated time from one sample to the next: one or more whole steps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Interval {
    steps: u64,
}

impl Interval {
    /// `None` when `seconds` is not a whole number of steps, or no time at all.
    pub fn from_seconds(seconds: f64) -> Option<Self> {
        let steps = seconds / STEP.as_secs_f64();
        // Up to here an f64 holds every whole number.
        let fits = (1.0..=2_f64.powi(53)).contains(&steps) && steps.fract() == 0.0;
        fits.then_some(Self {
            steps: steps as u64,
        })
    }

    pub fn steps(self) -> u64 {
        self.steps
    }
}

/// Samples chosen values into memory.
#[derive(Clone, Debug)]
pub struct Recorder {
    interval: Interval,
    times: Vec<Moment>,
    columns: Vec<Column>,
}

#[derive(Clone, Debug)]
struct Column {
    point: PointId,
    version: Version,
    title: String,
    /// One for each time. `None` when the point was gone.
    values: Vec<Option<Value>>,
}

/// Why a value cannot be recorded.
#[derive(Clone, Debug, PartialEq)]
pub enum NotRecordable {
    UnknownPoint(PointId),
    /// The point never has this version of its value.
    NoSuchVersion(PointId, Version),
}

impl fmt::Display for NotRecordable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPoint(point) => write!(f, "there is no point {point}"),
            Self::NoSuchVersion(point, version) => write!(f, "{point} has no {version} value"),
        }
    }
}

impl std::error::Error for NotRecordable {}

impl Recorder {
    /// A recorder with one column for each of `channels`, in that order.
    pub fn new(
        points: &Points,
        channels: impl IntoIterator<Item = Channel>,
        interval: Interval,
    ) -> Result<Self, NotRecordable> {
        let columns = channels.into_iter().map(|it| Column::new(points, it));
        Ok(Self {
            interval,
            times: Vec::new(),
            columns: columns.collect::<Result<_, _>>()?,
        })
    }

    /// Takes a sample if one is due at `now`. It may be called after every step,
    /// or only when a sample is due.
    pub fn record(&mut self, now: Moment, points: &Points) {
        let is_due = now.step().is_multiple_of(self.interval.steps);
        if !is_due || self.times.last() == Some(&now) {
            return;
        }
        self.times.push(now);
        for column in &mut self.columns {
            let values = points.values(&column.point);
            let value = values.and_then(|it| column.version.of(&it));
            column.values.push(value);
        }
    }

    pub fn interval(&self) -> Interval {
        self.interval
    }

    /// When the samples were taken, the oldest first.
    pub fn times(&self) -> &[Moment] {
        &self.times
    }

    /// Every column: its title, for example `ahu-1/supply-air [°C]`, and one
    /// value for each of [`Self::times`].
    pub fn columns(&self) -> impl Iterator<Item = (&str, &[Option<Value>])> {
        let columns = self.columns.iter();
        columns.map(|it| (it.title.as_str(), it.values.as_slice()))
    }

    /// Writes a header and one row for each sample. A value that is missing
    /// leaves its cell empty.
    pub fn write_csv(&self, mut out: impl Write) -> io::Result<()> {
        write!(out, "time")?;
        for column in &self.columns {
            write!(out, ",{}", column.title)?;
        }
        writeln!(out)?;
        for (row, time) in self.times.iter().enumerate() {
            // %.f writes a fraction of a second only when there is one.
            write!(out, "{}", time.date_time().format("%Y-%m-%dT%H:%M:%S%.f"))?;
            for column in &self.columns {
                write!(out, ",")?;
                if let Some(value) = column.values[row] {
                    write!(out, "{value}")?;
                }
            }
            writeln!(out)?;
        }
        Ok(())
    }
}

impl Column {
    fn new(points: &Points, channel: Channel) -> Result<Self, NotRecordable> {
        let mut title = channel.to_string();
        let Channel { point, version } = channel;
        let (Some(spec), Some(values)) = (points.spec(&point), points.values(&point)) else {
            return Err(NotRecordable::UnknownPoint(point));
        };
        let version = version.unwrap_or_else(|| Version::truest(&values));
        if version.of(&values).is_none() {
            return Err(NotRecordable::NoSuchVersion(point, version));
        }
        if let ValueKind::Number { unit, .. } = &spec.value.kind {
            title += &format!(" [{unit}]");
        }
        Ok(Self {
            point,
            version,
            title,
            values: Vec::new(),
        })
    }
}
