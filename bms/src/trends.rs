//! Stores chosen points, so that a person can see how they went.
//!
//! `trends.json` says which points, how often and for how long. The values are in
//! `data/trends.sqlite` in the project folder, which is still there after a restart.
//!
//! The folder `data` tells Git to ignore everything in it. A building therefore does not
//! change when it only runs, wherever its folder is.
//!
//! A thread of its own does the work, because a disk can stand still for seconds. The BMS
//! must go on in that time, or a building that waits for it would let it go.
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
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::SystemTime;

use rusqlite::{Connection, OptionalExtension as _, params};
use tokio::sync::oneshot;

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

/// How many readings can wait for the disk. After that the BMS waits too, so that nothing is
/// lost and the memory does not fill up. It is more than half a day with a reading every 5 s.
const QUEUE: usize = 10_000;

const ENDED: &str = "the thread that stores the trends has ended";

/// The stored values. What was given to [`Self::store`] is in the file when this has been
/// dropped.
pub struct Trends {
    points: Vec<PointId>,
    /// `None` when it is being dropped, which ends the thread.
    work: Option<SyncSender<Work>>,
    thread: Option<JoinHandle<()>>,
    /// What came of the last reading that the thread has stored.
    outcome: Arc<Mutex<Result<(), String>>>,
}

/// What the thread does, in the order in which it was asked.
enum Work {
    Store {
        time: i64,
        /// In the order of the points. `None` for those that were not read at this time.
        values: Vec<Option<f64>>,
    },
    Read {
        /// Where the point is in the list.
        point: usize,
        from: i64,
        to: i64,
        answer: oneshot::Sender<Result<Trend, String>>,
    },
}

/// A trend that is being read.
pub struct Reading(oneshot::Receiver<Result<Trend, String>>);

/// The file with the values. Only the thread has it.
struct Store {
    file: Connection,
    interval: i64,
    keep: i64,
    points: Vec<Stored>,
    /// The last time that values were stored, or that there was a reading.
    last: Option<i64>,
    cleaned: Option<i64>,
}

struct Stored {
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
            .and_then(|()| Store::open(&file, settings))
            .and_then(|store| Self::start(store, settings));
        trends.map_err(|error| format!("{}: {error}", file.display()))
    }

    fn start(store: Store, settings: &TrendSettings) -> Result<Self, String> {
        let (work, orders) = sync_channel(QUEUE);
        let outcome = Arc::new(Mutex::new(Ok(())));
        let of_thread = Arc::clone(&outcome);
        let thread = thread::Builder::new()
            .name("trends".to_owned())
            .spawn(move || store.serve(&orders, &of_thread))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            points: settings.points.clone(),
            work: Some(work),
            thread: Some(thread),
            outcome,
        })
    }

    /// Stores what was read at `now`, if it is time for that. It does not wait for the disk.
    ///
    /// # Errors
    /// Why an earlier reading could not be stored, if the last one that was tried could not.
    /// It is tried again with the next reading.
    pub fn store(&self, points: &Points, now: SystemTime) -> Result<(), String> {
        let values = self.points.iter().map(|it| {
            let last = points.point(&it.device, &it.point)?.last()?;
            (last.at == now).then_some(match last.value {
                Value::Number(number) => number,
                Value::Switch(is_on) => f64::from(u8::from(is_on)),
            })
        });
        let values = values.collect();
        let time = to_milliseconds(now);
        self.ask(Work::Store { time, values })?;
        let outcome = self.outcome.lock();
        outcome.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The values of a point from one time to another, both included. All that was given to
    /// [`Self::store`] before counts.
    ///
    /// # Errors
    /// If the point is not stored.
    pub fn read(&self, id: &PointId, from: i64, to: i64) -> Result<Reading, String> {
        let point = self.points.iter().position(|it| it == id);
        let point = point.ok_or_else(|| format!("{id}: this point is not stored"))?;
        let (answer, answered) = oneshot::channel();
        self.ask(Work::Read {
            point,
            from,
            to,
            answer,
        })?;
        Ok(Reading(answered))
    }

    fn ask(&self, work: Work) -> Result<(), String> {
        let thread = self.work.as_ref().ok_or(ENDED)?;
        thread.send(work).map_err(|_| ENDED.to_owned())
    }
}

/// Waits until everything is in the file.
impl Drop for Trends {
    fn drop(&mut self) {
        self.work = None;
        if let Some(thread) = self.thread.take() {
            // After a panic there is nothing left to wait for.
            let _ = thread.join();
        }
    }
}

impl Reading {
    /// Waits for the trend.
    ///
    /// # Errors
    /// Why the file cannot be read.
    pub async fn done(self) -> Result<Trend, String> {
        self.0.await.map_err(|_| ENDED)?
    }
}

impl Store {
    fn open(file: &Path, settings: &TrendSettings) -> Result<Self, String> {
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
                number: number(&file, id).map_err(explain)?,
                last: None,
            });
        }
        let mut store = Self {
            file,
            interval: milliseconds(settings.interval),
            keep: milliseconds(settings.keep),
            points,
            last: None,
            cleaned: None,
        };
        store.find_last().map_err(explain)?;
        Ok(store)
    }

    /// Works until nobody can ask for more.
    fn serve(mut self, orders: &Receiver<Work>, outcome: &Mutex<Result<(), String>>) {
        for work in orders {
            match work {
                Work::Store { time, values } => {
                    let stored = self.store(time, &values).map_err(explain);
                    *outcome.lock().unwrap_or_else(PoisonError::into_inner) = stored;
                }
                Work::Read {
                    point,
                    from,
                    to,
                    answer,
                } => {
                    let trend = self.read(self.points[point].number, from, to);
                    // The client may be gone, and that is fine.
                    drop(answer.send(trend.map_err(explain)));
                }
            }
        }
    }

    /// Stores the values that were read at `time`, if it is time for that.
    fn store(&mut self, time: i64, values: &[Option<f64>]) -> rusqlite::Result<()> {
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
        let fresh = self
            .points
            .iter_mut()
            .zip(values)
            .filter_map(|(it, value)| {
                let is_due = it.last.is_none_or(|last| last < interval);
                is_due.then_some((it, (*value)?))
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

    /// The values of the point with this `number`.
    fn read(&self, number: i64, from: i64, to: i64) -> rusqlite::Result<Trend> {
        let mut select = self.file.prepare_cached(
            "SELECT time_ms, value FROM samples
             WHERE point = ?1 AND time_ms BETWEEN ?2 AND ?3 ORDER BY time_ms",
        )?;
        let mut rows = select.query(params![number, from, to])?;
        let mut trend = Trend::default();
        while let Some(row) = rows.next()? {
            trend.times.push(row.get(0)?);
            trend.values.push(row.get(1)?);
        }
        Ok(trend)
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
