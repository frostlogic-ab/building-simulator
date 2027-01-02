use super::{Logic, Unit};
use crate::equipment::description::Function;
use crate::model::Id;
use crate::model::moment::keep;

/// Runs the fan of an air curtain by its door, and decides how warm its air is by its room.
pub struct AirCurtain {
    on: Id,
    door: Id,
    temperature: Id,
    setpoint: Id,
    fan: Id,
    air_setpoint: Id,
    idle_speed: f64,
    run_on: f64,
    warmest: f64,
    band: f64,
    /// For how long the fan still goes at full speed, in s.
    left: f64,
}

impl AirCurtain {
    pub fn new(function: &Function) -> Self {
        Self {
            on: function.read("on"),
            door: function.read("door"),
            temperature: function.read("temperature"),
            setpoint: function.read("setpoint"),
            fan: function.write("fan"),
            air_setpoint: function.write("air-setpoint"),
            idle_speed: function.value("idle-speed"),
            run_on: function.value("run-on"),
            warmest: function.value("warmest"),
            band: function.value("band"),
            left: 0.0,
        }
    }
}

keep!(AirCurtain: left);

impl Logic for AirCurtain {
    fn restart(&mut self) {
        self.left = 0.0;
    }

    fn run(&mut self, unit: &mut Unit) {
        let is_open = unit.number(&self.door) > 0.0;
        self.left = if is_open {
            self.run_on
        } else {
            (self.left - unit.interval).max(0.0)
        };
        let is_on = unit.is_on(&self.on);
        let speed = if !is_on {
            0.0
        } else if is_open || self.left > 0.0 {
            100.0
        } else {
            self.idle_speed
        };
        unit.command(&self.fan, speed);

        let room = unit.number(&self.temperature);
        let too_warm = (room - unit.number(&self.setpoint)) / self.band;
        // Nobody waits for warm air while it stands still.
        let share = if is_on {
            1.0 - too_warm.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let warmer = share * (self.warmest - room).max(0.0);
        unit.report_number(&self.air_setpoint, room + warmer);
    }
}
