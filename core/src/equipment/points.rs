//! The points of a piece of equipment, from the description of its type.

use std::time::Duration;

use super::check::percent;
use super::description::{Accuracy, EquipmentType, MovedBy, Point, SafePosition, Sensor};
use crate::model::Id;
use crate::model::equipment::Equipment;
use crate::model::values::{Value, ValueKind, ValueSpec};
use crate::points::{self, Access, Kind, PointSpec, Points};

/// Adds every point of `equipment`. `feels` tells what a sensor feels at first.
pub fn add(
    equipment: &Equipment,
    equipment_type: &EquipmentType,
    feels: impl Fn(&Sensor) -> f64,
    points: &mut Points,
) {
    let offered = |id: &Id| equipment_type.points.iter().find(|it| it.id() == id);
    let mut add = |id: &Id, value: ValueKind, kind: Kind, first: Value| {
        let value = ValueSpec {
            id: id.clone(),
            kind: value,
        };
        let spec = PointSpec::new(value, kind);
        let spec = match offered(id) {
            Some(_) => spec,
            None => spec.inside_only(),
        };
        points.add(equipment.id.clone(), spec, first);
    };

    for sensor in &equipment_type.sensors {
        let first = Value::Number(feels(sensor));
        let kind = Kind::Sensor(sensor_with(&sensor.accuracy));
        add(&sensor.id, sensor.range.kind(), kind, first);
    }
    for actuator in &equipment_type.actuators {
        match &actuator.by {
            MovedBy::Motor(motor) => {
                let writable = matches!(
                    offered(&actuator.id),
                    Some(Point::Actuator { writable: true, .. })
                );
                let motor = points::Actuator {
                    travel_time: Duration::from_secs_f64(motor.travel_time_s),
                    safe_position: match motor.safe_position {
                        SafePosition::Stay => points::SafePosition::Stay,
                        SafePosition::At(position) => {
                            points::SafePosition::At(Value::Number(position))
                        }
                    },
                    position_sensor: motor.position_sensor.as_ref().map(sensor_with),
                    access: if writable {
                        Access::ReadWrite
                    } else {
                        Access::Read
                    },
                };
                let first = Value::Number(0.0);
                add(&actuator.id, percent(), Kind::Actuator(motor), first);
            }
            MovedBy::Hand { setting } => {
                let specs = &equipment_type.settings;
                let spec = specs.iter().find(|it| it.id == *setting);
                let kind = spec.expect("the type is checked").kind.clone();
                let first = equipment.settings[setting].value;
                add(&actuator.id, kind, Kind::Physical, first);
            }
        }
    }
    for point in &equipment_type.points {
        match point {
            Point::Setpoint { id, kind, start } => {
                add(id, kind.clone(), Kind::Setpoint, start.value(equipment));
            }
            Point::Status { id, kind } => {
                let first = match kind {
                    ValueKind::Switch => Value::Switch(false),
                    ValueKind::Number { min, .. } => Value::Number(*min),
                };
                add(id, kind.clone(), Kind::Status, first);
            }
            Point::Sensor { .. } | Point::Actuator { .. } => {}
        }
    }
}

fn sensor_with(accuracy: &Accuracy) -> points::Sensor {
    points::Sensor {
        delay: Duration::from_secs_f64(accuracy.delay_s),
        noise: accuracy.noise,
        offset: accuracy.offset,
        rounding: accuracy.rounding,
    }
}
