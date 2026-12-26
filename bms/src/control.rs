//! What the BMS decides: when the unit runs and how warm its supply air is, how warm the
//! heating water and how cold the cooling water is, and which setpoint each room has.
//!
//! It knows only what was read from the devices, and says what it wants with
//! [`Points::decide`].

pub mod heating_curve;
pub mod rooms;
pub mod supply_air;

use std::time::SystemTime;

use crate::config::{ControlSettings, PointId, SupplyAirSettings};
use crate::points::{Points, Quality, Value};
use crate::schedule::Period;
use heating_curve::{CurvePoint, HeatingCurve};
use supply_air::SupplyAir;

/// Runs one air handling unit for its rooms, and their heating and cooling water.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Control {
    supply_air: SupplyAir,
    heating_curve: HeatingCurve,
}

impl Control {
    /// Decides once, on what was read last. `now` only has to go on evenly, and
    /// `period` is what the schedule says. The setpoints of the rooms follow the clock
    /// alone: see [`rooms::run`].
    pub fn run(
        &mut self,
        settings: &ControlSettings,
        now: SystemTime,
        period: Period,
        points: &mut Points,
    ) {
        match &settings.heating_curve {
            Some(it) => self.heating_curve.run(it, now, points),
            None => self.heating_curve = HeatingCurve::default(),
        }
        if let Some(it) = &settings.cold_water {
            decide(points, &it.setpoint, Value::Number(it.cold));
        }
        self.run_unit(&settings.supply_air, now, period, points);
    }

    /// Where on the heating curve the BMS is, once it knows.
    pub fn place_on_curve(&self) -> Option<CurvePoint> {
        self.heating_curve.place()
    }

    fn run_unit(
        &mut self,
        it: &SupplyAirSettings,
        now: SystemTime,
        period: Period,
        points: &mut Points,
    ) {
        let is_on = period != Period::Closed;
        decide(points, &it.unit_on, Value::Switch(is_on));

        // The unit starts slowly, and its own protection can stop it. What the room
        // does then says nothing about the supply air.
        let current = number(points, &it.supply_air_setpoint);
        if !is_on || known(points, &it.unit_running) != Some(Value::Switch(true)) {
            self.supply_air.stopped(current);
            return;
        }
        // One supply air goes to all rooms. The one that is most too warm decides,
        // because the radiators can warm the others and nothing else can cool it.
        let missing = it.rooms.iter().filter_map(|room| {
            let measured = number(points, &room.temperature)?;
            Some(number(points, &room.setpoint)? + it.warmer_by - measured)
        });
        let missing = missing.min_by(f64::total_cmp);
        let (Some(current), Some(missing)) = (current, missing) else {
            self.supply_air.blind();
            return;
        };
        let adjusted = self.supply_air.adjust(now, missing, current, &it.limits);
        if let Some(adjusted) = adjusted {
            decide(points, &it.supply_air_setpoint, Value::Number(adjusted));
        }
    }
}

fn decide(points: &mut Points, id: &PointId, value: Value) {
    let decided = points.decide(&id.device, &id.point, value);
    decided.expect("the points and limits are checked when the settings are read");
}

/// The last value, unless the device is silent.
fn known(points: &Points, id: &PointId) -> Option<Value> {
    let point = points.point(&id.device, &id.point)?;
    let is_online = point.quality() == Quality::Online;
    point.last().filter(|_| is_online).map(|it| it.value)
}

fn number(points: &Points, id: &PointId) -> Option<f64> {
    match known(points, id)? {
        Value::Number(number) => Some(number),
        Value::Switch(_) => None,
    }
}
