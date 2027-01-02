//! The messages between the core and a client, as JSON. This is the one
//! definition of them: [`super::typescript`] makes the types of the app from it.
//!
//! After the handshake the core sends one [`ServerMessage::Model`], and then a
//! [`ServerMessage::State`] about 20 times a second. The client sends a
//! [`ClientMessage`] whenever it wants, and gets one answer to each.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::clock::{Mode, Speed};
use crate::equipment::description::{ProtocolName, Timing};
use crate::equipment::{CaseState, CoilState};
use crate::link::{self, LinkMessage, ProgramState, Status, Wrong};
use crate::model::connection::{Connection, Direction, End, Medium};
use crate::model::construction::{Construction, WindowType};
use crate::model::equipment::Equipment;
use crate::model::exterior::{Shell, Surroundings};
use crate::model::film::Film;
use crate::model::joining;
use crate::model::occupancy::Hours;
use crate::model::room::{Position, Room, Stairs};
use crate::model::template::{Chosen, OptionKind, Template};
use crate::model::tour::Tours;
use crate::model::values::{Value, ValueKind, Values as Settings};
use crate::model::weather::RealWeather;
use crate::model::{Building, Id, Problem};
use crate::outdoors::Outdoors;
use crate::physics::electric_network;
use crate::physics::media::{AIR_DENSITY, WATER_DENSITY};
use crate::physics::network::Passing;
use crate::physics::refrigerant::{BranchId, Circuit, Phase, Place};
use crate::physics::weather;
use crate::points::{
    Access, Activity, Commands, Decider, Kind, PointId, PointSpec, Priority, Values, What, Written,
};
use crate::protocols::{AddressList, NetworkInterface, NotServed};

/// What a client sends: one command.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
pub struct ClientMessage {
    /// Chosen by the client. The answer has the same one.
    pub id: u32,
    pub command: Command,
}

