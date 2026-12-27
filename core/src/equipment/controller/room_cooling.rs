use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Open, in %.
const OPEN: f64 = 100.0;

/// Holds the temperature of a room with the water valves of its chilled beams, and never while
/// the room is heated.
///
/// It is a PI controller like that of the heating, the other way round. The setpoint stays some
/// way above that of the heating, whatever anyone writes. The cooling begins only when the
/// heating has been off for so long that its valves are shut. It stops at once when the heating
/// begins, and bit by bit until the room is halfway to the setpoint of that.
///
/// The valves open slowly, so that the beams get cold slowly. A `condensation-guard` then has the
/// time to shut them before water settles, also when the air is much damper than when they shut.
pub struct RoomCooling {
    measured: Id,
    setpoint: Id,
    heating_setpoint: Id,
    heating: Id,
    blocked_by: Option<Id>,
    valve: Id,
    gain: f64,
    integral_time: f64,
    least_gap: f64,
    changeover_time: f64,
    /// From shut to open, in s.
    opening_time: f64,
    /// What it asked for in the last round, in %.
    position: f64,
    /// What it has added up, in %.
    integral: f64,
    /// The seconds since the room was heated.
    unheated: f64,
}

impl RoomCooling {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            heating_setpoint: function.read("heating-setpoint"),
            heating: function.read("heating"),
            blocked_by: function.read_if_any("blocked-by"),
            valve: function.write("valve"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            least_gap: function.value("least-gap"),
            changeover_time: function.value("changeover-time"),
            opening_time: function.value("opening-time"),
            position: 0.0,
            integral: 0.0,
            unheated: 0.0,
        }
    }
}

keep!(RoomCooling: position, integral, unheated);

impl Logic for RoomCooling {
    fn restart(&mut self) {
        self.position = 0.0;
        self.integral = 0.0;
        self.unheated = 0.0;
    }

    fn run(&mut self, unit: &mut Unit) {
        self.unheated = if unit.number(&self.heating) > 0.0 {
            0.0
        } else {
            // It need not count further.
            (self.unheated + unit.interval).min(self.changeover_time)
        };
        let least = unit.number(&self.heating_setpoint) + self.least_gap;
        let setpoint = unit.number(&self.setpoint).max(least);
        let too_warm = unit.number(&self.measured) - setpoint;
        let is_blocked = self.blocked_by.as_ref().is_some_and(|it| unit.is_on(it));
        // All of it at the setpoint, and none halfway to that of the heating. A sudden stop would
        // let the smallest difference decide how the room goes on.
        let allowed = OPEN * (1.0 + 2.0 * too_warm / self.least_gap).clamp(0.0, 1.0);
        let wanted = if self.unheated >= self.changeover_time && !is_blocked {
            let proportional = self.gain * too_warm;
            let more = proportional * unit.interval / self.integral_time;
            self.integral = (self.integral + more).clamp(0.0, allowed);
            (proportional + self.integral).clamp(0.0, allowed)
        } else {
            self.integral = 0.0;
            0.0
        };
        let most = self.position + OPEN * unit.interval / self.opening_time;
        self.position = wanted.min(most);
        unit.report_number(&self.valve, self.position);
    }
}
