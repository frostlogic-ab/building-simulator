//! The logic inside equipment: fast control and protection, which keep working
//! when the network is gone.
//!
//! A controller is made of functions that work side by side. This file has the one
//! list of their types: what each reads, writes and is tuned with. How they work is
//! in the files below it. A function gets nothing but [`Unit`], so it sees only
//! what is measured and asked for, never a true value.
//!
//! In place of functions, equipment can have a program of your own. What that
//! decided comes in over the [equipment link](crate::link), and is carried out here
//! at the same point of the step. An actuator that no program moves is in its safe
//! position.
//!
//! A controller without power does nothing, and all its motors go to their safe positions.
//! When it starts again it has its setpoints and what is [stored](Logic::restart), and
//! begins anew with everything else.

mod air_curtain;
mod air_demand;
mod cabinet;
mod compressor_protection;
mod compressor_rack;
mod condensation_guard;
mod cooling;
mod cooling_compressor;
mod cooling_thermostat;
mod defrost;
mod fan_control;
mod flow_control;
mod follow;
mod frost_protection;
mod heat_meter;
mod high_pressure;
mod hot_water_temperature;
mod limit_alarm;
mod outdoor_cooler;
mod power_demand;
mod pressure;
mod rack_protection;
mod room_cooling;
mod room_heating;
mod sequence;
mod start_stop;
mod steering;
mod superheat;
mod supply_temperature;
mod temperature_difference;
mod thermostat;
mod water_meter;

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::custom::PartValues;
use super::description::{EquipmentType, Function, MovedBy, Part, Point, Tuning};
use super::electronics::{Electronics, Turn};
use crate::clock::{Moment, STEP};
use crate::link;
use crate::model::equipment::Equipment;
use crate::model::moment::{Keep, Owner, Restoring, SavedMoment};
use crate::model::values::{Quantity, Value, ValueKind};
use crate::model::{Building, Id};
use crate::points::{DevicePoints, PointId, Points, Refused};

/// The most compressors that one function moves. What it remembers of them has room for all, so
/// that a saved moment cannot have fewer than there are.
const MOST_COMPRESSORS: usize = 4;

/// Their roles, and what the function calls the oil and the motor of each.
const COMPRESSORS: [&str; MOST_COMPRESSORS] = [
    "compressor-1",
    "compressor-2",
    "compressor-3",
    "compressor-4",
];
/// Those of another function, for which it waits.
const OTHERS: [&str; MOST_COMPRESSORS] = ["other-1", "other-2", "other-3", "other-4"];
const OILS: [&str; MOST_COMPRESSORS] = ["oil-1", "oil-2", "oil-3", "oil-4"];
const OIL_ALARMS: [&str; MOST_COMPRESSORS] =
    ["oil-alarm-1", "oil-alarm-2", "oil-alarm-3", "oil-alarm-4"];
const MOTORS: [&str; MOST_COMPRESSORS] = ["motor-1", "motor-2", "motor-3", "motor-4"];
const MOTOR_ALARMS: [&str; MOST_COMPRESSORS] = [
    "motor-alarm-1",
    "motor-alarm-2",
    "motor-alarm-3",
    "motor-alarm-4",
];