/// What a client can ask for.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Command {
    /// Sets how the clock moves.
    SetMode {
        mode: ClockMode,
    },
    /// Writes to a point as anyone on the network can. An actuator in Hand
    /// remembers the value, and follows it when it is back in Auto.
    Write {
        point: PointId,
        value: Value,
    },
    /// Puts an actuator in Hand. It stays at the value until it is back in Auto.
    SetHand {
        point: PointId,
        value: Value,
    },
    /// Puts an actuator back in Auto.
    SetAuto {
        point: PointId,
    },
    /// Puts several actuators in Hand at the same value, for example both fans of a
    /// unit: all of them, or none when one is refused. It is undone as one change.
    SetHandAll {
        points: Vec<PointId>,
        value: Value,
    },
    /// Puts several actuators back in Auto, in the same way.
    SetAutoAll {
        points: Vec<PointId>,
    },
    /// Changes something that only a hand can, for example a hand valve or the outdoor
    /// temperature. The network can neither do this nor undo it. An outdoor temperature
    /// that is set like this wins over the real weather, until `follow-weather`.
    ChangePhysically {
        point: PointId,
        value: Value,
    },
    /// Gives the building real weather from now on. The outdoor temperature moves there
    /// during ten simulated minutes. If there was real weather already, a temperature that
    /// is set by hand stays, until `follow-weather`.
    UseWeather {
        /// One of the `weather_years` in the model.
        year: Id,
        /// The day of that year that has the weather of today. Without it, the day with the
        /// same date.
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<NaiveDate>,
    },
    /// Lets go of the outdoor temperature that was set by hand, so that it follows the real
    /// weather again. That has gone on in the meantime.
    FollowWeather,
    /// Gives equipment other sizes, for example a larger fan. Sizes that are not here
    /// stay as they are.
    Resize {
        equipment: Id,
        sizes: BTreeMap<Id, Value>,
    },
    /// Changes a setting. A setpoint that starts at it gets the same value.
    ChangeSetting {
        equipment: Id,
        setting: Id,
        value: Value,
    },
    /// Takes equipment from the library, with its connections. It gets the defaults of its
    /// type for the sizes and settings that it lacks. It does nothing until everything that
    /// it needs is connected, for example with `connect-to`.
    Add {
        equipment: Box<Equipment>,
        connections: Vec<Connection>,
    },
    /// Puts another size or type in the place of equipment. It keeps the id, the name, the
    /// connections that fit and what else is the same in both.
    Replace {
        equipment: Id,
        /// The id of a type in the library.
        with: Id,
        /// Those that are not here stay as they are, or get the default of another type.
        sizes: BTreeMap<Id, Value>,
    },
    /// Puts equipment in another place. It keeps its connections and its state, and its
    /// pipes and ducts are laid again. Like equipment that is added, it is refused where it
    /// would stand in a wall or outside its room.
    Move {
        equipment: Id,
        /// The id of the room it then stands in. Without one it stands outside the
        /// modelled rooms.
        #[serde(skip_serializing_if = "Option::is_none")]
        room: Option<Id>,
        position: Position,
        rotation_deg: f64,
    },
    /// Takes equipment away, together with its connections.
    Remove {
        equipment: Id,
    },
    Connect {
        connection: Box<Connection>,
    },
    Disconnect {
        connection: Id,
    },
    /// Connects ports of equipment, by their ids, and lays the pipes and ducts. This takes
    /// the place of what was connected to them.
    ConnectTo {
        equipment: Id,
        ends: BTreeMap<Id, End>,
    },
    /// Asks what each port of a piece of equipment can be connected to. The answer is
    /// `connection-points`.
    FindConnectionPoints {
        equipment: Id,
    },
    /// Takes back your last change that is not taken back yet. It is refused when there
    /// is none, which `can_undo` in the state says.
    Undo,
    /// Gives the building other shots for the film view, in place of all that it has. They are
    /// saved with the building. They only show it, so `undo` does not take them back.
    SetFilm {
        film: Film,
    },
    /// Keeps the complete state of the run now, with the building, so that
    /// `return-to-moment` can put it back. It takes the place of one that was kept before.
    /// Until then, whatever saves the building or its state saves what is kept here. It is
    /// refused while the run is recorded, because time cannot go back in a recording. When the
    /// client leaves, the run goes back by itself, and goes on in real time.
    KeepMoment,
    /// Puts everything back as it was at the kept moment: the building, its state, the time,
    /// the activity list and what can be undone. The next state then has `went_back`. The
    /// mode of the clock stays, and so do the shots of the film view. A recording that was
    /// started since ends. It is refused when no moment is kept.
    ReturnToMoment {
        /// Whether to keep the moment, to go back to it once more.
        keep: bool,
    },
    /// Saves the building in the folder that it was opened from. Files that have not
    /// changed are left alone. The state of the run is not in them, see `save-moment`.
    Save,
    /// Saves the building in another folder, which must be new or empty. `save` then
    /// saves it there too. Other files that belong to it, such as the project of the BMS,
    /// stay where they are.
    SaveAs {
        /// The complete path.
        folder: String,
    },
    /// Saves the complete state of the run now, so that it can go on from there later.
    /// `bsim-core serve --moment` opens it. A file that is there already is replaced.
    SaveMoment {
        /// The complete path.
        file: String,
    },
    /// Asks which templates there are: complete buildings that can be copied. The answer is
    /// `templates`.
    ListTemplates,
    /// Makes a building of its own from a template. It is not opened, because another
    /// building is another run. The answer is `template-copied`.
    CopyTemplate {
        /// The `id` in the list.
        template: Id,
        /// The complete path of the folder for the building, which must be new or empty.
        folder: String,
        /// What was chosen, by the ids of the options. One that is not here keeps its
        /// default.
        #[serde(default)]
        options: BTreeMap<Id, Chosen>,
    },
    /// Saves the building as a template of your own, with the state of the run now. A copy
    /// goes on from there. The setup of the BMS is as it is in the folder of the building.
    SaveAsTemplate {
        /// What it is called in the list. There must be no such template yet.
        name: String,
    },
    /// Starts the program of a piece of equipment, and ends it first if it still runs.
    /// It is refused when no person has allowed that program. The local API cannot
    /// allow one: that is asked outside it.
    StartProgram {
        equipment: Id,
    },
    /// Ends the program of a piece of equipment, or answers the question about it with
    /// no.
    StopProgram {
        equipment: Id,
    },
    /// Ends the program of a piece of equipment, and waits for one that a person starts,
    /// for example from a debugger. `port` in the state says where it must connect. A
    /// building that runs in step stands still until then. `start-program` lets the
    /// simulator start it again.
    WaitForProgram {
        equipment: Id,
    },
    /// Sets whether the building waits for a program in each round, until the building is
    /// closed. The program goes on as it is, and its `equipment.json` stays.
    SetProgramTiming {
        equipment: Id,
        timing: Timing,
    },
    /// Lets a device speak a protocol on the network, or not any more. The building keeps it.
    /// It is refused for a device with a server of its own.
    SetProtocol {
        equipment: Id,
        protocol: ProtocolName,
        on: bool,
    },
    /// Lets others on the local network connect to the devices, until the building is closed
    /// or `close-network`. They can then read and change everything that is on the network.
    /// It is never stored, and cannot be undone with `undo`. Nobody else than the devices is
    /// opened.
    OpenNetwork {
        /// The address of this computer at which they can connect: one of those that
        /// `list-network-interfaces` gives.
        address: Ipv4Addr,
    },
    /// Lets only programs on this computer connect to the devices, as at the start. The
    /// connections of the others end.
    CloseNetwork,
    /// Asks over which network cards others could connect. The answer is
    /// `network-interfaces`.
    ListNetworkInterfaces,
    /// Asks for the address list as a file, the same as `bsim-core addresses` writes.
    /// The answer is an `address-file`.
    ExportAddresses {
        /// Only this device. Without it, all of them.
        #[serde(skip_serializing_if = "Option::is_none")]
        device: Option<Id>,
        /// Only this protocol. Without it, a file of all devices has all of them, and one of a
        /// single device has the first that it speaks: Modbus TCP, unless that is off.
        #[serde(skip_serializing_if = "Option::is_none")]
        protocol: Option<ProtocolName>,
        /// Whether it is for a program on another computer. Only what that can reach is then
        /// in it.
        #[serde(default, skip_serializing_if = "is_false")]
        for_others: bool,
        format: FileFormat,
    },
    /// Records the run in a new file, from now on. It is refused when the run is being
    /// recorded already. `recording` in the state says how it goes.
    StartRecording {
        /// The simulated seconds from one sample to the next, in steps of 0.5.
        interval: f64,
    },
    /// Ends the recording. Its file is then complete.
    StopRecording,
    /// Says from which addresses the BMS writes, so that a recording can name it in its
    /// activity list. The core cannot tell the BMS from other programs, and treats it as
    /// it treats them.
    NameBms {
        addresses: Vec<String>,
    },
    /// Asks which recordings there are. The answer is `recordings`.
    ListRecordings,
    /// Asks for all of a recording but its samples. The answer is a `recording`.
    OpenRecording {
        /// The `file` in the list.
        file: String,
    },
    /// Asks for some of the samples of a recording. The answer is a `recording-part`.
    ReadRecording {
        file: String,
        /// Which part, counted from 0.
        part: usize,
    },
}

/// What kind of file.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum FileFormat {
    Csv,
    Json,
}

/// How the clock moves.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ClockMode {
    /// Time stands still.
    Paused,
    /// Takes one step, then pauses.
    Step,
    /// Real time.
    Live,
    /// Faster than real time.
    Fast {
        /// Simulated seconds for each real second, from 1 to 600.
        speed: f64,
    },
    /// As fast as the computer can.
    Batch,
}

