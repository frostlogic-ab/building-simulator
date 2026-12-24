//! Stores chosen points, so that a person can see how they went.
//!
//! `trends.json` says which points, how often and for how long. The values are in
//! `data/trends.sqlite` in the project folder, which is still there after a restart.
//!
//! The folder `data` tells Git to ignore everything in it. A building therefore does not
//! change when it only runs, wherever its folder is.
//!
//! Only what was read is stored. While a device is silent its points have a gap,
//! and never a repeated old value.
//!
//! There is one line of time. When it goes back, the values after it are removed,
//! because they are of a future that will now be another one. That happens when a
//! simulated building starts again from its beginning. The same goes for a project
//! that is used with a simulated building first and with the clock of the computer
//! later: the old values are then older than what is kept.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, OptionalExtension as _, params};

use crate::config::{DATA, PointId, TrendSettings};
use crate::points::{Points, Value};
use crate::time::to_milliseconds;

const FILE: &str = "trends.sqlite";

/// What SQLite adds to the name of the file for those that belong to it.
const SUFFIXES: [&str; 3] = ["", "-wal", "-shm"];

/// The version of the tables in the file.
const VERSION: i64 = 1;

/// The time between two removals of old values, in milliseconds of the BMS.
const CLEANING: i64 = 3600 * 1000;

/// The stored values.
pub struct Trends {
    file: Connection,
    interval: i64,
    keep: i64,
    points: Vec<Stored>,
    /// The last time that values were stored, or that there was a reading.
    last: Option<i64>,
    cleaned: Option<i64>,
}

struct Stored {
    id: PointId,
    /// Its number in the file.
    number: i64,
    /// The last interval that has a value, counted from 1970.
    last: Option<i64>,
}

/// The values of a point, the oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trend {
    /// In milliseconds since 1970, in the time of the BMS.
    pub times: Vec<i64>,
    /// As many as there are times. A switch is 0 or 1.
    pub values: Vec<f64>,
}

impl Trends {
    /// Opens the file in the project `folder`, or makes it.
    ///
    /// # Errors
    /// Why it cannot be used.
    pub fn open(folder: &Path, settings: &TrendSettings) -> Result<Self, String> {
        let file = folder.join(DATA).join(FILE);
        let trends = prepare_folder(folder)
            .map_err(|error| error.to_string())
            .and_then(|()| Self::open_file(&file, settings));
        trends.map_err(|error| format!("{}: {error}", file.display()))
    }

    fn open_file(file: &Path, settings: &TrendSettings) -> Result<Self, String> {
        let file = Connection::open(file).map_err(explain)?;
        let version = prepare(&file).map_err(explain)?;
        if version != VERSION {
            return Err(format!(
                "this program reads version {VERSION}, not {version}"
            ));
        }
        let mut points = Vec::new();
        for id in &settings.points {
            points.push(Stored {
                id: id.clone(),
                number: number(&file, id).map_err(explain)?,
                last: None,
            });
        }
        let mut trends = Self {
            file,
            interval: milliseconds(settings.interval),
            keep: milliseconds(settings.keep),
            points,
            last: None,
            cleaned: None,
        };
        trends.find_last().map_err(explain)?;
        Ok(trends)
    }

    /// Stores what was read at `now`, if it is time for that.
    ///
    /// # Errors
    /// Why it could not be stored. It is tried again with the next reading.
    pub fn store(&mut self, points: &Points, now: SystemTime) -> Result<(), String> {
        self.store_at(points, now).map_err(explain)
    }

    fn store_at(&mut self, points: &Points, now: SystemTime) -> rusqlite::Result<()> {
        let time = to_milliseconds(now);
        if self.last.is_some_and(|last| time < last) {
            self.remove("time_ms > ?2", time)?;
            self.find_last()?;
            self.cleaned = None;
        }
        self.last = Some(time);
        let is_dirty = |cleaned| time - cleaned >= CLEANING;
        if self.cleaned.is_none_or(is_dirty) {
            self.remove("time_ms < ?2", time - self.keep)?;
            self.cleaned = Some(time);
        }

        let interval = time.div_euclid(self.interval);
        let fresh = self.points.iter_mut().filter_map(|it| {
            let last = points.point(&it.id.device, &it.id.point)?.last()?;
            let is_due = it.last.is_none_or(|last| last < interval);
            let value = match last.value {
                Value::Number(number) => number,
                Value::Switch(is_on) => f64::from(u8::from(is_on)),
            };
            (is_due && last.at == now).then_some((it, value))
        });
        let fresh: Vec<_> = fresh.collect();
        if fresh.is_empty() {
            return Ok(());
        }
        // All or none, and much faster than one at a time.
        let transaction = self.file.transaction()?;
        {
            let mut insert = transaction.prepare_cached(
                "INSERT OR REPLACE INTO samples (point, time_ms, value) VALUES (?1, ?2, ?3)",
            )?;
            for (point, value) in &fresh {
                insert.execute(params![point.number, time, value])?;
            }
        }
        transaction.commit()?;
        for (point, _) in fresh {
            point.last = Some(interval);
        }
        Ok(())
    }