/// What kind of logic a function is.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FunctionType {
    /// Starts and stops a unit in the right order: the dampers open before the fans
    /// may start, and close when the fans have stopped. Reads: `on`,
    /// `damper-position`, `supply-fan` and, if there is one, `extract-fan`, and
    /// `blocked-by`, an alarm that keeps the unit stopped. Writes: `dampers`, and
    /// `running`, which tells the other functions that the fans may turn. Values:
    /// `open-above` in %, where the dampers count as open, and `stopped-below` in %,
    /// where a fan counts as stopped.
    StartStop,
    /// Sends a setpoint in % on to motors. Reads: `setpoint`, and `only-when`, a
    /// switch without which it asks for 0%. Writes: `first`, and `second` if there
    /// is one.
    Follow,
    /// Runs the supply fan and the extract fan of a unit, both at a fixed speed or each by the
    /// pressure in its duct. Reads: `speed-setpoint` in %; `by-pressure`, a switch that says
    /// which of the two; `pressure-setpoint` in Pa, how far the supply air duct is held above
    /// the outdoors and the extract air duct below it; `supply-pressure` and
    /// `extract-pressure` in Pa; and `only-when`, a switch without which it asks for 0%.
    /// Writes: `supply-fan` and `extract-fan`. Values, all for the pressure: `gain` in %/Pa,
    /// `integral-time` in s, and `lowest-speed` in %.
    FanControl,
    /// Works out how much air a room needs: a smallest flow by its people and its floor while
    /// it is in use, and more by its CO₂ and by its temperature. Reads: `co2` and
    /// `co2-setpoint` in ppm; `temperature`, `cooling-setpoint` and `supply-air` in °C, for
    /// supply air that is warmer than the room cannot cool it; and `in-use`, a switch without
    /// which there is no smallest flow. Writes: `flow-setpoint`, a status in l/s. Values:
    /// `people`, `flow-per-person` in l/s, `floor-area` in m², `flow-per-area` in l/s per m²,
    /// `largest-flow` in l/s, and `co2-band` in ppm and `temperature-band` in K, how far above
    /// its setpoint each one asks for the largest flow.
    AirDemand,
    /// Runs the air curtain over a door. Its fan goes at full speed while the door is open and for
    /// `run-on` after that, and else at `idle-speed`, because it cannot start as fast as someone
    /// walks in. Its air is as warm as `warmest` while the room is no warmer than its setpoint,
    /// and then less and less warm, until it is not heated at all when the room is `band` warmer.
    /// While it stands still, it asks for air as warm as the room.
    /// Reads: `on`, a switch without which it stands still; `door` in %, how far that is open; and
    /// `temperature` and `setpoint` in °C, those of the room. Writes: `fan`, and `air-setpoint`, a
    /// status in °C that a `supply-temperature` can follow. Values: `idle-speed` in %, `run-on` in
    /// s, `warmest` in °C, and `band` in K.
    AirCurtain,
    /// Holds a flow of air with a damper. When no air is asked for, the damper is shut. Reads:
    /// `measured` and `setpoint` in l/s, and `position`, that of the damper in %. Writes:
    /// `damper`, and `signal` if there is one, a status in % that tells where the damper
    /// stands, for motors of other equipment that follow it. Values: `largest-flow` in l/s,
    /// `gain` in % of the way for each % of the largest flow, and `integral-time` in s.
    FlowControl,
    /// Holds a temperature with two motors in sequence. The second one starts when
    /// the first one gives all it can. Reads: `measured` and `setpoint` in °C, and
    /// `only-when`, a switch without which it asks for 0%. Writes: `first` and
    /// `second`, where more gives more heat. Values: `first-gain` and `second-gain`
    /// in %/K, and `integral-time` in s.
    Sequence,
    /// Keeps the water in a coil from freezing. When it gets colder than
    /// `trip-below`, it takes over the motors, and wins over Hand and the network.
    /// It lets go when someone has acknowledged it and the water is warmer than
    /// `release-above`. Reads: `measured` in °C. Writes: `open`, `close`,
    /// `stop-supply-fan`, and `stop-extract-fan` if there is one; `alarm`; and
    /// `acknowledge`, a switch that it sets back when it has seen it. Values:
    /// `trip-below` and `release-above` in °C.
    FrostProtection,
    /// Keeps a compressor from breaking, and wins over Hand and the network. It stops
    /// the compressor at once when the pressure after it is more than `high-above`, and
    /// lets it start again when someone has acknowledged that and the pressure is below
    /// `high-release-below`. It also stops it when the pressure before it has been less
    /// than `low-below` for `low-delay` while it ran, until that is more than
    /// `low-release-above`. A compressor that has started runs for `shortest-run`, at
    /// `lowest-speed` if nobody asks for it, unless a pressure stops it. One that has
    /// stopped rests for `shortest-rest`. It must come after the functions that command
    /// the compressor. Reads: `high-pressure` and `low-pressure` in bar. Writes:
    /// `compressor`; `high-alarm` and `low-alarm`; and `acknowledge`, a switch that it
    /// sets back when it has seen it. Values: `high-above`, `high-release-below`,
    /// `low-below` and `low-release-above` in bar, `low-delay`, `shortest-run` and
    /// `shortest-rest` in s, and `lowest-speed` in %.
    CompressorProtection,
    /// Reports a value that has been out of its limits for some time, and stops
    /// when it has been within them for as long. Reads: `measured`, and
    /// `only-when`, a switch without which there is no alarm. Writes: `alarm`.
    /// Values: `below` and `above`, one or both, in the unit of `measured`, and
    /// `delay` in s.
    LimitAlarm,
    /// Holds a temperature with a heater that is on or off. It turns the heater off
    /// at the setpoint, and on again when it is more than `band` colder. Reads:
    /// `measured` and `setpoint` in °C, and `only-when`, a switch without which the
    /// heater is off. Writes: `heater`. Values: `band` in K.
    Thermostat,
    /// Holds the temperature of heating water with one valve, and shuts it while no
    /// pump takes the heat away. Reads: `measured` and `setpoint` in °C, and `pump`
    /// in %. Writes: `valve`, where more gives more heat. Values: `gain` in %/K,
    /// `integral-time` in s, and `stopped-below` in %, where the pump counts as
    /// stopped.
    SupplyTemperature,
    /// Holds the temperature of hot tap water with one valve, which also moves at once when
    /// people open or shut a tap. It shuts the valve while the water stands still. Reads:
    /// `measured` and `setpoint` in °C; `pump` in %, which keeps the water going round; and
    /// `draw` in l/s, the hot water that people take. Writes: `valve`, where more gives more
    /// heat. Values: `gain` in %/K, `draw-gain` in % for each l/s, `integral-time` in s,
    /// `stopped-below` in %, where the pump counts as stopped, and `least-draw` in l/s, below
    /// which nobody takes any.
    HotWaterTemperature,
    /// Measures heat from a flow of water and how much it cools, and counts it. It
    /// starts again from zero when `energy` is at its largest value. Reads: `flow` in
    /// l/s, and `supply` and `return` in °C. Writes: `heat`, a status in kW, and
    /// `energy`, a status in MWh. Values: `least-flow` in l/s, below which it counts
    /// nothing.
    HeatMeter,
    /// Shows a flow of water, and counts it. It starts again from zero when `volume` is at its
    /// largest value. Reads: `measured`, a flow in l/s. Writes: `flow`, a status in l/min, and
    /// `volume`, a status in m³. Values: `least-flow` in l/s, below which it counts nothing.
    WaterMeter,
    /// Holds the temperature of a room with the valves of its radiators. They belong
    /// to other equipment in the room, whose motors follow the status that it writes.
    /// Reads: `measured` and `setpoint` in °C. Writes: `valve`, a status in %, where
    /// more gives more heat. Values: `gain` in %/K, and `integral-time` in s.
    RoomHeating,
    /// Holds the temperature of a room with the water valves of its chilled beams, which follow
    /// the status that it writes, and never while the room is heated. It cools only when the
    /// heating has been off for `changeover-time`, and stops when the room is halfway to the
    /// setpoint of that. Reads: `measured` and `setpoint` in °C; `heating-setpoint` in °C,
    /// above which the setpoint stays by `least-gap`; `heating` in %, what the heating asks
    /// for; and `blocked-by`, a switch that keeps the valves shut. Writes: `valve`, a status in
    /// %, where more takes more heat. Values: `gain` in %/K; `integral-time`, `changeover-time`
    /// and `opening-time` in s, the last from shut to open; and `least-gap` in K. It must come after the `room-heating`.
    RoomCooling,
    /// Works out the dew point of the air, and warns before water from it settles on a cold
    /// surface: when that is less than `stop-within` warmer than the dew point, or would be with
    /// this water, for the surface is `above-water` warmer than that. The warning ends when both
    /// are `start-beyond` warmer than the dew point, with the coldest that the surface has been
    /// since then. After `retry-after` it is enough that the surface is that warm now. Reads:
    /// `temperature` and `surface` in °C; `humidity` in %; and `water` in °C, if anyone knows how
    /// cold that is. Writes: `dew-point`, a status in °C, and `blocked`, a status that a
    /// `room-cooling` can follow. Values: `stop-within` and `start-beyond` in K; `retry-after` in
    /// s; and, with `water`, `above-water` in K.
    CondensationGuard,
    /// Asks a heater, or whatever else uses electricity in the same way, for a power. Reads:
    /// `setpoint` in kW, and `only-when`, a switch without which it asks for nothing. Writes:
    /// `motor`. Values: `full-power` in kW, what that uses at 100%.
    PowerDemand,
    /// Holds a temperature with one motor that cools, such as a fan. Reads: `measured` and
    /// `setpoint` in °C; `flow` in l/s, if what is cooled can stand still, which stops the
    /// motor; and `only-when`, a switch without which it asks for 0%. Writes: `motor`, where
    /// more gives more cold. Values: `gain` in %/K, `integral-time` in s and, with `flow`,
    /// `least-flow` in l/s, below which it counts as still.
    Cooling,
    /// Holds a temperature with the speed of a compressor that cools. It starts it when
    /// it is more than `start-above` too warm, and stops it when it is more than `stop-below`
    /// too cold although the compressor turns as slowly as it can. Reads: `measured` and
    /// `setpoint` in °C; `speed` in %, that of the compressor; and `only-when`, a switch
    /// without which it stops. Writes: `compressor`; and `cooling`, which is on while it
    /// wants the compressor or that still turns, for the pumps and fans that must run with it.
    /// Values: `start-above` and `stop-below` in K, `lowest-speed` in %, `gain` in %/K, and
    /// `integral-time` in s. A `compressor-protection` belongs behind it.
    CoolingCompressor,
    /// Holds how much warmer the gas leaves an evaporator than it boils there, so that no
    /// liquid reaches the compressor and the whole evaporator is used. Reads: `gas` and
    /// `evaporating` in °C, behind and before the evaporator; `compressor` in %, if the
    /// equipment has one, so that the valve is shut while that stands still; and
    /// `only-when`, a switch without which the valve is shut. Writes: `valve`, the expansion
    /// valve, where more makes the gas colder. Values: `superheat` in K, `gain` in %/K,
    /// `integral-time` in s, `start-opening` in %, where the valve begins; if it must not shut
    /// while it works, `least-opening` in %; and, with `compressor`, `stopped-below` in %,
    /// where that counts as stopped.
    Superheat,
    /// Holds the temperature of a cold room with an evaporator that is on or off, and runs its
    /// fan. It cools when it is more than `band` too warm, and stops at the setpoint. The fan
    /// always runs, except while `blocked-by` is on. After that, it waits until the coil is
    /// `colder-by` colder than the room, for `longest-wait` at most, so that it blows no
    /// warm air and no water into the room. Reads: `measured`, `setpoint` and `coil` in °C;
    /// `only-when`, a switch without which nothing runs; and `blocked-by`, a switch that is
    /// on during a defrost. Writes: `cooling`, a status that a `superheat` can follow, and
    /// `fan`. Values: `band` and `colder-by` in K, and `longest-wait` in s.
    CoolingThermostat,
    /// Melts the frost on an evaporator every `interval` hours, or when someone asks for it. It
    /// heats until the coil is warmer than `end-above`, for `longest` at most, and then lets
    /// the water run off for `drip-time`. Reads: `coil` in °C, and `interval` in h, where 0
    /// is never; and `only-when`, a switch without which it does nothing. Writes: `heater`;
    /// `defrosting`, a status that keeps the cooling off; and `start`, a switch that asks
    /// for a defrost now, and that it sets back when it has seen it. Values: `end-above` in
    /// °C, `longest` and `drip-time` in s.
    Defrost,
    /// Runs a refrigerated cabinet or the cooler of a cold room by itself. It does what
    /// `cooling-thermostat`, `superheat` and `defrost` do together, and more:
    ///
    /// - **Temperature.** It cools when the air is more than `band` too warm, and stops at the
    ///   setpoint. While it cools, the valve holds the superheat.
    /// - **Defrost.** With `defrost-by-need` off, every `defrost-interval` hours, where 0 is
    ///   never. With it on, after the valve has been open for `full-cooling` hours, where half
    ///   open counts half: frost grows only while it cools, and faster the more there is to
    ///   cool. Also when someone asks for it with `start`, but not while there is one. The
    ///   refrigerant rests until the coil is warmer than `end-above`, for `longest` at most.
    ///   Then the water runs off for `drip-time`. With a `heater`, that melts the frost while
    ///   the fan stands still. The fan then starts when the coil is `colder-by` colder than the
    ///   air, after `longest-wait` at most. Without a `heater` the fan goes on, and the air
    ///   melts the frost.
    /// - **Alarms.** `high-alarm` comes when the air has been more than `alarm-above` too warm
    ///   for `alarm-delay`, also when it is switched off. A defrost and the `recovery-time` after
    ///   it do not count. `sensor-alarm` is on while a sensor shows an end of its range, as with
    ///   a broken wire. Without the air sensor it cools as much of the time as before, without
    ///   the coil sensor only the time ends a defrost, and without one of the other two the
    ///   valve stays at `start-opening`.
    ///
    /// Reads: `air`, `setpoint`, `coil`, and `gas` and `evaporating` as for `superheat`, in °C;
    /// `defrost-interval` in h; `defrost-by-need` and `on`, switches; `lights-on`, a switch, if
    /// it has lights or a blind; and `compressor-speed` in %, if it has a compressor of its own.
    /// Writes: `valve` and `fan`; `lights`; `blind`, a night blind that is down while the lights
    /// are off; `heater`; `compressor`; `cooling`; `defrost`, a status without a unit that has
    /// four states: none, melting, dripping, and cooling the coil; `start`, a switch that it
    /// sets back when it has seen it; and `high-alarm` and `sensor-alarm`. Values: `band`,
    /// `colder-by` and `alarm-above` in K; `end-above` in °C; `longest`, `drip-time`,
    /// `longest-wait`, `alarm-delay` and `recovery-time` in s; `full-cooling` in h; those of
    /// `superheat`; and `stopped-below` in % with `compressor-speed`.
    Cabinet,
    /// Holds a pressure with a motor that lowers it: that before a compressor with the
    /// compressor, or that behind it with the fan of the condenser. The motor starts when the
    /// pressure is `start-above` over the setpoint, and stops when it is `stop-below` under
    /// it. Reads: `measured` and `setpoint` in bar, and `only-when`, a switch without which
    /// the motor stands still. Writes: `motor`. Values: `gain` in %/bar, `integral-time` in
    /// s, `lowest-speed` in %, and `start-above` and `stop-below` in bar.
    Pressure,
    /// Holds the pressure before up to four compressors that work side by side. The first one
    /// has a variable speed, and the others are on or off. They start and stop one at a time.
    /// One that a protection or a person has taken over is left out. Reads: `measured` and
    /// `setpoint` in bar; `only-when`, a switch without which all stand still; and `other-1`
    /// to `other-4` in %, compressors of another function, if none may start or stop at the
    /// same time as one of them. Writes:
    /// `compressor-1`, and `compressor-2` to `compressor-4` if there are so many; and
    /// `running`, which is on while one of them turns, and `ready` if there is one, which is on
    /// while one of them turns or can start, for others that give it their gas. Values: `start-above` in bar, how far
    /// the pressure is from the setpoint before another one starts or stops, and `stop-below`,
    /// the same before the last one stops; `first-wait` in s, from when it may work, also
    /// after a power cut, until the first one starts; `wait` in s, from one start or stop to
    /// the next; `lowest-speed` of the first one in %, and `step` in %, how much of its speed
    /// gives as much as one of the others; and `gain` in %/bar and `integral-time` in s. A
    /// `rack-protection` belongs behind it.
    CompressorRack,
    /// Keeps up to four compressors that work side by side from breaking, and wins over Hand
    /// and the network. What `compressor-protection` does for one, it does for all of them
    /// together: `high-pressure` and `low-pressure` stop them all. Too little oil or a hot
    /// motor stops the one that has it, until someone has acknowledged that and it is well
    /// again. It must come after the function that commands them. Reads: `high-pressure` and
    /// `low-pressure` in bar; and for each compressor, if it has the sensors, `oil-1` in %,
    /// the level of its oil, and `motor-1` in °C, how warm its motor is, and so on. Writes:
    /// `compressor-1` and so on; `high-alarm` and `low-alarm`; `oil-alarm-1` and
    /// `motor-alarm-1` and so on, one for each of those sensors; and `acknowledge`, a switch
    /// that it sets back when it has seen it. Values: those of `compressor-protection`, where
    /// `lowest-speed` is that of the first one; `least-oil` in % and `oil-delay` in s; and
    /// `hottest-motor` in °C.
    RackProtection,
    /// Holds the pressure in the outdoor cooler of a plant that can go above the critical point
    /// of its refrigerant, with the valve behind the cooler. The pressure follows the outdoor
    /// temperature: the refrigerant leaves the cooler `warmer-by` warmer than that. The
    /// pressure at which it condenses there, or `slope` times that temperature and `at-zero`,
    /// is the best one, whichever is higher. When the cooler cannot cool so far, the pressure
    /// rises until what leaves it is `colder-by` colder than where it condenses, so that no gas
    /// comes with it. The equipment must have the `receiver`, which says which refrigerant it
    /// is. Reads: `measured` in bar; `outdoor` in °C, and `leaving`, that behind the cooler;
    /// `least-setpoint` in bar, below which it never goes; and `only-when`, a switch without
    /// which the valve is shut. Writes: `valve`, where more lowers the pressure; and `wanted`,
    /// a status in bar with the pressure that it holds. Values: `warmer-by` and `colder-by` in K, `slope` in
    /// bar/K, `at-zero` and `highest` in bar, `least-opening` in %, `gain` in %/bar, and
    /// `integral-time` in s.
    HighPressure,
    /// Holds a temperature with outdoor air and the speed of fans, or as close to it as the air
    /// allows. Reads: `measured`, `outdoor` and `setpoint` in °C. Writes: `motor`. Values:
    /// `warmer-by` in K, how close to the outdoor temperature it tries to come, `gain` in %/K,
    /// and `integral-time` in s.
    OutdoorCooler,
    /// Says when it is worth to let something warm give its heat to something cold, such as a
    /// refrigerant to the rock: from when the one is `start-above` warmer than the other until it
    /// is less than `stop-below` warmer. Reads: `warm` and `cold` in °C; and `only-when`, a
    /// switch without which it is not. Writes: `running`, a status that the `follow` of a pump
    /// can wait for. Values: `start-above` and `stop-below` in K, and `shortest-run` and
    /// `shortest-rest` in s.
    TemperatureDifference,
}