/// What the core sends.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ServerMessage {
    /// The whole model. It is the first message, and is sent once.
    Model(Box<Model>),
    /// What happens now, and what changed since the last such message.
    State(Box<State>),
    /// The command with this id was accepted.
    Accepted { id: u32 },
    /// The command with this id was refused, and changed nothing.
    Refused { id: u32, reason: String },
    /// The file that the command with this id asked for.
    AddressFile { id: u32, text: String },
    /// What the command with this id asked for: every port that must be connected, or can be.
    ConnectionPoints { id: u32, ports: Vec<PortPoints> },
    /// The network cards that the command with this id asked for.
    NetworkInterfaces {
        id: u32,
        interfaces: Vec<NetworkInterface>,
    },
    /// The recordings that the command with this id asked for, the newest first.
    Recordings {
        id: u32,
        /// Where they are.
        folder: String,
        recordings: Vec<RecordingInfo>,
    },
    /// The recording that the command with this id asked for.
    Recording { id: u32, recording: Box<Recording> },
    /// The samples that the command with this id asked for, the oldest first.
    RecordingPart {
        id: u32,
        /// The first one has every value, and each other one what changed since the one
        /// before it.
        #[schemars(with = "Vec<Sample>")]
        samples: Vec<Json>,
    },
    /// The templates that the command with this id asked for: those of the program, and then
    /// your own.
    Templates {
        id: u32,
        templates: Vec<TemplateInfo>,
        /// What is wrong with templates that are not in the list.
        problems: Vec<String>,
    },
    /// The building that the command with this id made.
    TemplateCopied {
        id: u32,
        /// The complete path of its folder.
        folder: String,
        /// The complete path of the saved moment to open it from. `null` when it has none,
        /// and begins at its start.
        moment: Option<String>,
    },
}

/// A building that can be copied.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct TemplateInfo {
    pub id: Id,
    pub name: String,
    pub description: Option<String>,
    pub version: u32,
    /// The complete path of a picture of it.
    pub picture: Option<String>,
    /// Whether it is one of your own. The others come with the program.
    pub is_own: bool,
    /// What can be chosen for a copy, in the order to ask.
    pub options: Vec<TemplateOption>,
}

/// Something that can be chosen for a copy of a template.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct TemplateOption {
    pub id: Id,
    pub name: String,
    pub description: Option<String>,
    pub kind: TemplateOptionKind,
}

/// What can be chosen, and the default.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum TemplateOptionKind {
    /// Any text on one line.
    Text { default: String },
    /// The id of one of these.
    Choice {
        default: Id,
        choices: Vec<TemplateChoice>,
    },
    /// Hours that begin and end within these.
    Hours { default: Hours, within: Hours },
    /// A whole number of people.
    People { default: u32, min: u32, max: u32 },
    /// Something that a copy can have besides, which is on or off. It is off at first.
    Switch { default: bool },
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct TemplateChoice {
    pub id: Id,
    pub name: String,
}

impl TemplateInfo {
    pub(super) fn new(template: &Template, is_own: bool) -> Self {
        let options = template.options().iter().map(|it| TemplateOption {
            id: it.id.clone(),
            name: it.name.clone(),
            description: it.description.clone(),
            kind: (&it.kind).into(),
        });
        let picture = template.picture();
        Self {
            id: template.id().clone(),
            name: template.name().to_owned(),
            description: template.description().map(ToOwned::to_owned),
            version: template.version(),
            picture: picture.map(|it| it.to_string_lossy().into_owned()),
            is_own,
            options: options.collect(),
        }
    }
}

impl From<&OptionKind> for TemplateOptionKind {
    fn from(kind: &OptionKind) -> Self {
        match kind {
            OptionKind::Text { default, .. } => Self::Text {
                default: default.clone(),
            },
            OptionKind::Choice { default, choices } => {
                let choices = choices.iter().map(|it| TemplateChoice {
                    id: it.id.clone(),
                    name: it.name.clone(),
                });
                Self::Choice {
                    default: default.clone(),
                    choices: choices.collect(),
                }
            }
            OptionKind::Hours {
                default, within, ..
            } => Self::Hours {
                default: *default,
                within: *within,
            },
            &OptionKind::People {
                default, min, max, ..
            } => Self::People { default, min, max },
            OptionKind::Switch { .. } => Self::Switch { default: false },
            OptionKind::Weather { default, .. } => {
                let choices = weather::years().iter().map(|(id, it)| TemplateChoice {
                    id: id.clone(),
                    name: format!("{}, {}", it.place(), it.first_day().year()),
                });
                Self::Choice {
                    default: default.clone(),
                    choices: choices.collect(),
                }
            }
        }
    }
}

/// A port of a piece of equipment, with everything that it can be connected to.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct PortPoints {
    pub port: Id,
    pub medium: Medium,
    pub direction: Direction,
    /// Whether the equipment does nothing until this is connected.
    pub required: bool,
    /// What it is connected to now.
    pub connected_to: Vec<End>,
    /// What suits it, the best first: that is the nearest one on the same line of the
    /// building.
    pub points: Vec<ConnectionPoint>,
}

/// A place where a port can be connected.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct ConnectionPoint {
    pub at: End,
    /// Of the pipe or the duct to there, in metres.
    pub length_m: f64,
    /// Whether what is there works. Otherwise it waits for a connection itself, and so
    /// would what is connected to it.
    pub is_at_work: bool,
}

impl From<joining::PortPoints> for PortPoints {
    fn from(it: joining::PortPoints) -> Self {
        let points = it.points.into_iter().map(|it| ConnectionPoint {
            at: it.at,
            length_m: it.length_m,
            is_at_work: it.is_at_work,
        });
        Self {
            port: it.port,
            medium: it.medium,
            direction: it.direction,
            required: it.required,
            connected_to: it.connected_to,
            points: points.collect(),
        }
    }
}

/// The building, and the points of its devices.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Model {
    pub name: String,
    pub description: Option<String>,
    /// The simulated date and time at which the run started.
    pub start: NaiveDateTime,
    /// What did not match when the run went on from a saved moment: a sentence for each
    /// room, piece of equipment and connection that starts from normal values. `null` when
    /// the run began from its start.
    pub differences: Option<Vec<String>>,
    /// Settings for the whole building, such as the outdoor temperature.
    pub settings: Settings,
    /// The real weather that there is to choose from. It never changes in a run.
    pub weather_years: Vec<WeatherYear>,
    /// How the building looks from outside. It never changes in a run. It is left out when
    /// the building file does not say.
    #[serde(default, skip_serializing_if = "Shell::is_default")]
    pub shell: Shell,
    /// What is around the building. It never changes in a run. It is left out when the
    /// building file does not say.
    #[serde(default, skip_serializing_if = "Surroundings::is_default")]
    pub surroundings: Surroundings,
    pub constructions: Vec<Construction>,
    pub window_types: Vec<WindowType>,
    pub rooms: Vec<Room>,
    /// They never change in a run. It is left out when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stairs: Vec<Stairs>,
    pub equipment: Vec<Equipment>,
    /// Your own types of equipment, by id: the text of the `equipment.json` of each. It has
    /// no mistakes. The app has the built-in ones itself. It is left out when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_equipment_types: Option<BTreeMap<Id, String>>,
    pub connections: Vec<Connection>,
    /// The shots of the film view. It is left out when nobody has made any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub film: Option<Film>,
    /// The guided tours of the building. They never change in a run. It is left out when there
    /// are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tours: Option<Tours>,
    pub points: Vec<PointInfo>,
    /// Where each device is on the network. One that is added keeps its address for the
    /// rest of the run.
    pub network: Vec<AddressList>,
}

