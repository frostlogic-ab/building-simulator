//! The rules that involve more than one value of an equipment type. A type that
//! passes can be built in any building that gives it values within their ranges,
//! except when its sizes together ask for the impossible.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use garde::Validate;

use super::controller::{FunctionType, Reads, Role, Tunes, Writes};
use super::description::{
    Actuator, Controller, EquipmentType, Function, Given, IN_ROOM, Measures, ModbusServer, Motor,
    MovedBy, OwnServer, Part, Point, SafePosition, Tuning, WATT, share,
};
use super::parts::PartType;
use crate::clock::STEP;
use crate::model::connection::Medium;
use crate::model::tour::names_in;
use crate::model::values::{Value, ValueKind, ValueSpec};
use crate::model::{Id, Problem, check_quantity};
use crate::protocols::Table;

pub fn check(file: &str, equipment: &EquipmentType) -> Vec<Problem> {
    let mut check = Check {
        file,
        it: equipment,
        problems: Vec::new(),
    };
    check.ids();
    check.ranges();
    check.defaults();
    check.versions();
    check.power();
    check.parts();
    check.places();
    check.sensors();
    check.actuators();
    check.points();
    check.network();
    check.controller();
    check.look();
    check.tour();
    check.problems
}

/// About something that a room has to be there for.
const NEEDS_ROOM: &str = "only works in a room, so \"needs_room\" must be true";
/// About a part that does nothing by itself.
const NEEDS_PROGRAM: &str =
    "only a program can say what this part does, so \"controller\" must have a \"program\"";

/// The longest that a serial line can be busy with one request. A BMS would give up first.
const MAX_REQUEST_TIME_MS: f64 = 10_000.0;

struct Check<'a> {
    file: &'a str,
    it: &'a EquipmentType,
    problems: Vec<Problem>,
}

impl<'a> Check<'a> {
    fn report(&mut self, field: impl Into<String>, message: impl Into<String>) {
        let problem = Problem::new(self.file, field, message);
        self.problems.push(problem);
    }

    fn ids(&mut self) {
        let it = self.it;
        self.unique("sizes", "id", it.sizes.iter().map(|it| &it.id));
        self.unique("settings", "id", it.settings.iter().map(|it| &it.id));
        self.unique("versions", "id", it.versions.iter().map(|it| &it.id));
        self.unique("connections", "id", it.connections.iter().map(|it| &it.id));
        self.unique("body", "id", it.body.iter().map(|it| &it.id));
        let functions = it.controller.iter().flat_map(|it| &it.functions);
        self.unique("controller.functions", "id", functions.map(|it| &it.id));

        // Every sensor, actuator, setpoint and status becomes a point.
        self.unique("sensors", "id", it.sensors.iter().map(|it| &it.id));
        let mut seen: BTreeSet<_> = it.sensors.iter().map(|it| &it.id).collect();
        for (index, actuator) in it.actuators.iter().enumerate() {
            if !seen.insert(&actuator.id) {
                self.report(format!("actuators[{index}].id"), used(&actuator.id));
            }
        }
        let mut offered = BTreeSet::new();
        for (index, point) in it.points.iter().enumerate() {
            let id = point.id();
            let is_new = matches!(point, Point::Setpoint { .. } | Point::Status { .. });
            if !offered.insert(id) || (is_new && !seen.insert(id)) {
                self.report(point_field(index, point, "id"), used(id));
            }
        }
    }

    fn unique(&mut self, list: &str, field: &str, ids: impl Iterator<Item = &'a Id>) {
        let mut seen = BTreeSet::new();
        for (index, id) in ids.enumerate() {
            if !seen.insert(id) {
                self.report(format!("{list}[{index}].{field}"), used(id));
            }
        }
    }

    /// A range must have room between its ends.
    fn ranges(&mut self) {
        let it = self.it;
        for (list, specs) in [("sizes", &it.sizes), ("settings", &it.settings)] {
            for (index, spec) in specs.iter().enumerate() {
                self.range(format!("{list}[{index}].kind.number"), &spec.kind);
            }
        }
        for (index, sensor) in it.sensors.iter().enumerate() {
            self.range(format!("sensors[{index}].range"), &sensor.range.kind());
        }
        for (index, point) in it.points.iter().enumerate() {
            if let Point::Setpoint { kind, .. } | Point::Status { kind, .. } = point {
                self.range(point_field(index, point, "kind.number"), kind);
            }
        }
    }

    fn range(&mut self, field: String, kind: &ValueKind) {
        let ValueKind::Number {
            min, max, states, ..
        } = kind
        else {
            return;
        };
        if min >= max {
            self.report(
                format!("{field}.max"),
                format!("must be more than the smallest value, {min}"),
            );
        } else if !states.is_empty() && (*min, *max) != (1.0, states.len() as f64) {
            let count = states.len();
            self.report(
                format!("{field}.states"),
                format!("has {count} states, so min must be 1 and max must be {count}"),
            );
        }
    }

    fn defaults(&mut self) {
        let it = self.it;
        for (list, values, specs) in [
            ("sizes", &it.defaults.sizes, &it.sizes),
            ("settings", &it.defaults.settings, &it.settings),
        ] {
            let field = format!("defaults.{list}");
            let known: Vec<_> = specs.iter().map(|it| it.id.as_str()).collect();
            self.keys(&field, values.keys(), &[], &known);
            for spec in specs {
                if let Some(quantity) = values.get(&spec.id)
                    && let Some((part, text)) = check_quantity(quantity, &spec.kind)
                {
                    self.report(format!("{field}.{}{part}", spec.id), text);
                }
                if it.placeable && !values.contains_key(&spec.id) {
                    let message = "missing, but it must be there because \"placeable\" is true";
                    self.report(format!("{field}.{}", spec.id), message);
                }
            }
        }
    }

    /// What a version says must fit in the same way as the defaults.
    fn versions(&mut self) {
        let it = self.it;
        if !it.versions.is_empty() && !it.placeable {
            let message = "nobody can take them from the library unless \"placeable\" is true";
            self.report("versions", message);
        }
        for (index, version) in it.versions.iter().enumerate() {
            for (list, values, specs) in [
                ("sizes", &version.sizes, &it.sizes),
                ("settings", &version.settings, &it.settings),
            ] {
                let field = format!("versions[{index}].{list}");
                let known: Vec<_> = specs.iter().map(|it| it.id.as_str()).collect();
                self.keys(&field, values.keys(), &[], &known);
                for spec in specs {
                    if let Some(quantity) = values.get(&spec.id)
                        && let Some((part, text)) = check_quantity(quantity, &spec.kind)
                    {
                        self.report(format!("{field}.{}{part}", spec.id), text);
                    }
                }
            }
        }
    }