/// What a function calls something that it reads, writes or is tuned with.
pub struct Role<T> {
    pub name: &'static str,
    pub is_required: bool,
    pub needs: T,
}

/// What a function can read in a role.
#[derive(Clone, Copy)]
pub enum Reads {
    Switch,
    /// A number in this unit.
    Number(&'static str),
    AnyNumber,
}

/// What a function can write in a role.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Writes {
    /// Commands a motor.
    Command,
    /// Takes a motor over, from everyone else.
    Protection,
    /// Reports a status that is a switch.
    Report,
    /// Reports a status that is a number in this unit.
    ReportNumber(&'static str),
    /// Reports a status that is a choice between so many states.
    ReportState(usize),
    /// Sets back a setpoint that is a switch.
    TakeBack,
}

/// What a function can be tuned with.
pub enum Tunes {
    Number(ValueKind),
    /// Whatever the role `measured` can be.
    AsMeasured,
}

fn must<T>(name: &'static str, needs: T) -> Role<T> {
    Role {
        name,
        is_required: true,
        needs,
    }
}

fn may<T>(name: &'static str, needs: T) -> Role<T> {
    Role {
        name,
        is_required: false,
        needs,
    }
}

fn number(unit: &str, min: f64, max: f64) -> Tunes {
    Tunes::Number(ValueKind::number(unit, min, max))
}

impl FunctionType {
    /// What it reads only together with one of its values.
    pub fn read_with_value(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Cooling => Some(("flow", "least-flow")),
            Self::Superheat => Some(("compressor", "stopped-below")),
            Self::Cabinet => Some(("compressor-speed", "stopped-below")),
            Self::CondensationGuard => Some(("water", "above-water")),
            _ => None,
        }
    }