/// The parts of the model that changed. Each one replaces the same part of the
/// model that was sent before. Everything else never changes in a run.
#[derive(Clone, Debug, Default, JsonSchema, PartialEq, Serialize)]
pub struct ModelChanges {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constructions: Option<Vec<Construction>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_types: Option<Vec<WindowType>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rooms: Option<Vec<Room>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equipment: Option<Vec<Equipment>>,
    /// All of them, also when only one has changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_equipment_types: Option<BTreeMap<Id, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connections: Option<Vec<Connection>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub film: Option<Film>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<PointInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<Vec<AddressList>>,
}

/// Real weather for every hour of a year, in one place.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct WeatherYear {
    pub id: Id,
    pub place: String,
    pub first_day: NaiveDate,
    pub last_day: NaiveDate,
    /// Who the data is from, under which licence, and what was changed. It must be shown
    /// wherever the weather is used.
    pub credit: String,
}

/// The weather outdoors, as it is.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct WeatherNow {
    /// The real weather that was chosen. `null` when the outdoor temperature can only be
    /// set by hand.
    pub real: Option<RealWeather>,
    /// The outdoor temperature that is set by hand, in °C. The temperature may still be on
    /// its way there. `null` when it follows the real weather.
    pub by_hand: Option<f64>,
    /// The date and time that the weather is from. The date of real weather can differ
    /// from the simulated one.
    pub time: NaiveDateTime,
    /// °C.
    pub temperature: f64,
    /// The relative humidity, in %.
    pub humidity: f64,
    /// m/s.
    pub wind_speed: f64,
    /// All sun on level ground, in W/m².
    pub global_sun: f64,
    /// Straight from the sun on a surface that faces it, in W/m².
    pub direct_sun: f64,
    /// From the rest of the sky on level ground, in W/m².
    pub diffuse_sun: f64,
    /// In mm in an hour.
    pub rain: f64,
    /// As water, in mm in an hour.
    pub snowfall: f64,
    /// How much of the sky they cover, in %. Calculated from the sun.
    pub clouds: f64,
    /// How deep the snow lies on open ground, in cm. Calculated from what fell and melted.
    pub snow_depth: f64,
}

impl WeatherNow {
    pub(crate) fn new(building: &Building, outdoors: &Outdoors) -> Self {
        let now = outdoors.now();
        let weather::Weather {
            time,
            temperature,
            humidity,
            wind_speed,
            global_sun,
            direct_sun,
            diffuse_sun,
            clouds,
            snow_depth,
            ..
        } = *now;
        Self {
            real: building.weather().cloned(),
            by_hand: outdoors.by_hand(),
            time,
            temperature,
            humidity,
            wind_speed,
            global_sun,
            direct_sun,
            diffuse_sun,
            rain: now.rain(),
            snowfall: now.snowfall(),
            clouds,
            snow_depth,
        }
    }
}

/// What a point is.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct PointInfo {
    pub id: PointId,
    pub kind: PointKind,
    /// Whether it can be written to, as anyone on the network can.
    pub writable: bool,
    /// What a number can be. A switch has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
}

/// Where the values of a point come from.
#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PointKind {
    /// Measures something, for example an air temperature.
    Sensor,
    /// Follows a command, for example a valve or a fan. Only this can be put in Hand.
    Actuator,
    /// Asked for from outside, for example a temperature to hold.
    Setpoint,
    /// Reported by the device itself, for example an alarm.
    Status,
    /// A part that only a hand in the building can change, for example a hand valve.
    Physical,
}

/// The unit of a number, and its limits.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Range {
    pub unit: String,
    pub min: f64,
    pub max: f64,
    /// What 1, 2 and so on mean, for a choice between states. It is left out for others.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
}

