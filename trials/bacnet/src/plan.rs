//! What every client is told to do, and what it writes down.
//!
//! The clients only record. `report` counts and judges, the same way for all of them.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// The points of every device: analog inputs 1 to 20, whose values never change.
pub const POINTS: u32 = 20;

/// The instance of the analog input that counts up, one at a time.
pub const COUNTER: u32 = 100;

/// The same file is read by `client.py`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Plan {
    /// 1 to 3. Each client writes to an analog value of its own, with this instance.
    pub client: u32,
    pub router_port: u16,
    pub first_device: u32,
    pub devices: u32,
    pub points: u32,
    pub counter: u32,
    /// When all clients start to search, in milliseconds since 1970.
    pub start_ms: u64,
    pub end_ms: u64,
    pub timeout_ms: u64,
    pub search_ms: u64,
    pub search_every_ms: u64,
    pub read_every_ms: u64,
    pub write_every_ms: u64,
    /// How often the counter of each device goes up.
    pub count_every_ms: u64,
    /// How much later each device counts than the one before it.
    pub count_offset_ms: u64,
    pub lifetime_s: u32,
    pub renew_every_ms: u64,
    /// Only for the client with `rusty-bacnet`.
    pub by_broadcast: bool,
}

impl Plan {
    pub fn new(client: u32, start_ms: u64, minutes: u64) -> Self {
        Self {
            client,
            router_port: 47808,
            first_device: 1001,
            devices: 50,
            points: POINTS,
            counter: COUNTER,
            start_ms,
            end_ms: start_ms + minutes * 60_000,
            timeout_ms: 3_000,
            search_ms: 3_000,
            search_every_ms: 300_000,
            read_every_ms: 50,
            write_every_ms: 1_000,
            count_every_ms: 5_000,
            count_offset_ms: 100,
            lifetime_s: 300,
            renew_every_ms: 120_000,
            by_broadcast: false,
        }
    }

    pub fn device_instances(&self) -> std::ops::Range<u32> {
        self.first_device..self.first_device + self.devices
    }

    /// The value of a point, which is different for every point of every device.
    pub fn point_value(&self, device: u32, point: u32) -> f32 {
        ((device - self.first_device + 1) * 100 + point) as f32
    }

    /// When the counter of a device reaches `count`.
    pub fn count_due_ms(&self, device: u32, count: u64) -> u64 {
        let offset = u64::from(device - self.first_device) * self.count_offset_ms;
        self.start_ms + offset + count * self.count_every_ms
    }

    /// Half of the devices send notices that the client confirms, and half do not.
    pub fn confirms_notices(&self, device: u32) -> bool {
        device.is_multiple_of(2)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Record {
    pub library: String,
    pub searches: Vec<Search>,
    /// Milliseconds until each answer that came, right or wrong.
    pub answers_ms: Vec<f32>,
    pub lost: u64,
    pub refused: u64,
    pub wrong: u64,
    /// How many times the priority test passed on each device.
    pub priority_passed: BTreeMap<u32, u64>,
    pub priority_wrong: u64,
    pub notices: BTreeMap<u32, Notices>,
    /// The first things that went wrong, in words.
    pub problems: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Search {
    pub found: u32,
    /// Until the last device had answered.
    pub ms: f32,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Notices {
    /// Milliseconds from the change to the first notice with that count.
    pub late_ms: BTreeMap<u64, f64>,
}

impl Record {
    pub fn problem(&mut self, text: String) {
        if self.problems.len() < 20 {
            self.problems.push(text);
        }
    }
}

pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_secs_f64()
        * 1000.0
}

/// Sleeps until a time on the clock that all programs of the trial share.
pub async fn sleep_until_ms(time_ms: u64) {
    let left = time_ms as f64 - now_ms();
    if left > 0.0 {
        tokio::time::sleep(Duration::from_secs_f64(left / 1000.0)).await;
    }
}
