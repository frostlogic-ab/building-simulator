//! What the BMS decides: when the unit runs, how warm its supply air is and which pressure its
//! ducts have, how warm the heating water and how cold the cooling water is, and which setpoint
//! each room has.
//!
//! It knows only what was read from the devices, and says what it wants with
//! [`Points::decide`].

pub mod cold_water;
pub mod duct_pressure;
pub mod heating_curve;
pub mod rooms;
pub mod supply_air;

use std::time::SystemTime;

use crate::config::{ControlSettings, PointId, SupplyAirSettings};
use crate::points::{Points, Quality, Value};
use crate::schedule::Period;
use cold_water::ColdWater;
use duct_pressure::{DuctPressure, DuctPressureSettings};
use heating_curve::{CurvePoint, HeatingCurve};
use supply_air::SupplyAir;

/// Runs one air handling unit for its rooms, and their heating and cooling water.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Control {
    supply_air: SupplyAir,
    heating_curve: HeatingCurve,
    duct_pressure: DuctPressure,
    cold_water: ColdWater,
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
        match &settings.cold_water {
            Some(it) => {
                let dew_points = it.dew_points.iter().filter_map(|it| number(points, it));
                let cold = self.cold_water.adjust(dew_points, it);
                for id in [&it.setpoint].into_iter().chain(&it.tell) {
                    decide(points, id, Value::Number(cold));
                }
            }
            None => self.cold_water = ColdWater::default(),
        }
        for switch in &settings.on_when_open {
            decide(points, switch, Value::Switch(period != Period::Closed));
        }
        self.run_unit(&settings.supply_air, now, period, points);
        match &settings.duct_pressure {
            Some(it) => self.run_dampers(it, &settings.supply_air, now, period, points),
            None => self.duct_pressure = DuctPressure::default(),
        }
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

    /// The dampers stand still while the unit does, so what they say then does not count.
    fn run_dampers(
        &mut self,
        it: &DuctPressureSettings,
        unit: &SupplyAirSettings,
        now: SystemTime,
        period: Period,
        points: &mut Points,
    ) {
        let is_on = period != Period::Closed;
        for damper in &it.dampers {
            decide(points, &damper.in_use, Value::Switch(is_on));
        }
        if !is_on || known(points, &unit.unit_running) != Some(Value::Switch(true)) {
            self.duct_pressure.stopped();
            return;
        }
        let Some(current) = number(points, &it.setpoint) else {
            return;
        };
        // Nobody knows if the room of a silent damper gets its air, so it counts as wide open.
        // That costs some electricity, and leaves no room without air.
        let open = it.dampers.iter();
        let open = open.map(|it| number(points, &it.position).unwrap_or(100.0));
        let open = open.fold(0.0, f64::max);
        if let Some(wanted) = self.duct_pressure.adjust(now, open, current, &it.steps) {
            decide(points, &it.setpoint, Value::Number(wanted));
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