/// The building between two steps.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct State {
    /// The simulated date and time, for example `2026-01-12T07:30:00.500`. It is
    /// local standard time without a time zone: there is no summer time.
    pub time: NaiveDateTime,
    /// The simulated seconds since the start.
    pub seconds: f64,
    pub mode: ClockMode,
    /// Simulated seconds for each real second, as measured. `null` right after a
    /// change of mode, when there is nothing to measure yet.
    pub true_speed: Option<f64>,
    /// Who the clock is waiting for.
    pub held_by: Vec<String>,
    /// Whether there is a change of yours that can be undone.
    pub can_undo: bool,
    /// Whether the building has changes that are not in its files. The state, such as a
    /// setpoint, does not count.
    pub has_unsaved_changes: bool,
    pub weather: WeatherNow,
    /// Your own programs that are the controllers of equipment, in the order of the
    /// ids of the equipment.
    pub programs: Vec<Program>,
    /// What is wrong with your own types of equipment now. The building goes on with the
    /// last version of each that worked. It is left out when nothing is wrong.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub equipment_problems: Vec<EquipmentProblem>,
    /// The devices that do not answer on the network now, because the program that is
    /// their controller does not work. A device with a server of its own is here when that
    /// does not answer.
    pub silent: Vec<Id>,
    /// The address of this computer at which others on the local network can connect to the
    /// devices. It is left out when only programs on this computer can, as at every start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_on: Option<Ipv4Addr>,
    /// The devices that cannot be reached over a protocol that they should speak. It is left
    /// out when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_served: Vec<NotServed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChanges>,
    /// Whether the run has gone back to a kept moment since the last such message. This one
    /// then has everything, as the first state has, and what was told before does not count
    /// any more. It is left out when it has not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub went_back: bool,
    /// The points with a value that changed, each with all its values. The first
    /// state has every point.
    pub points: BTreeMap<PointId, PointValues>,
    /// What is asked of the points that the network may write, by priority. Only the points
    /// where that changed are here, and it is left out when it did in none. The first state
    /// has all of them, and so has one with changes of the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priorities: Option<BTreeMap<PointId, Priorities>>,
    /// The true temperature of the air in each room, in °C, whether anything measures it
    /// or not. Only the rooms where it changed are here, and it is left out when it did
    /// in none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_temperatures: Option<BTreeMap<Id, f64>>,
    /// How many people are in each room now: those who work there, in the hours when it
    /// is in use. Only the rooms where it changed are here, and it is left out when it
    /// did in none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people_in_rooms: Option<BTreeMap<Id, f64>>,
    /// The air and the water in every duct and pipe, and in every way through a part
    /// of the equipment. Only what changed is here, and it is left out when nothing
    /// did. The first state has all of them, and so has one with changes of the model.
    ///
    /// A duct or a pipe has the id of its connection. A way through a part is named
    /// by the equipment, the part and the path, for example `ahu-1/coil/water`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flows: Option<BTreeMap<String, Flow>>,
    /// The electricity in every cable, breaker and meter. Only what changed is here, and it is
    /// left out when nothing did. The first state has all of them, and so has one with changes
    /// of the model. There are none in a building without an electricity supply.
    ///
    /// A cable has the id of its connection. A breaker or a meter is named by the equipment
    /// and the part, for example `main-board-1/breaker-2`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub electricity: Option<BTreeMap<String, ElectricFlow>>,
    /// The breakers that switched themselves off, by the point of their handle. One is here
    /// until somebody switches it on again. All of them are in every state, and it is left out
    /// when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tripped: Vec<PointId>,
    /// The equipment that needs electricity and gets none, or too little. All of it is in every
    /// state, and it is left out when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub without_power: Vec<Id>,
    /// All refrigerant circuits, if anything in them changed. It is left out when
    /// nothing did, and when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refrigerant_circuits: Option<Vec<RefrigerantCircuit>>,
    /// The frost on every evaporator that cools air, if any of it changed. Each is named by the
    /// equipment and the part, for example `evaporator-1/coil`. It is left out when nothing
    /// changed, and when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frost: Option<BTreeMap<String, FrostNow>>,
    /// Every display case, if anything in them changed. Each is named by the equipment and the
    /// part, for example `cabinet-1/case`. It is left out when nothing changed, and when there
    /// are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cases: Option<BTreeMap<String, CaseNow>>,
    /// What was added to the activity list, the oldest first. The first state has
    /// the whole list.
    pub activity: Vec<ActivityEntry>,
    /// How the recording of this run goes. It is left out when nothing is recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording: Option<RecordingNow>,
}

/// A recording that is being made.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct RecordingNow {
    /// The name of its file.
    pub file: String,
    /// The simulated seconds that are recorded.
    pub seconds: f64,
    /// The size of the file.
    pub bytes: u64,
    /// Why it could not go on, for example because the disk is full. What was recorded
    /// before is kept. It stays here until `stop-recording`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// A recording in the list.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct RecordingInfo {
    /// The name of its file.
    pub file: String,
    /// The name of the building.
    pub building: String,
    /// The simulated date and time of the first sample.
    pub from: NaiveDateTime,
    /// The simulated seconds from the first sample to the last. `null` when the recording
    /// was not ended, for example because the computer was switched off. It can be opened.
    pub length: Option<f64>,
    /// The size of the file.
    pub bytes: u64,
    /// When the file was last changed: the milliseconds since 1970 of the computer.
    pub changed_ms: f64,
}

/// All of a recording but its samples.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Recording {
    /// The name of its file.
    pub file: String,
    /// The simulated seconds from one sample to the next.
    pub interval: f64,
    /// The simulated seconds since the start of the run at the first sample.
    pub first: f64,
    /// The same at the last one.
    pub last: f64,
    /// The seconds at which each part begins, for `read-recording`.
    pub parts: Vec<f64>,
    /// The model at the first sample.
    #[schemars(with = "Model")]
    pub model: Json,
    /// How the model changed after that, the oldest first.
    pub changes: Vec<RecordedChange>,
    /// The activity list, the oldest first. The first ones are from before the recording.
    pub activity: Vec<RecordedActivity>,
    /// The addresses that the BMS wrote from.
    pub bms: Vec<String>,
}

/// A change of the model in a recording.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct RecordedChange {
    /// The `seconds` of the first sample after it.
    pub seconds: f64,
    #[schemars(with = "ModelChanges")]
    pub model: Json,
}

/// What was added to the activity list from one sample to the next.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct RecordedActivity {
    /// The `seconds` of the first sample after it.
    pub seconds: f64,
    #[schemars(with = "Vec<ActivityEntry>")]
    pub entries: Json,
}

/// The building at one moment of a recording. It has what a `state` has, except for what
/// only counts while the building runs. Numbers have seven digits.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Sample {
    pub time: NaiveDateTime,
    pub seconds: f64,
    pub weather: WeatherNow,
    /// Without their commands and folders, and what they printed and said.
    pub programs: Vec<Program>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub equipment_problems: Vec<EquipmentProblem>,
    pub silent: Vec<Id>,
    /// After a change of the model, all of them.
    pub points: BTreeMap<PointId, PointValues>,
    /// After a change of the model, all of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flows: Option<BTreeMap<String, Flow>>,
    /// After a change of the model, all of them. Recordings from before there was electricity do
    /// not have it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub electricity: Option<BTreeMap<String, ElectricFlow>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tripped: Vec<PointId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub without_power: Vec<Id>,
    /// All of them in every sample. It is left out when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refrigerant_circuits: Option<Vec<RefrigerantCircuit>>,
    /// The frost on every evaporator, in every sample. It is left out when there are none, and
    /// in recordings from before the app showed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frost: Option<BTreeMap<String, FrostNow>>,
    /// Every display case, in every sample. It is left out when there are none, and in
    /// recordings from before the app showed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cases: Option<BTreeMap<String, CaseNow>>,
    /// The true temperature of the air in each room, in °C. All of them in every sample.
    /// The first recordings do not have it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_temperatures: Option<BTreeMap<Id, f64>>,
    /// How many people are in each room. All of them in every sample. It is left out in
    /// recordings from before the app showed them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people_in_rooms: Option<BTreeMap<Id, f64>>,
}