    /// The electricity must come from somewhere.
    fn power(&mut self) {
        let it = self.it;
        let Some(power) = &it.power else {
            return;
        };
        let ports = it.connections.iter();
        let ports = ports.filter(|it| it.medium == Medium::Electricity);
        let places = ends(it).into_iter();
        let places = places.filter(|it| it.medium == Medium::Electricity);
        let known: BTreeSet<_> = ports
            .map(|it| &it.id)
            .chain(places.map(|it| it.place))
            .collect();
        if !known.contains(&power.from) {
            let message = format!(
                "there is no electricity at a place with the id \"{}\". {}",
                power.from,
                self::known(known.into_iter())
            );
            self.report("power.from", message);
        }
    }

    /// Each part must have exactly the paths and sizes of its type.
    fn parts(&mut self) {
        for (index, part) in self.it.body.iter().enumerate() {
            if part.part_type.needs_room() && !self.it.needs_room {
                self.report(format!("body[{index}].type"), NEEDS_ROOM);
            }
            if part.part_type == PartType::Custom && self.it.program().is_none() {
                self.report(format!("body[{index}].type"), NEEDS_PROGRAM);
            }
            if part.part_type == PartType::DefrostHeater {
                let count = |wanted: PartType| {
                    let parts = self.it.body.iter();
                    parts.filter(|it| it.part_type == wanted).count()
                };
                if (count(PartType::AirEvaporator), count(part.part_type)) != (1, 1) {
                    let message = "melts the frost on the \"air-evaporator\" in the same \
                                   equipment, so there must be exactly one of each";
                    self.report(format!("body[{index}].type"), message);
                }
            }
            if matches!(
                part.part_type,
                PartType::EntranceDoors | PartType::AirCurtain
            ) {
                let count = |wanted: PartType| {
                    let parts = self.it.body.iter();
                    parts.filter(|it| it.part_type == wanted).count()
                };
                if (count(PartType::EntranceDoors), count(part.part_type)) != (1, 1) {
                    let message = "belongs to the \"entrance-doors\" in the same equipment, so \
                                   there must be exactly one of each";
                    self.report(format!("body[{index}].type"), message);
                }
            }
            // Both blow into the room, and nothing else can go on from there.
            if matches!(part.part_type, PartType::ClothDuct | PartType::AirCurtain)
                && let Some(path) = part.paths.get("air").filter(|it| it.to.as_str() != IN_ROOM)
            {
                let message = format!("must be \"{IN_ROOM}\", and not \"{}\"", path.to);
                self.report(format!("body[{index}].paths.air.to"), message);
            }
            let of_case = matches!(
                part.part_type,
                PartType::DisplayCase | PartType::CaseLighting | PartType::NightBlind
            );
            if of_case {
                let count = |wanted: PartType| {
                    let parts = self.it.body.iter();
                    parts.filter(|it| it.part_type == wanted).count()
                };
                if (count(PartType::DisplayCase), count(part.part_type)) != (1, 1) {
                    let message = "belongs to the \"display-case\" in the same equipment, so \
                                   there must be exactly one of each";
                    self.report(format!("body[{index}].type"), message);
                }
            }
            if part.part_type == PartType::GasOutlet {
                let start = |it: &Part| it.paths.values().next().map(|it| it.from.clone());
                let receivers = self.it.body.iter();
                let receivers = receivers.filter(|it| it.part_type == PartType::Receiver);
                if receivers.filter(|it| start(it) == start(part)).count() != 1 {
                    let message = "must be the place where the \"receiver\" that it belongs to \
                                   begins, and exactly one must begin there";
                    self.report(format!("body[{index}].paths.refrigerant.from"), message);
                }
            }
            let paths = part.part_type.paths().iter().map(|(name, _)| *name);
            let (optional, required): (Vec<_>, Vec<_>) =
                paths.partition(|it| part.part_type.is_optional(it));
            let field = format!("body[{index}].paths");
            self.keys(&field, part.paths.keys(), &required, &optional);

            let has_refrigerant = part.part_type == PartType::Receiver;
            let field = format!("body[{index}].refrigerant");
            match part.refrigerant {
                None if has_refrigerant => self.report(field, "missing"),
                Some(_) if !has_refrigerant => self.report(field, "only a receiver has this"),
                _ => {}
            }

            let specs = part.part_type.sizes(&part.paths);
            let names: Vec<_> = specs.iter().map(|it| it.id.as_str()).collect();
            let field = format!("body[{index}].sizes");
            self.keys(&field, part.sizes.keys(), &names, &[]);
            for spec in &specs {
                if let Some(given) = part.sizes.get(&spec.id) {
                    self.given(&format!("{field}.{}", spec.id), given, &spec.kind);
                }
            }
        }
    }