    pub fn reads(self) -> Vec<Role<Reads>> {
        use Reads::{AnyNumber, Number, Switch};
        match self {
            Self::StartStop => vec![
                must("on", Switch),
                must("damper-position", Number("%")),
                must("supply-fan", Number("%")),
                may("extract-fan", Number("%")),
                may("blocked-by", Switch),
            ],
            Self::Follow => vec![must("setpoint", Number("%")), may("only-when", Switch)],
            Self::FanControl => vec![
                must("speed-setpoint", Number("%")),
                must("by-pressure", Switch),
                must("pressure-setpoint", Number("Pa")),
                must("supply-pressure", Number("Pa")),
                must("extract-pressure", Number("Pa")),
                may("only-when", Switch),
            ],
            Self::AirDemand => vec![
                must("co2", Number("ppm")),
                must("co2-setpoint", Number("ppm")),
                must("temperature", Number("°C")),
                must("cooling-setpoint", Number("°C")),
                must("supply-air", Number("°C")),
                may("in-use", Switch),
            ],
            Self::AirCurtain => vec![
                must("on", Switch),
                must("door", Number("%")),
                must("temperature", Number("°C")),
                must("setpoint", Number("°C")),
            ],
            Self::FlowControl => vec![
                must("measured", Number("l/s")),
                must("setpoint", Number("l/s")),
                must("position", Number("%")),
            ],
            Self::Sequence | Self::Thermostat => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
                may("only-when", Switch),
            ],
            Self::FrostProtection => vec![must("measured", Number("°C"))],
            Self::CompressorProtection => vec![
                must("high-pressure", Number("bar")),
                must("low-pressure", Number("bar")),
            ],
            Self::LimitAlarm => vec![must("measured", AnyNumber), may("only-when", Switch)],
            Self::SupplyTemperature => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
                must("pump", Number("%")),
            ],
            Self::HotWaterTemperature => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
                must("pump", Number("%")),
                must("draw", Number("l/s")),
            ],
            Self::HeatMeter => vec![
                must("flow", Number("l/s")),
                must("supply", Number("°C")),
                must("return", Number("°C")),
            ],
            Self::WaterMeter => vec![must("measured", Number("l/s"))],
            Self::RoomHeating => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
            ],
            Self::RoomCooling => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
                must("heating-setpoint", Number("°C")),
                must("heating", Number("%")),
                may("blocked-by", Switch),
            ],
            Self::CondensationGuard => vec![
                must("temperature", Number("°C")),
                must("humidity", Number("%")),
                must("surface", Number("°C")),
                may("water", Number("°C")),
            ],
            Self::PowerDemand => vec![must("setpoint", Number("kW")), may("only-when", Switch)],
            Self::Cooling => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
                may("flow", Number("l/s")),
                may("only-when", Switch),
            ],
            Self::CoolingCompressor => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
                must("speed", Number("%")),
                may("only-when", Switch),
            ],
            Self::Superheat => vec![
                must("gas", Number("°C")),
                must("evaporating", Number("°C")),
                may("compressor", Number("%")),
                may("only-when", Switch),
            ],
            Self::CoolingThermostat => vec![
                must("measured", Number("°C")),
                must("setpoint", Number("°C")),
                must("coil", Number("°C")),
                may("only-when", Switch),
                may("blocked-by", Switch),
            ],
            Self::Defrost => vec![
                must("coil", Number("°C")),
                must("interval", Number("h")),
                may("only-when", Switch),
            ],
            Self::Cabinet => vec![
                must("air", Number("°C")),
                must("setpoint", Number("°C")),
                must("coil", Number("°C")),
                must("gas", Number("°C")),
                must("evaporating", Number("°C")),
                must("defrost-interval", Number("h")),
                must("defrost-by-need", Switch),
                must("on", Switch),
                may("lights-on", Switch),
                may("compressor-speed", Number("%")),
            ],
            Self::Pressure => vec![
                must("measured", Number("bar")),
                must("setpoint", Number("bar")),
                may("only-when", Switch),
            ],
            Self::CompressorRack => {
                let mut reads = vec![
                    must("measured", Number("bar")),
                    must("setpoint", Number("bar")),
                    may("only-when", Switch),
                ];
                reads.extend(OTHERS.map(|it| may(it, Number("%"))));
                reads
            }
            Self::RackProtection => {
                let mut reads = vec![
                    must("high-pressure", Number("bar")),
                    must("low-pressure", Number("bar")),
                ];
                reads.extend(OILS.map(|it| may(it, Number("%"))));
                reads.extend(MOTORS.map(|it| may(it, Number("°C"))));
                reads
            }
            Self::HighPressure => vec![
                must("measured", Number("bar")),
                must("outdoor", Number("°C")),
                must("leaving", Number("°C")),
                must("least-setpoint", Number("bar")),
                may("only-when", Switch),
            ],
            Self::OutdoorCooler => vec![
                must("measured", Number("°C")),
                must("outdoor", Number("°C")),
                must("setpoint", Number("°C")),
            ],
            Self::TemperatureDifference => vec![
                must("warm", Number("°C")),
                must("cold", Number("°C")),
                may("only-when", Switch),
            ],
        }
    }

    pub fn writes(self) -> Vec<Role<Writes>> {
        use Writes::{Command, Protection, Report, ReportNumber, ReportState, TakeBack};
        match self {
            Self::StartStop => vec![must("dampers", Command), must("running", Report)],
            Self::Follow => vec![must("first", Command), may("second", Command)],
            Self::FanControl => vec![must("supply-fan", Command), must("extract-fan", Command)],
            Self::AirDemand => vec![must("flow-setpoint", ReportNumber("l/s"))],
            Self::AirCurtain => vec![
                must("fan", Command),
                must("air-setpoint", ReportNumber("°C")),
            ],
            Self::FlowControl => vec![must("damper", Command), may("signal", ReportNumber("%"))],
            Self::Sequence => vec![must("first", Command), must("second", Command)],
            Self::FrostProtection => vec![
                must("open", Protection),
                must("close", Protection),
                must("stop-supply-fan", Protection),
                may("stop-extract-fan", Protection),
                must("alarm", Report),
                must("acknowledge", TakeBack),
            ],
            Self::CompressorProtection => vec![
                must("compressor", Protection),
                must("high-alarm", Report),
                must("low-alarm", Report),
                must("acknowledge", TakeBack),
            ],
            Self::LimitAlarm => vec![must("alarm", Report)],
            Self::Thermostat => vec![must("heater", Command)],
            Self::SupplyTemperature | Self::HotWaterTemperature => vec![must("valve", Command)],
            Self::HeatMeter => vec![
                must("heat", ReportNumber("kW")),
                must("energy", ReportNumber("MWh")),
            ],
            Self::WaterMeter => vec![
                must("flow", ReportNumber("l/min")),
                must("volume", ReportNumber("m³")),
            ],
            Self::RoomHeating | Self::RoomCooling => vec![must("valve", ReportNumber("%"))],
            Self::CondensationGuard => vec![
                must("dew-point", ReportNumber("°C")),
                must("blocked", Report),
            ],
            Self::Cooling | Self::PowerDemand => vec![must("motor", Command)],
            Self::CoolingCompressor => {
                vec![must("compressor", Command), must("cooling", Report)]
            }
            Self::Superheat => vec![must("valve", Command)],
            Self::CoolingThermostat => vec![must("cooling", Report), must("fan", Command)],
            Self::Defrost => vec![
                must("heater", Command),
                must("defrosting", Report),
                must("start", TakeBack),
            ],
            Self::Cabinet => vec![
                must("valve", Command),
                must("fan", Command),
                may("lights", Command),
                may("blind", Command),
                may("heater", Command),
                may("compressor", Command),
                must("cooling", Report),
                must("defrost", ReportState(cabinet::DEFROST_STATES as usize)),
                must("start", TakeBack),
                must("high-alarm", Report),
                must("sensor-alarm", Report),
            ],
            Self::Pressure | Self::OutdoorCooler => vec![must("motor", Command)],
            Self::CompressorRack => {
                let mut writes = compressors(Command);
                writes.extend([must("running", Report), may("ready", Report)]);
                writes
            }
            Self::RackProtection => {
                let mut writes = compressors(Protection);
                writes.extend([
                    must("high-alarm", Report),
                    must("low-alarm", Report),
                    must("acknowledge", TakeBack),
                ]);
                writes.extend(OIL_ALARMS.map(|it| may(it, Report)));
                writes.extend(MOTOR_ALARMS.map(|it| may(it, Report)));
                writes
            }
            Self::HighPressure => vec![must("valve", Command), must("wanted", ReportNumber("bar"))],
            Self::TemperatureDifference => vec![must("running", Report)],
        }
    }

    /// Roles that it has only together: something that it reads or writes, and something that
    /// it writes with that.
    pub fn together(self) -> Vec<(&'static str, &'static str)> {
        let each = |of: [&'static str; 4], with: [&'static str; 4]| of.into_iter().zip(with);
        match self {
            Self::RackProtection => each(OILS, OIL_ALARMS)
                .chain(each(MOTORS, MOTOR_ALARMS))
                .collect(),
            Self::Cabinet => vec![("lights-on", "lights"), ("compressor-speed", "compressor")],
            _ => vec![],
        }
    }

    /// Roles that need another one of what it writes, such as an alarm the compressor that it is
    /// for, and a compressor the one before it.
    pub fn needed_for(self) -> Vec<(&'static str, &'static str)> {
        let before = || (COMPRESSORS.into_iter().skip(1)).zip(COMPRESSORS);
        match self {
            Self::CompressorRack => before().collect(),
            // It follows the same switch.
            Self::Cabinet => vec![("blind", "lights")],
            Self::RackProtection => before()
                .chain(OIL_ALARMS.into_iter().zip(COMPRESSORS))
                .chain(MOTOR_ALARMS.into_iter().zip(COMPRESSORS))
                .collect(),
            _ => vec![],
        }
    }

    pub fn values(self) -> Vec<Role<Tunes>> {
        let gain = || number("%/K", 0.01, 100.0);
        match self {
            Self::StartStop => vec![
                must("open-above", number("%", 1.0, 100.0)),
                must("stopped-below", number("%", 1.0, 100.0)),
            ],
            Self::Follow => vec![],
            Self::FanControl => vec![
                must("gain", number("%/Pa", 0.0001, 100.0)),
                must("integral-time", number("s", 1.0, 86400.0)),
                must("lowest-speed", number("%", 0.0, 100.0)),
            ],
            Self::AirDemand => vec![
                must("people", number("people", 0.0, 100_000.0)),
                must("flow-per-person", number("l/s", 0.0, 1000.0)),
                must("floor-area", number("m²", 0.0, 1_000_000.0)),
                must("flow-per-area", number("l/s per m²", 0.0, 100.0)),
                must("largest-flow", number("l/s", 1.0, 100_000.0)),
                must("co2-band", number("ppm", 1.0, 5000.0)),
                must("temperature-band", number("K", 0.1, 20.0)),
            ],
            Self::AirCurtain => vec![
                must("idle-speed", number("%", 0.0, 100.0)),
                must("run-on", number("s", 0.0, 86400.0)),
                must("warmest", number("°C", 0.0, 80.0)),
                must("band", number("K", 0.1, 20.0)),
            ],
            Self::FlowControl => vec![
                must("largest-flow", number("l/s", 1.0, 100_000.0)),
                must("gain", number("%/%", 0.001, 100.0)),
                must("integral-time", number("s", 1.0, 86400.0)),
            ],
            Self::Sequence => vec![
                must("first-gain", gain()),
                must("second-gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
            ],
            Self::FrostProtection => vec![
                must("trip-below", number("°C", 0.0, 50.0)),
                must("release-above", number("°C", 0.0, 50.0)),
            ],
            Self::CompressorProtection | Self::RackProtection => {
                let bar = || number("bar", -1.0, 200.0);
                let seconds = || number("s", 0.0, 86400.0);
                let mut values = vec![
                    must("high-above", bar()),
                    must("high-release-below", bar()),
                    must("low-below", bar()),
                    must("low-release-above", bar()),
                    must("low-delay", seconds()),
                    must("shortest-run", seconds()),
                    must("shortest-rest", seconds()),
                    must("lowest-speed", number("%", 1.0, 100.0)),
                ];
                if self == Self::RackProtection {
                    values.extend([
                        must("least-oil", number("%", 0.0, 100.0)),
                        must("oil-delay", seconds()),
                        must("hottest-motor", number("°C", 0.0, 300.0)),
                    ]);
                }
                values
            }
            Self::LimitAlarm => vec![
                may("below", Tunes::AsMeasured),
                may("above", Tunes::AsMeasured),
                must("delay", number("s", 0.0, 86400.0)),
            ],
            Self::Thermostat => vec![must("band", number("K", 0.1, 10.0))],
            Self::SupplyTemperature => vec![
                must("gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
                must("stopped-below", number("%", 1.0, 100.0)),
            ],
            Self::HotWaterTemperature => vec![
                must("gain", gain()),
                must("draw-gain", number("%/(l/s)", 0.0, 10_000.0)),
                must("integral-time", number("s", 1.0, 86400.0)),
                must("stopped-below", number("%", 1.0, 100.0)),
                must("least-draw", number("l/s", 0.0001, 100.0)),
            ],
            Self::HeatMeter | Self::WaterMeter => {
                vec![must("least-flow", number("l/s", 0.0, 100.0))]
            }
            Self::RoomHeating => vec![
                must("gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
            ],
            Self::RoomCooling => vec![
                must("gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
                must("least-gap", number("K", 0.1, 20.0)),
                must("changeover-time", number("s", 0.0, 86400.0)),
                must("opening-time", number("s", 1.0, 86400.0)),
            ],
            Self::CondensationGuard => vec![
                must("stop-within", number("K", 0.0, 20.0)),
                must("start-beyond", number("K", 0.0, 20.0)),
                must("retry-after", number("s", 0.0, 86400.0)),
                may("above-water", number("K", 0.0, 20.0)),
            ],
            Self::PowerDemand => vec![must("full-power", number("kW", 0.001, 100_000.0))],
            Self::Cooling => vec![
                must("gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
                may("least-flow", number("l/s", 0.0, 10_000.0)),
            ],
            Self::CoolingCompressor => vec![
                must("start-above", number("K", 0.0, 20.0)),
                must("stop-below", number("K", 0.0, 20.0)),
                must("lowest-speed", number("%", 1.0, 100.0)),
                must("gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
            ],
            Self::Superheat => vec![
                must("superheat", number("K", 0.5, 50.0)),
                must("gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
                must("start-opening", number("%", 0.0, 100.0)),
                may("least-opening", number("%", 0.0, 100.0)),
                may("stopped-below", number("%", 1.0, 100.0)),
            ],
            Self::Cabinet => {
                let seconds = || number("s", 0.0, 86400.0);
                let mut values = Self::Superheat.values();
                values.extend([
                    must("band", number("K", 0.1, 10.0)),
                    must("end-above", number("°C", 0.0, 50.0)),
                    must("longest", number("s", 1.0, 86400.0)),
                    must("drip-time", seconds()),
                    must("full-cooling", number("h", 0.1, 168.0)),
                    must("colder-by", number("K", 0.0, 50.0)),
                    must("longest-wait", seconds()),
                    must("alarm-above", number("K", 0.1, 50.0)),
                    must("alarm-delay", seconds()),
                    must("recovery-time", seconds()),
                ]);
                values
            }
            Self::CoolingThermostat => vec![
                must("band", number("K", 0.1, 10.0)),
                must("colder-by", number("K", 0.0, 50.0)),
                must("longest-wait", number("s", 0.0, 86400.0)),
            ],
            Self::Defrost => vec![
                must("end-above", number("°C", 0.0, 50.0)),
                must("longest", number("s", 1.0, 86400.0)),
                must("drip-time", number("s", 0.0, 86400.0)),
            ],
            Self::Pressure => vec![
                must("gain", number("%/bar", 0.01, 1000.0)),
                must("integral-time", number("s", 1.0, 86400.0)),
                must("lowest-speed", number("%", 1.0, 100.0)),
                must("start-above", number("bar", 0.0, 50.0)),
                must("stop-below", number("bar", 0.0, 50.0)),
            ],
            Self::CompressorRack => vec![
                must("start-above", number("bar", 0.0, 50.0)),
                must("stop-below", number("bar", 0.0, 50.0)),
                must("first-wait", number("s", 0.0, 86400.0)),
                must("wait", number("s", 0.0, 86400.0)),
                must("lowest-speed", number("%", 1.0, 100.0)),
                must("step", number("%", 0.0, 100.0)),
                must("gain", number("%/bar", 0.01, 1000.0)),
                must("integral-time", number("s", 1.0, 86400.0)),
            ],
            Self::HighPressure => vec![
                must("warmer-by", number("K", 0.0, 50.0)),
                must("colder-by", number("K", 0.0, 50.0)),
                must("slope", number("bar/K", 0.0, 20.0)),
                must("at-zero", number("bar", -200.0, 200.0)),
                must("highest", number("bar", 0.0, 140.0)),
                must("least-opening", number("%", 0.0, 100.0)),
                must("gain", number("%/bar", 0.01, 1000.0)),
                must("integral-time", number("s", 1.0, 86400.0)),
            ],
            Self::OutdoorCooler => vec![
                must("warmer-by", number("K", 0.0, 50.0)),
                must("gain", gain()),
                must("integral-time", number("s", 1.0, 86400.0)),
            ],
            Self::TemperatureDifference => vec![
                must("start-above", number("K", 0.0, 50.0)),
                must("stop-below", number("K", 0.0, 50.0)),
                must("shortest-run", number("s", 0.0, 86400.0)),
                must("shortest-rest", number("s", 0.0, 86400.0)),
            ],
        }
    }
}

/// The first one, and up to three more.
fn compressors(needs: Writes) -> Vec<Role<Writes>> {
    let roles = COMPRESSORS.into_iter().enumerate();
    let roles = roles.map(|(index, name)| Role {
        name,
        is_required: index == 0,
        needs,
    });
    roles.collect()
}

/// One function at work. What it remembers from round to round is in a saved moment, see
/// [`Keep`].
trait Logic: Keep + Send {
    /// Starts again after its controller had no power. What a real controller stores stays,
    /// such as a trip that nobody has acknowledged. The rest is as when it was new.
    fn restart(&mut self);

    /// Does one round.
    fn run(&mut self, unit: &mut Unit);
}

/// Makes the logic of a function that has been checked, for this piece of equipment, which has
/// these parts.
fn logic(function: &Function, equipment: &Equipment, body: &[Part]) -> Box<dyn Logic> {
    let function = &function.tuned_for(equipment);
    match function.function_type {
        FunctionType::StartStop => Box::new(start_stop::StartStop::new(function)),
        FunctionType::Follow => Box::new(follow::Follow::new(function)),
        FunctionType::FanControl => Box::new(fan_control::FanControl::new(function)),
        FunctionType::AirDemand => Box::new(air_demand::AirDemand::new(function)),
        FunctionType::AirCurtain => Box::new(air_curtain::AirCurtain::new(function)),
        FunctionType::FlowControl => Box::new(flow_control::FlowControl::new(function)),
        FunctionType::Sequence => Box::new(sequence::Sequence::new(function)),
        FunctionType::FrostProtection => Box::new(frost_protection::FrostProtection::new(function)),
        FunctionType::CompressorProtection => {
            Box::new(compressor_protection::CompressorProtection::new(function))
        }
        FunctionType::LimitAlarm => Box::new(limit_alarm::LimitAlarm::new(function)),
        FunctionType::Thermostat => Box::new(thermostat::Thermostat::new(function)),
        FunctionType::SupplyTemperature => {
            Box::new(supply_temperature::SupplyTemperature::new(function))
        }
        FunctionType::HotWaterTemperature => {
            Box::new(hot_water_temperature::HotWaterTemperature::new(function))
        }
        FunctionType::HeatMeter => Box::new(heat_meter::HeatMeter::new(function)),
        FunctionType::WaterMeter => Box::new(water_meter::WaterMeter::new(function)),
        FunctionType::RoomHeating => Box::new(room_heating::RoomHeating::new(function)),
        FunctionType::RoomCooling => Box::new(room_cooling::RoomCooling::new(function)),
        FunctionType::CondensationGuard => {
            Box::new(condensation_guard::CondensationGuard::new(function))
        }
        FunctionType::PowerDemand => Box::new(power_demand::PowerDemand::new(function)),
        FunctionType::Cooling => Box::new(cooling::Cooling::new(function)),
        FunctionType::CoolingCompressor => {
            Box::new(cooling_compressor::CoolingCompressor::new(function))
        }
        FunctionType::Superheat => Box::new(superheat::Superheat::new(function)),
        FunctionType::CoolingThermostat => {
            Box::new(cooling_thermostat::CoolingThermostat::new(function))
        }
        FunctionType::Defrost => Box::new(defrost::Defrost::new(function)),
        FunctionType::Cabinet => Box::new(cabinet::Cabinet::new(function)),
        FunctionType::Pressure => Box::new(pressure::Pressure::new(function)),
        FunctionType::CompressorRack => Box::new(compressor_rack::CompressorRack::new(function)),
        FunctionType::RackProtection => Box::new(rack_protection::RackProtection::new(function)),
        FunctionType::HighPressure => {
            let refrigerant = body.iter().find_map(|it| it.refrigerant);
            let refrigerant = refrigerant.expect("the type is checked").table();
            Box::new(high_pressure::HighPressure::new(function, refrigerant))
        }
        FunctionType::OutdoorCooler => Box::new(outdoor_cooler::OutdoorCooler::new(function)),
        FunctionType::TemperatureDifference => {
            Box::new(temperature_difference::TemperatureDifference::new(function))
        }
    }
}

/// How a function finds what it was given.
impl Function {
    /// The same function, with each share of a size worked out.
    fn tuned_for(&self, equipment: &Equipment) -> Self {
        let values = self.values.iter().map(|(role, tuning)| {
            let quantity = Quantity {
                value: tuning.value(equipment),
                unit: None,
                source: None,
            };
            (role.clone(), Tuning::Fixed(quantity))
        });
        Self {
            values: values.collect(),
            ..self.clone()
        }
    }

    fn read(&self, role: &str) -> Id {
        self.reads[role].clone()
    }

    fn read_if_any(&self, role: &str) -> Option<Id> {
        self.reads.get(role).cloned()
    }

    fn write(&self, role: &str) -> Id {
        self.writes[role].clone()
    }

    fn write_if_any(&self, role: &str) -> Option<Id> {
        self.writes.get(role).cloned()
    }

    fn value(&self, role: &str) -> f64 {
        self.value_if_any(role).expect("the type is checked")
    }

    fn value_if_any(&self, role: &str) -> Option<f64> {
        match self.values.get(role)? {
            Tuning::Fixed(quantity) => match quantity.value {
                Value::Number(number) => Some(number),
                Value::Switch(_) => unreachable!("the type is checked"),
            },
            Tuning::Share { .. } => unreachable!("it is worked out"),
        }
    }
}

/// The controllers of all equipment in a building.
#[derive(Default)]
pub struct Controllers {
    /// The type of each piece of equipment here, to see whether it is another one after a
    /// change of the building.
    types: BTreeMap<Id, Arc<EquipmentType>>,
    built_in: Vec<Controller>,
    /// By the id of their equipment.
    programs: BTreeMap<Id, Program>,
    wires: Vec<Wire>,
}

/// From the equipment that decides over a motor to that motor, when they are not the
/// same equipment. A room unit moves the valves of radiators like this.
struct Wire {
    /// The status that the motor follows. `None` when nothing in the room has it.
    signal: Option<PointId>,
    motor: PointId,
}

struct Controller {
    equipment: Id,
    /// The number of steps from one round to the next.
    interval: u64,
    functions: Vec<(FunctionType, Box<dyn Logic>)>,
}

impl Controller {
    /// Goes on with what `old` was doing, which has the same functions. Only what they are
    /// tuned with can be different.
    fn take_over(&mut self, old: &Self) {
        for ((_, new), (_, old)) in self.functions.iter_mut().zip(&old.functions) {
            new.restore(&old.save()).expect("the same function");
        }
    }
}

/// Your own program, as the simulation knows it.
#[derive(Default)]
pub struct Program {
    /// Everything that it can move.
    motors: Vec<Id>,
    /// Those of `motors` that it has commanded since it started. The others have
    /// nobody to move them.
    driven: BTreeSet<Id>,
    /// What each setpoint asked for at the end of the last step. The program hears this and
    /// not the value now: others write while the clock stands still, and a run would then
    /// depend on who was first. `None` until it is noted.
    setpoints: Vec<(PointId, Option<Value>)>,
    /// Everything that it can report.
    statuses: BTreeMap<Id, ValueKind>,
    /// Another one when the equipment is taken away and comes back, or when it gets its
    /// power back, for it then starts anew.
    pub life: Arc<()>,
    /// What it asks of each actuator from the next step on.
    commands: Vec<(Id, Value)>,
    /// What it reports in the next step.
    reports: BTreeMap<Id, Value>,
    /// The last that it asked of each part whose physics it calculates.
    parts: BTreeMap<Id, PartValues>,
    /// `None` until the link has said.
    pub status: Option<link::Status>,
    /// Where to ask for a start or a stop. `None` until the link has said.
    pub orders: Option<link::Orders>,
}

/// What a program answers to a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decision {
    /// For actuators, in %.
    pub commands: Vec<(Id, Value)>,
    /// For statuses. What it leaves out stays as it was.
    pub statuses: Vec<(Id, Value)>,
    /// For the parts whose physics it calculates. What it leaves out stays as it was.
    pub parts: BTreeMap<Id, PartValues>,
}

impl Program {
    fn new(equipment: &Id, equipment_type: &EquipmentType) -> Self {
        let actuators = equipment_type.actuators.iter();
        let motors = actuators.filter(|it| matches!(it.by, MovedBy::Motor(_)));
        let mut program = Self {
            motors: motors.map(|it| it.id.clone()).collect(),
            ..Self::default()
        };
        for point in &equipment_type.points {
            match point {
                Point::Setpoint { id, .. } => {
                    let id = PointId::new(equipment.clone(), id.clone());
                    program.setpoints.push((id, None));
                }
                Point::Status { id, kind } => {
                    program.statuses.insert(id.clone(), kind.clone());
                }
                Point::Sensor { .. } | Point::Actuator { .. } => {}
            }
        }
        program
    }

    /// What each setpoint asked for at the end of the last step.
    pub fn setpoints(&self) -> BTreeMap<Id, Value> {
        let setpoints = self.setpoints.iter();
        let noted = setpoints.filter_map(|(id, value)| Some((id.point.clone(), (*value)?)));
        noted.collect()
    }

    /// Whether it works. Equipment with a program that does not is hardware with a dead
    /// controller.
    pub fn is_alive(&self) -> bool {
        self.status.as_ref().is_some_and(|it| it.state.is_alive())
    }

    /// Takes in what the program asks for from the next step on.
    pub fn decide(&mut self, decision: Decision) {
        let Decision {
            commands,
            statuses,
            parts,
        } = decision;
        self.commands = commands;
        // The type may be another one than the program was told of.
        self.commands.retain(|(id, _)| self.motors.contains(id));
        self.reports
            .extend(statuses.into_iter().filter(|(id, value)| {
                let kind = self.statuses.get(id);
                kind.is_some_and(|it| it.problem_with(*value).is_none())
            }));
        for (part, values) in parts {
            self.parts.entry(part).or_default().extend(values);
        }
    }

    /// Takes in how it goes with the program.
    pub fn report(&mut self, status: link::Status, orders: link::Orders) {
        self.status = Some(status);
        self.orders = Some(orders);
        if !self.is_alive() {
            self.forget();
        }
    }

    /// Nobody asks for anything or reports anything any more.
    fn forget(&mut self) {
        self.commands.clear();
        self.reports.clear();
        self.driven.clear();
        self.parts.clear();
    }
}

impl Controllers {
    pub fn new(building: &Building) -> Self {
        let mut controllers = Self::default();
        for equipment in building.equipment() {
            let Some(controller) = &building.type_of(equipment).controller else {
                continue;
            };
            let id = equipment.id.clone();
            let its_type = Arc::clone(&building.types()[&equipment.type_id]);
            controllers.types.insert(id.clone(), Arc::clone(&its_type));
            if controller.program.is_some() {
                let program = Program::new(&id, building.type_of(equipment));
                controllers.programs.insert(id, program);
            } else {
                controllers.built_in.push(Controller {
                    equipment: id,
                    interval: controller.interval_steps(),
                    functions: (controller.functions.iter())
                        .map(|it| (it.function_type, logic(it, equipment, &its_type.body)))
                        .collect(),
                });
            }
        }
        controllers.wires = wires(building);
        controllers
    }

    /// Your own programs, by the id of their equipment.
    pub fn programs(&self) -> &BTreeMap<Id, Program> {
        &self.programs
    }

    /// `None` when there is no such equipment, or no program in it.
    pub fn program_mut(&mut self, equipment: &Id) -> Option<&mut Program> {
        self.programs.get_mut(equipment)
    }

    /// Remembers for the programs what every setpoint asks for, at the end of a step.
    pub(crate) fn note_setpoints(&mut self, points: &Points) {
        let programs = self.programs.values_mut();
        for (id, value) in programs.flat_map(|it| &mut it.setpoints) {
            *value = points.reading_inside(id).and_then(|it| it.commanded);
        }
    }

    /// The same between two steps, only for programs that have come since the last one.
    pub(crate) fn note_new_setpoints(&mut self, points: &Points) {
        let programs = self.programs.values_mut();
        let setpoints = programs.flat_map(|it| &mut it.setpoints);
        for (id, value) in setpoints.filter(|(_, value)| value.is_none()) {
            *value = points.reading_inside(id).and_then(|it| it.commanded);
        }
    }

    /// The controllers after a change of the building. Those that were there go on
    /// with what they were doing, tuned for the sizes that their equipment has now. They are
    /// found by the id of their equipment. Where that is of another type now, they start
    /// anew.
    #[must_use]
    pub fn rebuilt(self, building: &Building) -> Self {
        let mut controllers = Self::new(building);
        let types = controllers.types.clone();
        let is_same = |equipment: &Id| {
            let (new, old) = (types.get(equipment), self.types.get(equipment));
            new.zip(old)
                .is_some_and(|(new, old)| Arc::ptr_eq(new, old) || new.works_like(old))
        };
        for old in self.built_in {
            if !is_same(&old.equipment) {
                continue;
            }
            let mut same = controllers.built_in.iter_mut();
            if let Some(new) = same.find(|it| it.equipment == old.equipment) {
                new.take_over(&old);
            }
        }
        for (equipment, old) in self.programs {
            if let Some(new) = controllers.programs.get_mut(&equipment)
                && is_same(&equipment)
            {
                *new = old;
            }
        }
        controllers
    }

    pub(crate) fn save_in(&self, moment: &mut SavedMoment) {
        for controller in &self.built_in {
            let owner = Owner::Place(&controller.equipment);
            for (index, (kind, function)) in controller.functions.iter().enumerate() {
                moment.put(owner, name_of(index, *kind), &**function);
            }
        }
    }

    /// A program of your own is not in a saved moment, because what it remembers is its own.
    pub(crate) fn restore_from(&mut self, saved: &mut Restoring) {
        for controller in &mut self.built_in {
            let owner = Owner::Place(&controller.equipment);
            for (index, (kind, function)) in controller.functions.iter_mut().enumerate() {
                saved.restore(owner, &name_of(index, *kind), &mut **function);
            }
        }
        for equipment in self.programs.keys() {
            saved.has_program(equipment);
        }
    }

    /// Takes over how it goes with the programs in `old`, which are the same ones. They start
    /// anew here, so the link tells them to forget what was before.
    pub(crate) fn keep_programs_of(&mut self, old: Self) {
        for (equipment, old) in old.programs {
            if let Some(new) = self.programs.get_mut(&equipment) {
                new.status = old.status;
                new.orders = old.orders;
            }
        }
    }

    /// What the program of this equipment asks of a part whose physics it calculates.
    /// `None` when it does not work.
    pub fn asked_of(&self, equipment: &Id, part: &Id) -> Option<&PartValues> {
        self.programs.get(equipment)?.parts.get(part)
    }

    /// Lets every controller do a round whose time it is, before anything moves in
    /// this step. It sees what the sensors measured at the end of the last one, and
    /// what was written since. Those without power, by their `electronics`, do nothing.
    pub fn run(&mut self, now: Moment, points: &mut Points, electronics: &Electronics) {
        for (equipment, work, motors) in electronics.iter() {
            let Some(mut points) = points.device(now, equipment) else {
                continue;
            };
            for motor in motors {
                accepted(motor, points.set_driven(motor.as_str(), work));
            }
            if electronics.turn(equipment) == Some(Turn::Stopped) {
                points.forget_reports();
            }
        }
        for controller in &mut self.built_in {
            let has_started = electronics.turn(&controller.equipment) == Some(Turn::Started);
            if has_started {
                for (_, function) in &mut controller.functions {
                    function.restart();
                }
            }
            // One that has just started must tell its motors at once what to do now.
            let is_time = has_started || now.step().is_multiple_of(controller.interval);
            if !is_time || !electronics.work(&controller.equipment) {
                continue;
            }
            let Some(points) = points.device(now, &controller.equipment) else {
                continue;
            };
            let mut unit = Unit {
                points,
                interval: controller.interval as f64 * STEP.as_secs_f64(),
            };
            for (_, function) in &mut controller.functions {
                function.run(&mut unit);
            }
        }
        for (equipment, program) in &mut self.programs {
            let has_power = electronics.work(equipment);
            if !has_power {
                program.forget();
            }
            if electronics.turn(equipment) == Some(Turn::Started) {
                // The link sees another life, and tells the program to begin anew.
                program.life = Arc::default();
            }
            let Some(mut points) = points.device(now, equipment) else {
                continue;
            };
            for (id, value) in mem::take(&mut program.commands) {
                accepted(&id, points.command(id.as_str(), value));
                program.driven.insert(id);
            }
            for id in &program.motors {
                let is_driven = program.driven.contains(id);
                accepted(id, points.set_driven(id.as_str(), is_driven));
            }
            for (id, value) in mem::take(&mut program.reports) {
                accepted(&id, points.report(id.as_str(), value));
            }
        }
        for Wire { signal, motor } in &self.wires {
            let has_power = |it: &PointId| electronics.work(&it.device);
            // The wire also brings the power for the motor.
            let is_driven = signal.as_ref().is_none_or(has_power) && has_power(motor);
            let sent = signal.as_ref().and_then(|it| {
                let points = points.device(now, &it.device)?;
                points.get(it.point.as_str())?.measured
            });
            // Without a signal, nobody asks for anything.
            let asked = sent.unwrap_or(Value::Number(0.0));
            if let Some(mut points) = points.device(now, &motor.device) {
                accepted(&motor.point, points.command(motor.point.as_str(), asked));
                accepted(
                    &motor.point,
                    points.set_driven(motor.point.as_str(), is_driven),
                );
            }
        }
    }
}

/// Of a function in a saved moment, for example `function 0 start-stop`.
fn name_of(index: usize, kind: FunctionType) -> String {
    let kind = serde_json::to_value(kind).expect("a name");
    format!("function {index} {}", kind.as_str().unwrap_or_default())
}

/// Joins every motor that follows its room with the first equipment there that has
/// the status.
fn wires(building: &Building) -> Vec<Wire> {
    let mut wires = Vec::new();
    for equipment in building.equipment() {
        for actuator in &building.type_of(equipment).actuators {
            let MovedBy::Motor(motor) = &actuator.by else {
                continue;
            };
            let Some(status) = &motor.follows_room else {
                continue;
            };
            let mut others = building.equipment().iter();
            let sender = others.find(|it| {
                it.room.is_some()
                    && it.room == equipment.room
                    && building.type_of(it).can_move_motors(status)
            });
            wires.push(Wire {
                signal: sender.map(|it| PointId::new(it.id.clone(), status.clone())),
                motor: PointId::new(equipment.id.clone(), actuator.id.clone()),
            });
        }
    }
    wires
}

/// All that a function can see and do. The type of the equipment is checked, so
/// every point is there and is of the right kind.
struct Unit<'a> {
    points: DevicePoints<'a>,
    /// The simulated seconds since the last round.
    interval: f64,
}

impl Unit<'_> {
    /// What a sensor, a motor or a status reports, or what a setpoint asks for.
    fn value(&self, id: &Id) -> Value {
        let reading = self.points.get(id.as_str());
        let value = reading.and_then(|it| it.measured.or(it.commanded));
        value.unwrap_or_else(|| unreachable!("{id} has no value"))
    }

    fn number(&self, id: &Id) -> f64 {
        match self.value(id) {
            Value::Number(number) => number,
            Value::Switch(_) => unreachable!("{id} is a switch"),
        }
    }

    fn is_on(&self, id: &Id) -> bool {
        match self.value(id) {
            Value::Switch(is_on) => is_on,
            Value::Number(_) => unreachable!("{id} is a number"),
        }
    }

    /// What Hand or Auto asks a motor for, in %, also while a protection has taken it over.
    fn asked(&self, id: &Id) -> f64 {
        match self.points.asked(id.as_str()) {
            Some(Value::Number(percent)) => percent,
            _ => unreachable!("{id} is not a motor"),
        }
    }

    /// Whether a motor follows this controller now, and neither Hand nor a protection.
    fn is_free(&self, id: &Id) -> bool {
        let reading = self.points.get(id.as_str());
        reading.is_some_and(|it| !it.is_overridden())
    }

    /// Whether a motor is asked to turn.
    fn is_asked(&self, id: &Id) -> bool {
        let reading = self.points.get(id.as_str());
        let asked = reading.and_then(|it| it.commanded.or(it.measured));
        matches!(asked, Some(Value::Number(percent)) if percent > 0.0)
    }

    /// Asks a motor for `percent`. It follows in Auto.
    fn command(&mut self, id: &Id, percent: f64) {
        let done = self.points.command(id.as_str(), Value::Number(percent));
        accepted(id, done);
    }

    /// Takes over a motor, whatever Hand and the network say.
    fn protect(&mut self, id: &Id, percent: f64) {
        let done = self.points.protect(id.as_str(), Value::Number(percent));
        accepted(id, done);
    }

    fn end_protection(&mut self, id: &Id) {
        let done = self.points.end_protection(id.as_str());
        accepted(id, done);
    }

    fn report(&mut self, id: &Id, is_on: bool) {
        let done = self.points.report(id.as_str(), Value::Switch(is_on));
        accepted(id, done);
    }

    /// The range that a number can have.
    fn range(&self, id: &Id) -> (f64, f64) {
        match self.points.get(id.as_str()).map(|it| &it.spec.kind) {
            Some(ValueKind::Number { min, max, .. }) => (*min, *max),
            _ => unreachable!("{id} is not a number"),
        }
    }

    fn largest(&self, id: &Id) -> f64 {
        self.range(id).1
    }

    /// Beyond its range, a status stays at the end of it.
    fn report_number(&mut self, id: &Id, number: f64) {
        let (min, max) = self.range(id);
        let value = Value::Number(number.clamp(min, max));
        let done = self.points.report(id.as_str(), value);
        accepted(id, done);
    }

    /// Sets a switch back that someone has turned on.
    fn take_back(&mut self, id: &Id) {
        let done = self.points.write(id.as_str(), Value::Switch(false));
        accepted(id, done);
    }
}

fn accepted(id: &Id, outcome: Result<(), Refused>) {
    outcome.unwrap_or_else(|refused| unreachable!("{id}: {refused}"));
}