/// JSON from a recording. It is passed on as it was written.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct Json(Box<RawValue>);

impl Json {
    /// # Errors
    /// If `text` is not JSON.
    pub fn new(text: String) -> serde_json::Result<Self> {
        RawValue::from_string(text).map(Self)
    }

    pub fn text(&self) -> &str {
        self.0.get()
    }
}

impl PartialEq for Json {
    fn eq(&self, other: &Self) -> bool {
        self.text() == other.text()
    }
}

/// A mistake in a type of equipment of your own.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct EquipmentProblem {
    /// With its folder, for example `smart-heater/equipment.json`.
    pub file: String,
    /// The path to the field, for example `body[0].sizes.power`. It is empty when the
    /// problem is the file itself.
    pub field: String,
    /// What is wrong, and what can be there instead.
    pub message: String,
}

impl From<Problem> for EquipmentProblem {
    fn from(problem: Problem) -> Self {
        let Problem {
            file,
            field,
            message,
        } = problem;
        Self {
            file,
            field,
            message,
        }
    }
}

/// The air or the water that passes a duct, a pipe or a part, for the 3D view. It is
/// what is true. The network sees only what sensors measure.
#[derive(Clone, Copy, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Flow {
    /// l/s in the normal direction. Below zero, it goes the other way.
    pub flow: f64,
    /// °C where it starts in the normal direction.
    pub start: f64,
    /// °C where it ends in the normal direction.
    pub end: f64,
}

/// The electricity that passes a cable, a breaker or a meter, for the 3D view. It is what is
/// true. The network sees only what sensors measure.
#[derive(Clone, Copy, Debug, JsonSchema, PartialEq, Serialize)]
pub struct ElectricFlow {
    /// Of all phases, in kW in the normal direction. Below zero, it goes the other way.
    pub power: f64,
    /// Between each phase and neutral on the side of the supply, in V. A breaker that is off
    /// can have voltage there.
    pub voltages: [f64; 3],
    /// In each phase, in A.
    pub currents: [f64; 3],
}

/// The frost on an evaporator, for the 3D view. It is what is true: no sensor measures it.
#[derive(Clone, Copy, Debug, JsonSchema, PartialEq, Serialize)]
pub struct FrostNow {
    /// kg.
    pub mass: f64,
    /// The share of the room between the fins that it takes, from 0 to 1. Twice the mass takes
    /// twice the room.
    pub filled: f64,
    /// The water that runs off the coil, as dew or from frost that melts, in g/s. Frost that goes
    /// back to the air does not run off.
    pub drains: f64,
}

impl FrostNow {
    /// Smaller changes cannot be seen.
    pub fn new(coil: &CoilState<'_>) -> Self {
        Self {
            mass: (coil.frost * 1000.0).round() / 1000.0,
            filled: (coil.filled * 10_000.0).round() / 10_000.0,
            drains: (coil.draining * 100_000.0).round() / 100.0,
        }
    }
}

/// The front of a display case, for the 3D view. It is what is true: no sensor measures it.
#[derive(Clone, Copy, Debug, JsonSchema, PartialEq, Serialize)]
pub struct CaseNow {
    /// The cold air that falls out through the front, in l/s. As much warm air comes in.
    pub spill: f64,
    /// The mist on the inside of its doors, in g/m². It is left out without doors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mist: Option<f64>,
}

impl CaseNow {
    /// Smaller changes cannot be seen.
    pub fn new(case: &CaseState<'_>) -> Self {
        Self {
            spill: (case.taken.air / AIR_DENSITY * 10_000.0).round() / 10.0,
            mist: case.mist.map(|it| (it * 10_000.0).round() / 10.0),
        }
    }
}

/// What is true in a refrigerant circuit, for the diagram and the 3D view. The network
/// sees only what sensors measure.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct RefrigerantCircuit {
    /// The name of the refrigerant, for example `Propane`.
    pub refrigerant: String,
    /// Its number in the standard ISO 817, for example `R290`.
    pub designation: String,
    /// Where parts meet, and then the places inside parts.
    pub places: Vec<RefrigerantPlace>,
    /// Through each part and each pipe.
    pub flows: Vec<RefrigerantFlow>,
}

/// The refrigerant in one place.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct RefrigerantPlace {
    pub at: RefrigerantAt,
    /// kPa, counted from vacuum.
    pub pressure: f64,
    /// kJ/kg.
    pub enthalpy: f64,
    /// °C.
    pub temperature: f64,
    pub phase: RefrigerantPhase,
    /// The share of the mass that is gas, from 0 to 1.
    pub gas_share: f64,
}

/// Where that is.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum RefrigerantAt {
    /// Where parts meet: a connection of the equipment, or a place between its parts.
    Between { equipment: Id, place: Id },
    /// In an evaporator, a condenser or a receiver.
    Inside {
        equipment: Id,
        part: Id,
        /// Counted from 0 in the normal direction of the refrigerant.
        section: usize,
    },
}

#[derive(Clone, Copy, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefrigerantPhase {
    Liquid,
    /// Boiling or condensing.
    Mixture,
    Gas,
    /// Above the critical pressure, where liquid and gas are one.
    Supercritical,
}

/// The refrigerant that passes a part or a pipe.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct RefrigerantFlow {
    pub through: RefrigerantThrough,
    /// g/s in the normal direction. Below zero, it goes the other way.
    pub flow: f64,
}

#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum RefrigerantThrough {
    Pipe { connection: Id },
    Part { equipment: Id, part: Id },
}