    fn keys<'b>(
        &mut self,
        field: &str,
        ids: impl Iterator<Item = &'b Id>,
        required: &[&str],
        optional: &[&str],
    ) {
        let ids: BTreeSet<_> = ids.map(Id::as_str).collect();
        let known = [required, optional].concat();
        for id in ids.iter().filter(|id| !known.contains(id)) {
            let known = known.join(", ");
            self.report(
                format!("{field}.{id}"),
                format!("not known here. Known: {known}"),
            );
        }
        for id in required.iter().filter(|id| !ids.contains(*id)) {
            self.report(
                format!("{field}.{id}"),
                "missing, but it must be there. Add it",
            );
        }
    }

    /// Whatever a building gives must fit where the value is used.
    fn given(&mut self, field: &str, given: &Given, expected: &ValueKind) {
        let (what, id, specs) = match given {
            Given::Fixed(quantity) => {
                if let Some((part, text)) = check_quantity(quantity, expected) {
                    self.report(format!("{field}{part}"), text);
                }
                return;
            }
            Given::Size(id) => ("size", id, &self.it.sizes),
            Given::Times { size, times, unit } => {
                self.times(field, size, *times, unit, expected);
                return;
            }
            Given::Setting(id) => ("setting", id, &self.it.settings),
        };
        let message = match find(specs, id) {
            None => Some(not_there(what, id, specs)),
            Some(spec) => misfit(&spec.kind, expected).map(|text| format!("\"{id}\" {text}")),
        };
        if let Some(message) = message {
            self.report(format!("{field}.{what}"), message);
        }
    }

    /// The smallest and the largest that so many times a size can be must fit.
    fn times(&mut self, field: &str, size: &Id, times: f64, unit: &str, expected: &ValueKind) {
        if times <= 0.0 {
            self.report(format!("{field}.times"), "must be more than 0");
            return;
        }
        let sizes = &self.it.sizes;
        let message = match find(sizes, size).map(|it| &it.kind) {
            None => Some(not_there("size", size, sizes)),
            Some(ValueKind::Switch) => {
                Some(format!("\"{size}\" is a switch, but this must be a number"))
            }
            Some(ValueKind::Number { min, max, .. }) => {
                let result = ValueKind::number(unit, min * times, max * times);
                misfit(&result, expected).map(|text| format!("{times} times \"{size}\" {text}"))
            }
        };
        if let Some(message) = message {
            self.report(format!("{field}.size"), message);
        }
    }

    /// Air, water, refrigerant and electricity must be able to come to each place and go on
    /// from it.
    fn places(&mut self) {
        let it = self.it;
        let ends = ends(it);
        // The equipment itself takes its electricity there.
        let is_used = |place: &Id| it.power.as_ref().is_some_and(|it| it.from == *place);
        let mut meeting: BTreeMap<&Id, usize> = BTreeMap::new();
        for end in &ends {
            *meeting.entry(end.place).or_default() += 1;
        }
        for (index, part) in it.body.iter().enumerate() {
            for (name, _) in part.paths.iter().filter(|(_, it)| it.from == it.to) {
                self.report(
                    format!("body[{index}].paths.{name}.to"),
                    "the path ends where it starts",
                );
            }
        }
        for end in &ends {
            let connection = it.connections.iter().find(|it| it.id == *end.place);
            let place = end.place;
            if connection.is_none() && place.as_str() == IN_ROOM && end.medium == Medium::Air {
                if !it.needs_room {
                    self.report(end.field(), NEEDS_ROOM);
                }
                continue;
            }
            let other = match connection {
                Some(connection) => Some(connection.medium),
                None => {
                    let part_type = it.body[end.index].part_type;
                    let is_inside = part_type.dead_end() == Some(end.side) || is_used(place);
                    if meeting[place] == 1 && !is_inside {
                        let message = format!(
                            "\"{place}\" is not a connection of the equipment, and no other part meets there. {}",
                            known(
                                ends.iter()
                                    .filter(|it| it.place != place)
                                    .map(|it| it.place)
                            )
                        );
                        self.report(end.field(), message);
                    }
                    let mut before = ends.iter().take_while(|it| it.field() != end.field());
                    before.find(|it| it.place == place).map(|it| it.medium)
                }
            };
            if let Some(other) = other.filter(|it| *it != end.medium) {
                let message = format!(
                    "the path is for {}, but \"{place}\" is for {other}",
                    end.medium
                );
                self.report(end.field(), message);
            }
        }
        for (index, connection) in it.connections.iter().enumerate() {
            let flows = matches!(
                connection.medium,
                Medium::Air | Medium::Water | Medium::Refrigerant
            );
            if flows && !meeting.contains_key(&connection.id) {
                let message = format!("no part of the body meets the {} here", connection.medium);
                self.report(format!("connections[{index}].id"), message);
            }
        }
    }

    fn sensors(&mut self) {
        let it = self.it;
        let (electric, others): (Vec<_>, Vec<_>) = ends(it)
            .into_iter()
            .partition(|it| it.medium == Medium::Electricity);
        let places: BTreeSet<_> = others.into_iter().map(|it| it.place).collect();
        for (index, sensor) in it.sensors.iter().enumerate() {
            let field = format!("sensors[{index}]");
            let is_in_watts =
                matches!(sensor.measures, Measures::Power { .. }) && sensor.range.unit == WATT;
            if let Some(unit) = sensor.measures.unit()
                && sensor.range.unit != unit
                && !is_in_watts
            {
                self.report(
                    format!("{field}.range.unit"),
                    format!("the unit must be \"{unit}\""),
                );
            }
            if let Some(setting) = &sensor.broken_when {
                let field = format!("{field}.broken_when");
                self.given(&field, &Given::Setting(setting.clone()), &ValueKind::Switch);
            }
            match &sensor.measures {
                Measures::Temperature { place } if !places.contains(place) => self.report(
                    format!("{field}.measures.temperature.place"),
                    format!(
                        "no air, water or refrigerant passes a place with the id \"{place}\". {}",
                        known(places.iter().copied())
                    ),
                ),
                Measures::Temperature { .. } => {}
                Measures::RefrigerantPressure { place } => {
                    let mut ends = ends(it).into_iter();
                    if !ends.any(|it| it.place == place && it.medium == Medium::Refrigerant) {
                        self.report(
                            format!("{field}.measures.refrigerant-pressure.place"),
                            format!("no refrigerant passes a place with the id \"{place}\""),
                        );
                    }
                }
                Measures::WaterPressure { place } => {
                    let mut ends = ends(it).into_iter();
                    if !ends.any(|it| it.place == place && it.medium == Medium::Water) {
                        self.report(
                            format!("{field}.measures.water-pressure.place"),
                            format!("no water passes a place with the id \"{place}\""),
                        );
                    }
                }
                Measures::AirPressure { place } => {
                    let mut ends = ends(it).into_iter();
                    if !ends.any(|it| it.place == place && it.medium == Medium::Air) {
                        self.report(
                            format!("{field}.measures.air-pressure.place"),
                            format!("no air passes a place with the id \"{place}\""),
                        );
                    }
                }
                Measures::AirFlow { part, path } => {
                    let field = format!("{field}.measures.air-flow");
                    self.path(&field, part, path, Medium::Air);
                }
                Measures::WaterFlow { part, path } => {
                    let field = format!("{field}.measures.water-flow");
                    self.path(&field, part, path, Medium::Water);
                }
                Measures::PressureDrop { part, path } => {
                    let field = format!("{field}.measures.pressure-drop");
                    self.path(&field, part, path, Medium::Air);
                }
                Measures::RoomTemperature
                | Measures::RoomCo2
                | Measures::RoomHumidity
                | Measures::ChilledSurfaceTemperature
                | Measures::GoodsTemperature
                | Measures::RoomDoors
                    if !it.needs_room =>
                {
                    self.report(format!("{field}.measures"), NEEDS_ROOM);
                }
                Measures::RoomTemperature
                | Measures::RoomCo2
                | Measures::RoomHumidity
                | Measures::ChilledSurfaceTemperature
                | Measures::GoodsTemperature
                | Measures::RoomDoors
                | Measures::OutdoorTemperature
                | Measures::OutdoorHumidity
                | Measures::WindSpeed
                | Measures::Sun => {}
                Measures::Setting { id } => {
                    let setting = Given::Setting(id.clone());
                    let field = format!("{field}.measures");
                    self.given(&field, &setting, &sensor.range.kind());
                }
                Measures::SurfaceTemperature { part } | Measures::HeatToRoom { part } => {
                    let (quantity, expected) = match &sensor.measures {
                        Measures::HeatToRoom { .. } => (
                            "heat-to-room",
                            "a radiator, a ceiling panel or a chilled beam",
                        ),
                        _ => (
                            "surface-temperature",
                            "a radiator, a ceiling panel, a chilled beam, or an evaporator or a condenser in air",
                        ),
                    };
                    let is_surface = quantity == "surface-temperature";
                    let message = match self.part(part).map(|it| it.part_type) {
                        None => self.no_part(part),
                        Some(it) if it.is_warmed_by_water() => continue,
                        Some(PartType::ChilledBeam) => continue,
                        Some(PartType::AirEvaporator | PartType::AirCondenser) if is_surface => {
                            continue;
                        }
                        Some(_) => format!("\"{part}\" is not {expected}"),
                    };
                    self.report(format!("{field}.measures.{quantity}.part"), message);
                }
                Measures::TankTemperature {
                    part,
                    height_percent,
                } => {
                    let field = format!("{field}.measures.tank-temperature");
                    let fit = [PartType::LayeredTank];
                    self.measured_part(&field, part, &fit, "a tank with layers");
                    if !(0.0..=100.0).contains(height_percent) {
                        let message = "must be from 0, the bottom, to 100, the top";
                        self.report(format!("{field}.height_percent"), message);
                    }
                }
                Measures::RockTemperature { part } => {
                    let field = format!("{field}.measures.rock-temperature");
                    self.measured_part(
                        &field,
                        part,
                        &[PartType::Boreholes],
                        "a field of boreholes",
                    );
                }
                Measures::CaseGoodsTemperature { part } | Measures::CaseDoors { part } => {
                    let quantity = match &sensor.measures {
                        Measures::CaseDoors { .. } => "case-doors",
                        _ => "case-goods-temperature",
                    };
                    let field = format!("{field}.measures.{quantity}");
                    self.measured_part(&field, part, &[PartType::DisplayCase], "a display case");
                }
                Measures::EntranceDoors { part } => {
                    let field = format!("{field}.measures.entrance-doors");
                    let fit = [PartType::EntranceDoors];
                    self.measured_part(&field, part, &fit, "the doors of an entrance");
                }
                Measures::Power { part } => {
                    const FIT: [PartType; 5] = [
                        PartType::Fan,
                        PartType::ElectricHeater,
                        PartType::Compressor,
                        PartType::Custom,
                        PartType::ElectricityMeter,
                    ];
                    let expected = "a fan, an electric heater or a compressor, nor an electricity meter \
                                    or a custom part";
                    self.measured_part(&format!("{field}.measures.power"), part, &FIT, expected);
                }
                Measures::Current { part, .. } => {
                    const FIT: [PartType; 2] = [PartType::Breaker, PartType::ElectricityMeter];
                    let expected = "a breaker or an electricity meter";
                    self.measured_part(&format!("{field}.measures.current"), part, &FIT, expected);
                }
                Measures::Energy { part } => {
                    let fit = [PartType::ElectricityMeter];
                    let expected = "an electricity meter";
                    self.measured_part(&format!("{field}.measures.energy"), part, &fit, expected);
                    if sensor.range.min != 0.0 {
                        let message = "must be 0, because the meter starts there";
                        self.report(format!("{field}.range.min"), message);
                    }
                }
                Measures::Voltage { place, .. } => {
                    if !electric.iter().any(|it| it.place == place) {
                        let known = known(electric.iter().map(|it| it.place));
                        self.report(
                            format!("{field}.measures.voltage.place"),
                            format!(
                                "no electricity passes a place with the id \"{place}\". {known}"
                            ),
                        );
                    }
                }
            }
        }
    }

    /// Only some parts have what a sensor measures there.
    fn measured_part(&mut self, field: &str, part: &Id, fit: &[PartType], expected: &str) {
        let message = match self.part(part).map(|it| it.part_type) {
            None => self.no_part(part),
            Some(it) if fit.contains(&it) => return,
            Some(_) => format!("\"{part}\" is not {expected}"),
        };
        self.report(format!("{field}.part"), message);
    }

    fn path(&mut self, field: &str, part: &Id, path: &Id, medium: Medium) {
        let Some(found) = self.part(part) else {
            self.report(format!("{field}.part"), self.no_part(part));
            return;
        };
        let mut paths = found.part_type.paths().iter();
        let is_known = paths.any(|(name, it)| *name == path.as_str() && *it == medium);
        let is_left_out =
            found.part_type.is_optional(path.as_str()) && !found.paths.contains_key(path);
        if !is_known || is_left_out {
            self.report(
                format!("{field}.path"),
                format!("\"{part}\" has no path \"{path}\" for {medium}"),
            );
        }
    }

    /// Everything that can move must be moved, and by one actuator.
    fn actuators(&mut self) {
        let it = self.it;
        let mut moved = BTreeSet::new();
        for (index, Actuator { moves, by, .. }) in it.actuators.iter().enumerate() {
            for (place, id) in moves.iter().enumerate() {
                let message = match self.part(id) {
                    None => Some(self.no_part(id)),
                    Some(part) if !part.part_type.is_moved() => {
                        Some(format!("\"{id}\" has nothing that moves"))
                    }
                    Some(_) if !moved.insert(id) => {
                        Some(format!("\"{id}\" is already moved by an actuator"))
                    }
                    Some(_) => None,
                };
                if let Some(message) = message {
                    self.report(format!("actuators[{index}].moves[{place}]"), message);
                }
            }
            let is_breaker = |id: &Id| {
                let part = self.part(id);
                part.is_some_and(|it| it.part_type == PartType::Breaker)
            };
            if moves.iter().any(is_breaker) && !self.is_switched_by_hand(by) {
                let message = "a breaker is switched by a hand, with a setting that is a switch";
                self.report(format!("actuators[{index}].by"), message);
            }
            if let MovedBy::Motor(motor) = by {
                self.motor(&format!("actuators[{index}].by.motor"), motor);
            }
            if let MovedBy::Hand { setting } = by {
                let field = format!("actuators[{index}].by.hand.setting");
                let fits = match find(&it.settings, setting).map(|it| &it.kind) {
                    None => Err(format!(
                        "there is no setting with the id \"{setting}\". {}",
                        known(it.settings.iter().map(|it| &it.id))
                    )),
                    Some(ValueKind::Switch) => Ok(()),
                    Some(kind) => misfit(kind, &percent()).map_or(Ok(()), |text| {
                        Err(format!("\"{setting}\" {text}, unless it is a switch"))
                    }),
                };
                if let Err(message) = fits {
                    self.report(field, message);
                }
            }
        }
        for (index, part) in it.body.iter().enumerate() {
            if part.part_type.is_moved() && !moved.contains(&part.id) {
                let message = format!("no actuator moves \"{}\"", part.id);
                self.report(format!("body[{index}].id"), message);
            }
        }
    }

    fn is_switched_by_hand(&self, by: &MovedBy) -> bool {
        let MovedBy::Hand { setting } = by else {
            return false;
        };
        // One that does not exist is reported on its own.
        find(&self.it.settings, setting).is_none_or(|it| it.kind == ValueKind::Switch)
    }

    fn motor(&mut self, field: &str, motor: &Motor) {
        if let Err(report) = motor.validate() {
            for (path, error) in report.iter() {
                self.report(format!("{field}.{path}"), error.message());
            }
        }
        if let SafePosition::At(position) = motor.safe_position
            && let Some(message) = percent().problem_with(Value::Number(position))
        {
            self.report(format!("{field}.safe_position.at"), message);
        }
        if motor.follows_room.is_some() {
            let field = format!("{field}.follows_room");
            if !self.it.needs_room {
                self.report(field, NEEDS_ROOM);
            } else if self.it.program().is_some() {
                self.report(
                    field,
                    "the program moves all motors, so none can follow the room",
                );
            }
        }
    }

    fn points(&mut self) {
        let it = self.it;
        for (index, point) in it.points.iter().enumerate() {
            let message = match point {
                Point::Sensor { id } => (!it.sensors.iter().any(|it| it.id == *id)).then(|| {
                    format!(
                        "there is no sensor with the id \"{id}\". {}",
                        known(it.sensors.iter().map(|it| &it.id))
                    )
                }),
                Point::Actuator { id, .. } => match it.actuators.iter().find(|it| it.id == *id) {
                    None => Some(format!(
                        "there is no actuator with the id \"{id}\". {}",
                        known(it.actuators.iter().map(|it| &it.id))
                    )),
                    Some(actuator) if matches!(actuator.by, MovedBy::Hand { .. }) => Some(format!(
                        "\"{id}\" is moved by hand, which the network cannot see"
                    )),
                    Some(_)
                        if matches!(point, Point::Actuator { writable: true, .. })
                            && self.follows_room(id) =>
                    {
                        Some(format!(
                            "\"{id}\" follows the room, so \"writable\" must be false"
                        ))
                    }
                    Some(_) => None,
                },
                Point::Setpoint { kind, start, .. } => {
                    self.given(&point_field(index, point, "start"), start, kind);
                    None
                }
                Point::Status { .. } => None,
            };
            if let Some(message) = message {
                self.report(point_field(index, point, "id"), message);
            }
        }
    }

    /// Whoever reads the address list must be able to trust it, because the simulator
    /// cannot see what the server of a program really has.
    fn network(&mut self) {
        let it = self.it;
        if let Some(gateway) = it.network.gateway() {
            let kind = ValueKind::number("ms", 0.0, MAX_REQUEST_TIME_MS);
            let field = "network.modbus-gateway.request_time";
            self.given(field, &gateway.request_time, &kind);
            if !it.points.is_empty() {
                let message = "must be empty, because a gateway only passes on requests to the \
                               devices behind it";
                self.report("points", message);
            }
        }
        let Some(server) = it.network.own() else {
            return;
        };
        if it.program().is_none() {
            let message = "only a program can answer on the network by itself, so \"controller\" \
                           must have a \"program\"";
            self.report("network.own", message);
        }
        if !it.points.is_empty() {
            let message = "must be empty, because the program answers on the network. List what it \
                           offers in \"network\"";
            self.report("points", message);
        }
        match server {
            OwnServer::ModbusTcp(server) => self.modbus_server(server),
        }
    }

    fn modbus_server(&mut self, server: &'a ModbusServer) {
        const FIELD: &str = "network.own.modbus-tcp";
        if *server.address.ip() != Ipv4Addr::LOCALHOST || server.address.port() == 0 {
            let message = "must be a port on this computer, such as \"127.0.0.1:5101\"";
            self.report(format!("{FIELD}.address"), message);
        }
        let list = format!("{FIELD}.points");
        if server.points.is_empty() {
            self.report(&list, "must have at least one point");
        }
        self.unique(&list, "id", server.points.iter().map(|it| &it.id));
        let mut used = BTreeSet::new();
        for (index, point) in server.points.iter().enumerate() {
            let field = format!("{list}[{index}]");
            if !used.insert((point.table == Table::Holding, point.address)) {
                let message = format!(
                    "the {} register {} is already used by another point",
                    point.table, point.address
                );
                self.report(format!("{field}.address"), message);
            }
            if point.writable && point.table == Table::Input {
                let message = "an input register can only be read. Use \"holding\" for the table";
                self.report(format!("{field}.writable"), message);
            }
            self.range(format!("{field}.kind.number"), &point.kind);
            let scale = point.scale;
            let message = match &point.kind {
                _ if !(scale.is_finite() && scale > 0.0) => Some("must be more than 0".to_owned()),
                ValueKind::Switch => {
                    (scale != 1.0).then(|| "a switch is 0 or 1, so it has no scale".to_owned())
                }
                ValueKind::Number { min, max, .. } => {
                    let fits = |value: &f64| {
                        let register = (value / scale).round();
                        (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&register)
                    };
                    (!fits(min) || !fits(max)).then(|| {
                        format!("{min} to {max} does not fit in 16 bits with a sign at this scale")
                    })
                }
            };
            if let Some(message) = message {
                self.report(format!("{field}.scale"), message);
            }
        }
    }

    /// A controller sees no true value and no hand valve, and cannot move what a
    /// sensor shows.
    fn controller(&mut self) {
        let it = self.it;
        let Some(controller) = &it.controller else {
            return;
        };
        self.program(controller);
        if (controller.interval_s / STEP.as_secs_f64()).fract() != 0.0 {
            self.report(
                "controller.interval_s",
                "must be a whole number of steps of 0.5 s",
            );
        }
        let motors = it.actuators.iter();
        let motors = motors.filter(|it| matches!(it.by, MovedBy::Motor(_)));
        let mut writable: BTreeSet<_> = motors.map(|it| &it.id).collect();
        let own = it.points.iter();
        let own = own.filter(|it| matches!(it, Point::Setpoint { .. } | Point::Status { .. }));
        writable.extend(own.map(Point::id));
        let mut readable = writable.clone();
        readable.extend(it.sensors.iter().map(|it| &it.id));

        for (index, function) in controller.functions.iter().enumerate() {
            for (field, ids, known, what) in [
                (
                    "reads",
                    &function.reads,
                    &readable,
                    "sensor, motor, setpoint or status",
                ),
                (
                    "writes",
                    &function.writes,
                    &writable,
                    "motor, setpoint or status",
                ),
            ] {
                for (role, id) in ids.iter().filter(|(_, id)| !known.contains(id)) {
                    self.report(
                        format!("controller.functions[{index}].{field}.{role}"),
                        format!(
                            "there is no {what} with the id \"{id}\". {}",
                            self::known(known.iter().copied())
                        ),
                    );
                }
            }
        }

        let mut written = BTreeSet::new();
        for (index, function) in controller.functions.iter().enumerate() {
            let field = format!("controller.functions[{index}]");
            self.reads(&format!("{field}.reads"), function);
            self.writes(&format!("{field}.writes"), function, &mut written);
            self.go_together(&field, function);
            self.tuning(&format!("{field}.values"), function);
        }
    }

    /// A program takes the place of all functions, and is told only what is
    /// measured and asked for.
    fn program(&mut self, controller: &Controller) {
        let Some(program) = &controller.program else {
            if controller.functions.is_empty() {
                self.report("controller", "must have \"functions\" or a \"program\"");
            }
            return;
        };
        if !controller.functions.is_empty() {
            self.report(
                "controller.functions",
                "must be left out, because the program takes their place",
            );
        }
        if let Some(command) = &program.command
            && command.first().is_none_or(String::is_empty)
        {
            self.report("controller.program.command", "must name a program");
        }
        if let Some(limit) = program.time_limit_s
            && !(0.1..=3600.0).contains(&limit)
        {
            self.report(
                "controller.program.time_limit_s",
                "must be from 0.1 to 3600 seconds",
            );
        }
    }

    fn roles<T>(&mut self, field: &str, ids: impl Iterator<Item = &'a Id>, roles: &[Role<T>]) {
        let names = |is_required| {
            let roles = roles.iter().filter(move |it| it.is_required == is_required);
            roles.map(|it| it.name).collect::<Vec<_>>()
        };
        self.keys(field, ids, &names(true), &names(false));
    }

    fn reads(&mut self, field: &str, function: &'a Function) {
        let roles = function.function_type.reads();
        self.roles(field, function.reads.keys(), &roles);
        for role in roles {
            let Some(id) = function.reads.get(role.name) else {
                continue;
            };
            let Some(kind) = self.kind_of(id) else {
                continue;
            };
            let message = match (role.needs, &kind) {
                _ if self.cannot_tell(id) => {
                    Some("has no position sensor, so nothing knows where it is".to_owned())
                }
                (Reads::Switch, _) => misfit(&kind, &ValueKind::Switch),
                (Reads::Number(expected), ValueKind::Number { unit, .. }) => (unit != expected)
                    .then(|| format!("is in {unit}, but this must be in {expected}")),
                (Reads::Number(_) | Reads::AnyNumber, ValueKind::Switch) => {
                    Some("is a switch, but this must be a number".to_owned())
                }
                (Reads::AnyNumber, ValueKind::Number { .. }) => None,
            };
            // A motor can follow no more than its own range.
            let message = message.or_else(|| {
                let is_followed = function.function_type == FunctionType::Follow;
                (is_followed && role.name == "setpoint")
                    .then(|| misfit(&kind, &percent()))
                    .flatten()
            });
            if let Some(message) = message {
                self.report(
                    format!("{field}.{}", role.name),
                    format!("\"{id}\" {message}"),
                );
            }
        }
    }

    /// Some roles do nothing without another one.
    fn go_together(&mut self, field: &str, function: &'a Function) {
        for (read, write) in function.function_type.together() {
            if function.reads.contains_key(read) != function.writes.contains_key(write) {
                let message = format!("\"{read}\" and \"{write}\" only work together");
                self.report(format!("{field}.writes.{write}"), message);
            }
        }
        for (write, needed) in function.function_type.needed_for() {
            if function.writes.contains_key(write) && !function.writes.contains_key(needed) {
                let message = format!("only works together with \"{needed}\"");
                self.report(format!("{field}.writes.{write}"), message);
            }
        }
        if function.function_type == FunctionType::HighPressure
            && !(self.it.body.iter()).any(|it| it.part_type == PartType::Receiver)
        {
            let message = "must know the refrigerant, so the body must have the \"receiver\"";
            self.report(format!("{field}.type"), message);
        }
    }

    /// Two functions may not write the same thing, or one would undo the other. A
    /// protection may take over what another function commands.
    fn writes(
        &mut self,
        field: &str,
        function: &'a Function,
        written: &mut BTreeSet<(Writes, &'a Id)>,
    ) {
        let roles = function.function_type.writes();
        self.roles(field, function.writes.keys(), &roles);
        for role in roles {
            let Some(id) = function.writes.get(role.name) else {
                continue;
            };
            let points = &self.it.points;
            let is_switch = |id: &Id| matches!(self.kind_of(id), Some(ValueKind::Switch));
            let is_status = |id: &Id| {
                let mut points = points.iter();
                points.any(|it| matches!(it, Point::Status { id: it, .. } if it == id))
            };
            let (fits, what) = match role.needs {
                Writes::Command | Writes::Protection => (self.is_motor(id), "a motor".to_owned()),
                Writes::Report => (
                    is_switch(id) && is_status(id),
                    "a status that is a switch".to_owned(),
                ),
                Writes::ReportNumber(expected) => (
                    is_status(id)
                        && matches!(self.kind_of(id), Some(ValueKind::Number { unit, max, .. }) if unit == expected && max > 0.0),
                    format!("a status in {expected} that can be above zero"),
                ),
                Writes::ReportState(count) => (
                    is_status(id)
                        && self
                            .kind_of(id)
                            .is_some_and(|it| it.states().len() == count),
                    format!("a status with {count} states"),
                ),
                Writes::TakeBack => (
                    is_switch(id)
                        && points
                            .iter()
                            .any(|it| matches!(it, Point::Setpoint { id: it, .. } if it == id)),
                    "a setpoint that is a switch".to_owned(),
                ),
            };
            let message = if self.kind_of(id).is_none() {
                // Reported already.
                None
            } else if !fits {
                Some(format!("\"{id}\" must be {what}"))
            } else if role.needs == Writes::Command && self.follows_room(id) {
                Some(format!("\"{id}\" already follows the room"))
            } else if !written.insert((role.needs, id)) {
                Some(format!("\"{id}\" is already written by a function"))
            } else {
                None
            };
            if let Some(message) = message {
                self.report(format!("{field}.{}", role.name), message);
            }
        }
    }

    fn tuning(&mut self, field: &str, function: &'a Function) {
        let roles = function.function_type.values();
        self.roles(field, function.values.keys(), &roles);
        for role in roles {
            let kind = match role.needs {
                Tunes::Number(kind) => Some(kind),
                Tunes::AsMeasured => {
                    let measured = function.reads.get("measured");
                    measured.and_then(|it| self.kind_of(it))
                }
            };
            if let (Some(tuning), Some(kind)) = (function.values.get(role.name), kind) {
                self.tuned(&format!("{field}.{}", role.name), tuning, &kind);
            }
        }
        if let Some((read, value)) = function.function_type.read_with_value() {
            let is_read = function.reads.contains_key(read);
            if is_read != function.values.contains_key(value) {
                let message = format!("\"{read}\" and \"{value}\" only work together");
                self.report(format!("{field}.{value}"), message);
            }
        }
        // The second must be more than the first, or there is nothing between them.
        let pairs: &[_] = match function.function_type {
            FunctionType::FrostProtection => &[("trip-below", "release-above")],
            FunctionType::CompressorProtection | FunctionType::RackProtection => &[
                ("high-release-below", "high-above"),
                ("low-below", "low-release-above"),
            ],
            FunctionType::LimitAlarm => &[("below", "above")],
            FunctionType::CondensationGuard => &[("stop-within", "start-beyond")],
            FunctionType::StartStop
            | FunctionType::Follow
            | FunctionType::FanControl
            | FunctionType::AirDemand
            | FunctionType::AirCurtain
            | FunctionType::FlowControl
            | FunctionType::Sequence
            | FunctionType::Thermostat
            | FunctionType::SupplyTemperature
            | FunctionType::HotWaterTemperature
            | FunctionType::HeatMeter
            | FunctionType::WaterMeter
            | FunctionType::RoomHeating
            | FunctionType::RoomCooling
            | FunctionType::PowerDemand
            | FunctionType::Cooling
            | FunctionType::CoolingCompressor
            | FunctionType::Superheat
            | FunctionType::CoolingThermostat
            | FunctionType::Defrost
            | FunctionType::Cabinet
            | FunctionType::Pressure
            | FunctionType::CompressorRack
            | FunctionType::HighPressure
            | FunctionType::OutdoorCooler => &[],
            FunctionType::TemperatureDifference => &[("stop-below", "start-above")],
        };
        for (low, high) in pairs {
            match (function.values.get(*low), function.values.get(*high)) {
                (Some(less), Some(more)) => {
                    if let Some(message) = self.not_more(more, low, less) {
                        self.report(format!("{field}.{high}"), message);
                    }
                }
                (None, None) if function.function_type == FunctionType::LimitAlarm => {
                    self.report(field, "must have \"below\", \"above\" or both");
                }
                _ => {}
            }
        }
    }

    /// Whatever size a building gives, the value must fit where it is used.
    fn tuned(&mut self, field: &str, tuning: &Tuning, expected: &ValueKind) {
        let (size, percent) = match tuning {
            Tuning::Fixed(quantity) => {
                if let Some((part, text)) = check_quantity(quantity, expected) {
                    self.report(format!("{field}{part}"), text);
                }
                return;
            }
            Tuning::Share { size, percent, .. } => (size, *percent),
        };
        if percent <= 0.0 {
            self.report(format!("{field}.percent"), "must be more than 0");
            return;
        }
        let sizes = &self.it.sizes;
        let message = match find(sizes, size) {
            None => Some(not_there("size", size, sizes)),
            Some(spec) => misfit(&share_of(&spec.kind, percent), expected)
                .map(|text| format!("{percent}% of \"{size}\" {text}")),
        };
        if let Some(message) = message {
            self.report(format!("{field}.size"), message);
        }
    }

    /// Why `more` is not always more than `less`, which has the name `low`. `None` when it
    /// is, or when one of them has a mistake of its own.
    fn not_more(&self, more: &Tuning, low: &str, less: &Tuning) -> Option<String> {
        if let (Tuning::Fixed(more), Tuning::Fixed(less)) = (more, less) {
            return match (more.value, less.value) {
                (Value::Number(more), Value::Number(less)) if more <= less => {
                    Some(format!("must be more than {less}"))
                }
                _ => None,
            };
        }
        let (smallest, largest) = self.range_of(more)?;
        let (low_smallest, low_largest) = self.range_of(less)?;
        let pairs = match (more, less) {
            // Both follow the same size, so they are at the same end of it.
            (Tuning::Share { size, .. }, Tuning::Share { size: other, .. }) if size == other => {
                vec![(smallest, low_smallest), (largest, low_largest)]
            }
            _ => vec![(smallest, low_largest)],
        };
        let (more, less) = pairs.into_iter().find(|(more, less)| more <= less)?;
        Some(format!(
            "must be more than \"{low}\" for every size that a building can give, but it can be \
             {more} when \"{low}\" is {less}"
        ))
    }

    /// The smallest and largest that it can be. `None` when it is not a number, or has a
    /// mistake.
    fn range_of(&self, tuning: &Tuning) -> Option<(f64, f64)> {
        match tuning {
            Tuning::Fixed(quantity) => match quantity.value {
                Value::Number(number) => Some((number, number)),
                Value::Switch(_) => None,
            },
            Tuning::Share { size, percent, .. } => {
                match share_of(&find(&self.it.sizes, size)?.kind, *percent) {
                    ValueKind::Number { min, max, .. } if *percent > 0.0 => Some((min, max)),
                    _ => None,
                }
            }
        }
    }

    /// What a controller can read or write there. `None` when it cannot.
    fn kind_of(&self, id: &Id) -> Option<ValueKind> {
        if let Some(sensor) = self.it.sensors.iter().find(|it| it.id == *id) {
            return Some(sensor.range.kind());
        }
        if self.is_motor(id) {
            return Some(percent());
        }
        self.it.points.iter().find_map(|point| match point {
            Point::Setpoint { id: it, kind, .. } | Point::Status { id: it, kind } if it == id => {
                Some(kind.clone())
            }
            _ => None,
        })
    }

    fn motor_of(&self, id: &Id) -> Option<&'a Motor> {
        let actuator = self.it.actuators.iter().find(|it| it.id == *id)?;
        match &actuator.by {
            MovedBy::Motor(motor) => Some(motor),
            MovedBy::Hand { .. } => None,
        }
    }

    fn is_motor(&self, id: &Id) -> bool {
        self.motor_of(id).is_some()
    }

    /// Whether it is a motor that other equipment in the room decides over.
    fn follows_room(&self, id: &Id) -> bool {
        self.motor_of(id)
            .is_some_and(|it| it.follows_room.is_some())
    }

    /// Whether it is a motor that does not know where it is.
    fn cannot_tell(&self, id: &Id) -> bool {
        self.motor_of(id)
            .is_some_and(|it| it.position_sensor.is_none())
    }

    fn look(&mut self) {
        let it = self.it;
        if let Some(size) = &it.look.width_from {
            let spec = it.sizes.iter().find(|it| it.id == *size);
            let is_length = |kind: &ValueKind| match kind {
                ValueKind::Number { unit, min, .. } => unit == "m" && *min >= 0.01,
                ValueKind::Switch => false,
            };
            if !spec.is_some_and(|it| is_length(&it.kind)) {
                let message = format!(
                    "\"{size}\" must be one of the \"sizes\", with the unit \"m\" and a \"min\" of at least 0.01"
                );
                self.report("look.width_from", message);
            }
        }
        if it.look.below_ceiling_m.is_some() && it.look.above_floor_m > 0.0 {
            let message = "it hangs from the ceiling with \"below_ceiling_m\", so leave this out";
            self.report("look.above_floor_m", message);
        }
        for (index, shape) in self.it.look.shapes.iter().enumerate() {
            if let Some(part) = &shape.part
                && self.part(part).is_none()
            {
                self.report(format!("look.shapes[{index}].part"), self.no_part(part));
            }
        }
    }

    /// Everything that a tour shows must be there, and each number in it must be a live one.
    fn tour(&mut self) {
        let it = self.it;
        for (index, stop) in it.tour.iter().enumerate() {
            for (at, part) in stop.parts.iter().enumerate() {
                if self.part(part).is_none() {
                    self.report(format!("tour[{index}].parts[{at}]"), self.no_part(part));
                }
            }
            let field = format!("tour[{index}].text");
            let Some(names) = names_in(&stop.text) else {
                self.report(field, "a brace has no other one that belongs to it");
                continue;
            };
            for name in names {
                if !it.points.iter().any(|it| it.id().as_str() == name) {
                    let points = known(it.points.iter().map(Point::id));
                    let message = format!("there is no point with the id \"{name}\". {points}");
                    self.report(field.clone(), message);
                }
            }
        }
    }

    fn part(&self, id: &Id) -> Option<&'a Part> {
        self.it.body.iter().find(|it| it.id == *id)
    }

    fn no_part(&self, id: &Id) -> String {
        let parts = known(self.it.body.iter().map(|it| &it.id));
        format!("there is no part with the id \"{id}\". {parts}")
    }
}

