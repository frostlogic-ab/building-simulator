use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Open, in %.
const OPEN: f64 = 100.0;

/// Holds the temperature of a room with the valves of its radiators.
///
/// It is a PI controller. What it adds up stays between shut and open, so little is
/// left to unwind when the room has been too cold or too warm for a long time.
pub struct RoomHeating {
    measured: Id,
    setpoint: Id,
    valve: Id,
    gain: f64,
    integral_time: f64,
    /// What it has added up, in %.
    integral: f64,
}

impl RoomHeating {
    pub fn new(function: &Function) -> Self {
        Self {
            measured: function.read("measured"),
            setpoint: function.read("setpoint"),
            valve: function.write("valve"),
            gain: function.value("gain"),
            integral_time: function.value("integral-time"),
            integral: 0.0,
        }
    }
}

keep!(RoomHeating: integral);

impl Logic for RoomHeating {
    fn restart(&mut self) {
        self.integral = 0.0;
    }

    fn run(&mut self, unit: &mut Unit) {
        let missing = unit.number(&self.setpoint) - unit.number(&self.measured);
        let proportional = self.gain * missing;
        let more = proportional * unit.interval / self.integral_time;
        self.integral = (self.integral + more).clamp(0.0, OPEN);
        let position = (proportional + self.integral).clamp(0.0, OPEN);
        unit.report_number(&self.valve, position);
    }
}