/// A program of your own that is the controller of a piece of equipment.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Program {
    pub equipment: Id,
    /// The port on 127.0.0.1 where the simulator waits for it.
    pub port: u16,
    pub state: ProgramState,
    /// How it runs now, which can differ from what its `equipment.json` says.
    pub timing: Timing,
    /// Whether the simulator waits for a program that you start yourself, for example from
    /// a debugger.
    pub is_yours: bool,
    /// The file that you change, for example `heater.py`. It is left out when its
    /// `equipment.json` has no command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The equipment folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What the simulator starts. It is left out when its `equipment.json` has no command,
    /// and as long as the program has not been found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch: Option<Launch>,
    /// Why it does not run or answer, for example `you stopped it`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    /// The last thing that was wrong with what it said, since it connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Wrong>,
    /// What it has printed since the last such message, one line each. The first has
    /// all that is kept: the last 200 lines. It is left out when there is nothing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub new_output: Vec<String>,
    /// What the simulator and the program have said to each other since the last such
    /// message, the oldest first. The last 20 are kept, so some are left out when there are
    /// more. It is left out when there is nothing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub new_messages: Vec<LinkMessage>,
    /// How many messages there have ever been, both ways.
    pub message_count: u64,
}

/// How a program is started.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Launch {
    /// The file that is started.
    pub path: String,
    pub arguments: Vec<String>,
    /// Where it runs: the folder of the equipment type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Another one for every other command and every change of a file.
    pub fingerprint: String,
    /// Whether a person has allowed an earlier version, but not this one.
    pub has_changed: bool,
}

/// How much a client has been told of what a program says.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    /// The lines that it has printed.
    lines: u64,
    /// The messages, both ways.
    messages: u64,
}

impl Program {
    /// `known` is what the client has been told of the program, and becomes all of it.
    pub fn new(equipment: Id, status: Status, known: &mut Known) -> Self {
        let Status {
            port,
            timing,
            state,
            is_yours,
            file,
            folder,
            launch,
            ended,
            problem,
            output,
            messages,
        } = status;
        let (new_output, new_messages);
        (new_output, known.lines) = output.since(known.lines);
        (new_messages, known.messages) = messages.since(known.messages);
        Self {
            equipment,
            port,
            state,
            timing,
            is_yours,
            file,
            folder: folder.map(|it| it.display().to_string()),
            launch: launch.map(Launch::from),
            ended,
            problem,
            new_output,
            new_messages,
            message_count: known.messages,
        }
    }
}

impl From<link::Launch> for Launch {
    fn from(launch: link::Launch) -> Self {
        let link::Launch {
            program,
            has_changed,
        } = launch;
        Self {
            path: program.path.display().to_string(),
            arguments: program.arguments,
            folder: program.folder.map(|it| it.display().to_string()),
            fingerprint: program.fingerprint,
            has_changed,
        }
    }
}

/// The values of a point. It has only those that make sense for it.
#[derive(Clone, Copy, Debug, JsonSchema, PartialEq, Serialize)]
pub struct PointValues {
    /// What is asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commanded: Option<Value>,
    /// What the physics says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub true_value: Option<Value>,
    /// What the sensor or the device reports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured: Option<Value>,
    /// Who decides what is commanded. Only actuators have this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decider: Option<Decider>,
}

/// What is asked of a point, by priority. An actuator that is in Hand or held by its protection
/// does not follow it, which the `decider` of its values says.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Priorities {
    /// What is in force when nobody has written.
    pub default: Value,
    /// Only the priorities where something is written, the strongest first. That one is in
    /// force.
    pub written: Vec<WrittenPriority>,
}

/// What someone asks for at one priority.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct WrittenPriority {
    /// From 1, the strongest, to 16. Everyone who cannot choose one has 16, for example a
    /// program that speaks Modbus.
    pub priority: u8,
    pub value: Value,
    /// `You`, or a network address.
    pub who: String,
}

impl From<&Commands> for Priorities {
    fn from(commands: &Commands) -> Self {
        let written = commands.written();
        Self {
            default: commands.default(),
            written: written
                .map(|(priority, Written { value, who })| WrittenPriority {
                    priority: priority.get(),
                    value,
                    who: who.to_string(),
                })
                .collect(),
        }
    }
}

/// One accepted change of a point or of the building.
#[derive(Clone, Debug, JsonSchema, PartialEq, Serialize)]
pub struct ActivityEntry {
    /// The simulated date and time.
    pub time: NaiveDateTime,
    /// `You`, `BMS`, `The device itself`, or a network address.
    pub who: String,
    #[serde(flatten)]
    pub what: What,
    /// The priority of a write or a release, from 1 to 15. It is left out for 16, which
    /// everyone has who did not choose one, and for other changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    /// Whether it took back an earlier change. It is left out when it did not.
    #[serde(skip_serializing_if = "is_false")]
    pub undo: bool,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_false(it: &bool) -> bool {
    !it
}

impl Model {
    pub fn new(building: &Building, points: Vec<PointInfo>, network: Vec<AddressList>) -> Self {
        Self {
            name: building.name().to_owned(),
            description: building.description().map(str::to_owned),
            start: building.start(),
            differences: None,
            settings: building.settings().clone(),
            weather_years: weather::years()
                .iter()
                .map(|(id, it)| WeatherYear {
                    id: id.clone(),
                    place: it.place().to_owned(),
                    first_day: it.first_day(),
                    last_day: it.last_day(),
                    credit: it.credit().to_owned(),
                })
                .collect(),
            shell: building.shell().clone(),
            surroundings: building.surroundings().clone(),
            constructions: building.constructions().to_vec(),
            window_types: building.window_types().to_vec(),
            rooms: building.rooms().to_vec(),
            stairs: building.stairs().to_vec(),
            equipment: building.equipment().to_vec(),
            own_equipment_types: {
                let types = building.types().iter();
                let own = types.filter_map(|(id, it)| Some((id.clone(), it.own_file.clone()?)));
                Some(own.collect()).filter(|it: &BTreeMap<_, _>| !it.is_empty())
            },
            connections: building.connections().to_vec(),
            film: building.film().cloned(),
            tours: building.tours().cloned(),
            points,
            network,
        }
    }