/// Where a path of a part starts or ends.
struct PathEnd<'a> {
    /// The place of the part in the body.
    index: usize,
    path: &'a str,
    side: &'static str,
    place: &'a Id,
    medium: Medium,
}

impl PathEnd<'_> {
    fn field(&self) -> String {
        let Self {
            index, path, side, ..
        } = self;
        format!("body[{index}].paths.{path}.{side}")
    }
}

/// Both ends of every path that a part has and should have.
fn ends(equipment: &EquipmentType) -> Vec<PathEnd<'_>> {
    let mut ends = Vec::new();
    for (index, part) in equipment.body.iter().enumerate() {
        for (path, medium) in part.part_type.paths() {
            let Some(it) = part.paths.get(*path) else {
                continue;
            };
            ends.extend(
                [("from", &it.from), ("to", &it.to)].map(|(side, place)| PathEnd {
                    index,
                    path,
                    side,
                    place,
                    medium: *medium,
                }),
            );
        }
    }
    ends
}

/// What an actuator and a hand valve can be asked for.
pub fn percent() -> ValueKind {
    ValueKind::number("%", 0.0, 100.0)
}

/// Why not every value of the kind `given` fits where `expected` is needed.
fn misfit(given: &ValueKind, expected: &ValueKind) -> Option<String> {
    match (given, expected) {
        (ValueKind::Switch, ValueKind::Switch) => None,
        (ValueKind::Number { .. }, ValueKind::Switch) => {
            Some("is a number, but this must be a switch".to_owned())
        }
        (ValueKind::Switch, ValueKind::Number { unit, .. }) => {
            Some(format!("is a switch, but this must be a number in {unit}"))
        }
        (
            ValueKind::Number { unit, min, max, .. },
            ValueKind::Number {
                unit: expected_unit,
                min: smallest,
                max: largest,
                ..
            },
        ) => {
            if unit != expected_unit {
                Some(format!("is in {unit}, but this must be in {expected_unit}"))
            } else if min < smallest || max > largest {
                Some(format!(
                    "can be from {min} to {max} {unit}, but this must be from {smallest} to {largest} {unit}"
                ))
            } else {
                None
            }
        }
    }
}