    /// The values of a point from one time to another, both included.
    ///
    /// # Errors
    /// If the point is not stored, or why the file cannot be read.
    pub fn read(&self, id: &PointId, from: i64, to: i64) -> Result<Trend, String> {
        let point = self.points.iter().find(|it| it.id == *id);
        let point = point.ok_or_else(|| format!("{id}: this point is not stored"))?;
        let read = || {
            let mut select = self.file.prepare_cached(
                "SELECT time_ms, value FROM samples
                 WHERE point = ?1 AND time_ms BETWEEN ?2 AND ?3 ORDER BY time_ms",
            )?;
            let mut rows = select.query(params![point.number, from, to])?;
            let mut trend = Trend::default();
            while let Some(row) = rows.next()? {
                trend.times.push(row.get(0)?);
                trend.values.push(row.get(1)?);
            }
            Ok(trend)
        };
        read().map_err(explain)
    }

    /// Finds the last interval of each point, and the last of all times.
    fn find_last(&mut self) -> rusqlite::Result<()> {
        // Also of points that are not stored any more.
        let last = "SELECT max((SELECT max(time_ms) FROM samples WHERE point = points.number))
                    FROM points";
        self.last = self.file.query_one(last, [], |row| row.get(0))?;
        for point in &mut self.points {
            let last: Option<i64> = self.file.query_one(
                "SELECT max(time_ms) FROM samples WHERE point = ?1",
                [point.number],
                |row| row.get(0),
            )?;
            point.last = last.map(|it| it.div_euclid(self.interval));
        }
        Ok(())
    }

    /// Removes the values of all points `at` a time that is `?2`.
    fn remove(&self, at: &str, time: i64) -> rusqlite::Result<()> {
        // One point after the other, because the table is sorted by point first.
        let mut select = self.file.prepare_cached("SELECT number FROM points")?;
        let numbers = select.query_map([], |row| row.get::<_, i64>(0))?;
        let sql = format!("DELETE FROM samples WHERE point = ?1 AND {at}");
        let mut delete = self.file.prepare_cached(&sql)?;
        for number in numbers {
            delete.execute(params![number?, time])?;
        }
        Ok(())
    }
}

/// Makes the folder for the values. An earlier version had them in the project folder itself,
/// and they are moved from there.
fn prepare_folder(project: &Path) -> io::Result<()> {
    let data = project.join(DATA);
    fs::create_dir_all(&data)?;
    let ignore = data.join(".gitignore");
    if !ignore.exists() {
        fs::write(
            ignore,
            "# What the BMS has stored is no part of the building.\n*\n",
        )?;
    }
    let at = |folder: &Path, suffix: &str| -> PathBuf { folder.join(format!("{FILE}{suffix}")) };
    if !at(&data, "").exists() {
        for suffix in SUFFIXES {
            let old = at(project, suffix);
            if old.exists() {
                fs::rename(old, at(&data, suffix))?;
            }
        }
    }
    Ok(())
}

/// Makes the tables if the file is new, and returns its version.
fn prepare(file: &Connection) -> rusqlite::Result<i64> {
    // A program that stops can never leave half a change. A computer that loses its
    // power can lose the last few values, but not the file.
    file.pragma_update(None, "journal_mode", "WAL")?;
    file.pragma_update(None, "synchronous", "NORMAL")?;
    let version = || file.pragma_query_value(None, "user_version", |row| row.get(0));
    if version()? == 0 {
        file.execute_batch(&format!(
            "BEGIN;
             CREATE TABLE points (number INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE);
             CREATE TABLE samples (
                 point INTEGER NOT NULL REFERENCES points,
                 time_ms INTEGER NOT NULL,
                 value REAL NOT NULL,
                 PRIMARY KEY (point, time_ms)
             ) WITHOUT ROWID;
             PRAGMA user_version = {VERSION};
             COMMIT;"
        ))?;
    }
    version()
}

/// The number of a point in the file. A new point gets one.
fn number(file: &Connection, id: &PointId) -> rusqlite::Result<i64> {
    let id = id.to_string();
    let select = "SELECT number FROM points WHERE id = ?1";
    let known = file.query_one(select, [&id], |row| row.get(0)).optional()?;
    if let Some(number) = known {
        return Ok(number);
    }
    file.execute("INSERT INTO points (id) VALUES (?1)", [&id])?;
    Ok(file.last_insert_rowid())
}

/// The settings are checked, so it always fits.
fn milliseconds(time: std::time::Duration) -> i64 {
    i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
}

#[expect(clippy::needless_pass_by_value, reason = "map_err gives it away")]
fn explain(error: rusqlite::Error) -> String {
    error.to_string()
}