    /// What someone who knows `old` must be told to know this model.
    pub fn changes_since(&self, old: &Self) -> ModelChanges {
        fn changed<T: Clone + PartialEq>(new: &T, old: &T) -> Option<T> {
            (new != old).then(|| new.clone())
        }
        ModelChanges {
            settings: changed(&self.settings, &old.settings),
            constructions: changed(&self.constructions, &old.constructions),
            window_types: changed(&self.window_types, &old.window_types),
            rooms: changed(&self.rooms, &old.rooms),
            equipment: changed(&self.equipment, &old.equipment),
            own_equipment_types: changed(&self.own_equipment_types, &old.own_equipment_types)
                .map(Option::unwrap_or_default),
            connections: changed(&self.connections, &old.connections),
            film: changed(&self.film, &old.film).flatten(),
            points: changed(&self.points, &old.points),
            network: changed(&self.network, &old.network),
        }
    }
}

impl Flow {
    /// `density` is in kg/m³.
    fn new(Passing { flow, start, end }: Passing, density: f64) -> Self {
        Self {
            flow: flow / density * 1000.0,
            start,
            end,
        }
    }

    pub fn of_air(passing: Passing) -> Self {
        Self::new(passing, AIR_DENSITY)
    }

    pub fn of_water(passing: Passing) -> Self {
        Self::new(passing, WATER_DENSITY)
    }
}

impl From<electric_network::Flow> for ElectricFlow {
    /// Smaller changes cannot be seen.
    fn from(flow: electric_network::Flow) -> Self {
        // Without this, what is hardly below zero would be "-0".
        let round = |value: f64, steps: f64| (value * steps).round() / steps + 0.0;
        Self {
            power: round(flow.power / 1000.0, 1000.0),
            voltages: flow.voltages.map(|it| round(it, 10.0)),
            currents: flow.currents.map(|it| round(it, 100.0)),
        }
    }
}

impl RefrigerantCircuit {
    pub fn new(circuit: &Circuit) -> Self {
        let places = circuit.states().map(|(place, state)| RefrigerantPlace {
            at: match place.clone() {
                Place::Between(end) => RefrigerantAt::Between {
                    equipment: end.id,
                    place: end.port,
                },
                Place::Inside(id, section) => match id.into() {
                    RefrigerantThrough::Part { equipment, part } => RefrigerantAt::Inside {
                        equipment,
                        part,
                        section,
                    },
                    RefrigerantThrough::Pipe { .. } => unreachable!("a pipe has no inside"),
                },
            },
            pressure: state.pressure / 1000.0,
            enthalpy: state.enthalpy / 1000.0,
            temperature: state.temperature,
            phase: match state.phase {
                Phase::Liquid => RefrigerantPhase::Liquid,
                Phase::Mixture => RefrigerantPhase::Mixture,
                Phase::Gas => RefrigerantPhase::Gas,
                Phase::Supercritical => RefrigerantPhase::Supercritical,
            },
            gas_share: state.gas_share,
        });
        let flows = circuit.branches().iter().map(|it| RefrigerantFlow {
            through: it.id.clone().into(),
            flow: circuit.flow(&it.id).unwrap_or_default() * 1000.0,
        });
        Self {
            refrigerant: circuit.refrigerant().name().to_owned(),
            designation: circuit.refrigerant().designation().to_owned(),
            places: places.collect(),
            flows: flows.collect(),
        }
    }
}

impl From<BranchId> for RefrigerantThrough {
    fn from(id: BranchId) -> Self {
        match id {
            BranchId::Connection(connection) => Self::Pipe { connection },
            BranchId::Inside {
                equipment, part, ..
            } => Self::Part { equipment, part },
            BranchId::Opening { .. } => unreachable!("only air passes an opening"),
        }
    }
}

impl PointInfo {
    pub fn new(id: PointId, spec: &PointSpec) -> Self {
        Self {
            id,
            kind: match spec.kind {
                Kind::Sensor(_) => PointKind::Sensor,
                Kind::Actuator(_) => PointKind::Actuator,
                Kind::Setpoint => PointKind::Setpoint,
                Kind::Status => PointKind::Status,
                Kind::Physical => PointKind::Physical,
            },
            writable: spec.access() == Some(Access::ReadWrite),
            range: match &spec.value.kind {
                ValueKind::Number {
                    unit,
                    min,
                    max,
                    states,
                } => Some(Range {
                    states: states.clone(),
                    unit: unit.clone(),
                    min: *min,
                    max: *max,
                }),
                ValueKind::Switch => None,
            },
        }
    }
}

impl From<Values> for PointValues {
    fn from(values: Values) -> Self {
        let Values {
            commanded,
            true_value,
            measured,
            decider,
        } = values;
        Self {
            commanded,
            true_value,
            measured,
            decider,
        }
    }
}

impl From<Activity> for ActivityEntry {
    fn from(activity: Activity) -> Self {
        Self {
            time: activity.at.date_time(),
            who: activity.who.to_string(),
            what: activity.what,
            priority: activity.priority.map(Priority::get),
            undo: activity.is_undo,
        }
    }
}

impl From<Mode> for ClockMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Paused => Self::Paused,
            Mode::Step => Self::Step,
            Mode::Live => Self::Live,
            Mode::Fast(speed) => Self::Fast { speed: speed.get() },
            Mode::Batch => Self::Batch,
        }
    }
}

impl TryFrom<ClockMode> for Mode {
    type Error = String;

    fn try_from(mode: ClockMode) -> Result<Self, Self::Error> {
        Ok(match mode {
            ClockMode::Paused => Self::Paused,
            ClockMode::Step => Self::Step,
            ClockMode::Live => Self::Live,
            ClockMode::Fast { speed } => Self::Fast(
                Speed::new(speed)
                    .ok_or_else(|| format!("the speed must be from 1 to 600, not {speed}"))?,
            ),
            ClockMode::Batch => Self::Batch,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::equipment::library;
    use crate::model::file;

    #[test]
    fn only_the_parts_of_the_model_that_changed_are_sent() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/one-room");
        let building = file::load(&folder, &library()).expect("one-room should be valid");
        let old = Model::new(&building, Vec::new(), Vec::new());
        assert_eq!(old.changes_since(&old), ModelChanges::default());

        let mut new = old.clone();
        new.equipment[0].name = "Another name".to_owned();
        new.connections.pop();
        let expected = ModelChanges {
            equipment: Some(new.equipment.clone()),
            connections: Some(new.connections.clone()),
            ..ModelChanges::default()
        };
        assert_eq!(new.changes_since(&old), expected);
    }
}