fn find<'a>(specs: &'a [ValueSpec], id: &Id) -> Option<&'a ValueSpec> {
    specs.iter().find(|it| it.id == *id)
}

fn not_there(what: &str, id: &Id, specs: &[ValueSpec]) -> String {
    let known = known(specs.iter().map(|it| &it.id));
    format!("there is no {what} with the id \"{id}\". {known}")
}

/// What so many percent of a size of this kind can be.
fn share_of(kind: &ValueKind, percent: f64) -> ValueKind {
    match kind {
        ValueKind::Number { unit, min, max, .. } => {
            ValueKind::number(unit, share(*min, percent), share(*max, percent))
        }
        ValueKind::Switch => ValueKind::Switch,
    }
}

fn point_field(index: usize, point: &Point, field: &str) -> String {
    let kind = match point {
        Point::Sensor { .. } => "sensor",
        Point::Actuator { .. } => "actuator",
        Point::Setpoint { .. } => "setpoint",
        Point::Status { .. } => "status",
    };
    format!("points[{index}].{kind}.{field}")
}

fn used(id: &Id) -> String {
    format!("the id \"{id}\" is already used. Give it another one")
}

/// What can be written instead of an id that nobody knows.
fn known<'a>(ids: impl Iterator<Item = &'a Id>) -> String {
    let ids: BTreeSet<_> = ids.map(Id::as_str).collect();
    if ids.is_empty() {
        return "There are none yet".to_owned();
    }
    let ids: Vec<_> = ids.into_iter().collect();
    format!("Use one of these: {}", ids.join(", "))
}
