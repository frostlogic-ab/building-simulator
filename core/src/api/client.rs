//! One connected client.
//!
//! Each client looks at the simulation itself, when it is ready for the next
//! message. A slow client therefore gets fewer pictures of the state, never old
//! ones that were kept for it. Events are not lost, because the simulation keeps
//! the activity list and the client knows how far it has read. Nothing in the
//! simulation ever waits for a client.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bsim_local_api::{Socket, close, id_of, send};
use futures_util::StreamExt;
use tokio::select;
use tokio::sync::oneshot;
use tokio::task;
use tokio::time::{Instant, MissedTickBehavior, interval_at};
use tokio_tungstenite::tungstenite::{Error, Message};

use super::files::{Files, save_moment};
use super::protocol::{
    CaseNow, ClientMessage, ClockMode, Command, ElectricFlow, EquipmentProblem, FileFormat, Flow,
    FrostNow, Known, Model, ModelChanges, PointInfo, PortPoints, Program, RefrigerantCircuit,
    ServerMessage, State, TemplateInfo, WeatherNow,
};
use super::recordings::{Asked, Recordings};
use super::templates::Templates;
use crate::clock::{Control, Mode, Moment};
use crate::equipment::description::ProtocolName;
use crate::link::{self, ProgramOrder};
use crate::model::commands::Edit;
use crate::model::moment::Difference;
use crate::model::template::Copied;
use crate::model::{Building, Id};
use crate::physics::electric_network;
use crate::physics::network::BranchId;
use crate::points::{Activity, Commands, PointId, Sender, Values};
use crate::protocols::{
    Access, AddressBook, AddressList, NetworkInterface, interfaces, write_csv, write_json,
};
use crate::simulation::{self, Request, Simulation};

/// The time between two states: 20 a second.
const STATE_INTERVAL: Duration = Duration::from_millis(50);

/// What came of a command that was not refused.
enum Answer {
    Done,
    File(String),
    /// What the ports of a piece of equipment can be connected to.
    Points(Vec<PortPoints>),
    Interfaces(Vec<NetworkInterface>),
    /// What a command about recordings asked for.
    Recorded(Asked),
    /// The templates that there are, and what is wrong with the others.
    Templates(Vec<TemplateInfo>, Vec<String>),
    Copied(Copied),
}

/// Serves a client until it leaves or the clock ends. Puts the run back when the client has kept
/// a moment and leaves without doing so, for example because its window was closed: nobody else
/// knows that the building is not as people have left it.
pub async fn serve(
    socket: Socket,
    control: Control<Request>,
    network: AddressBook,
    files: Arc<Files>,
    templates: Arc<Templates>,
    recordings: Arc<Recordings>,
) -> Result<(), Error> {
    let mut has_kept = false;
    let served = talk(
        socket,
        &control,
        network,
        files,
        templates,
        &recordings,
        &mut has_kept,
    );
    let served = served.await;
    if has_kept && go_back(false, &control, &recordings).await.is_ok() {
        // As when a building is opened, because its pace was that of the client too.
        control.set_mode(Mode::Live);
    }
    served
}

/// Goes back to the kept moment. A recording ends before that, because it has one line of time.
/// Its file is complete up to now.
async fn go_back(
    keep: bool,
    control: &Control<Request>,
    recordings: &Arc<Recordings>,
) -> Result<(), String> {
    if recordings.now().is_some() {
        recordings.carry_out(Command::StopRecording).await?;
    }
    ask(control, |answer| Request::Return { keep, answer }).await
}

/// `has_kept` says whether the client has kept a moment that it has not gone back to for good.
async fn talk(
    mut socket: Socket,
    control: &Control<Request>,
    network: AddressBook,
    files: Arc<Files>,
    templates: Arc<Templates>,
    recordings: &Arc<Recordings>,
    has_kept: &mut bool,
) -> Result<(), Error> {
    let mut follower = Follower::new(control.clone(), network.clone(), Arc::clone(recordings));
    // Before the loop, so that the model comes before the answer to any command.
    let Some(news) = follower.news().await else {
        return Ok(());
    };
    send_all(&mut socket, &news).await?;

    let mut ticks = interval_at(Instant::now() + STATE_INTERVAL, STATE_INTERVAL);
    // A late state is not made up for, and the ones after it keep their times.
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        select! {
            _ = ticks.tick() => {
                let Some(news) = follower.news().await else {
                    return Ok(());
                };
                send_all(&mut socket, &news).await?;
            }
            message = socket.next() => {
                let Some(message) = message.transpose()? else {
                    return Ok(());
                };
                let text = match message {
                    Message::Text(text) => text,
                    Message::Binary(_) => return close(&mut socket, "send text, not binary").await,
                    // The library answers these itself.
                    _ => continue,
                };
                let Some(id) = id_of(&text) else {
                    return close(&mut socket, "send JSON with an id and a command").await;
                };
                let done = match serde_json::from_str::<ClientMessage>(&text) {
                    Ok(message) => {
                        let stored = (&*files, &templates, recordings);
                        let keeps = match message.command {
                            Command::KeepMoment => true,
                            Command::ReturnToMoment { keep } => keep,
                            _ => *has_kept,
                        };
                        let done = carry_out(message.command, control, &network, stored).await;
                        if done.is_ok() {
                            *has_kept = keeps;
                        }
                        done
                    }
                    Err(error) => Err(error.to_string()),
                };
                let answer = match done {
                    Ok(Answer::Done) => ServerMessage::Accepted { id },
                    Ok(Answer::File(text)) => ServerMessage::AddressFile { id, text },
                    Ok(Answer::Points(ports)) => ServerMessage::ConnectionPoints { id, ports },
                    Ok(Answer::Interfaces(interfaces)) => {
                        ServerMessage::NetworkInterfaces { id, interfaces }
                    }
                    Ok(Answer::Recorded(asked)) => asked.into_message(id),
                    Ok(Answer::Templates(templates, problems)) => ServerMessage::Templates {
                        id,
                        templates,
                        problems,
                    },
                    Ok(Answer::Copied(Copied { folder, moment, .. })) => {
                        let text = |it: PathBuf| it.to_string_lossy().into_owned();
                        let (folder, moment) = (text(folder), moment.map(text));
                        ServerMessage::TemplateCopied { id, folder, moment }
                    }
                    Err(reason) => ServerMessage::Refused { id, reason },
                };
                send(&mut socket, &answer).await?;
            }
        }
    }
}

async fn send_all(socket: &mut Socket, messages: &[ServerMessage]) -> Result<(), Error> {
    for message in messages {
        send(socket, message).await?;
    }
    Ok(())
}

/// Waits until the command is applied. The error says why it was refused.
async fn carry_out(
    command: Command,
    control: &Control<Request>,
    network: &AddressBook,
    (files, templates, recordings): (&Files, &Arc<Templates>, &Arc<Recordings>),
) -> Result<Answer, String> {
    let command = match command {
        Command::SetMode { mode } => {
            control.set_mode(mode.try_into()?);
            return Ok(Answer::Done);
        }
        Command::Write { point, value } => simulation::Command::Write {
            who: Sender::You,
            point,
            value,
        },
        Command::SetHand { point, value } => simulation::Command::SetHand { point, value },
        Command::SetAuto { point } => simulation::Command::SetAuto { point },
        Command::SetHandAll { points, value } => simulation::Command::SetHandAll { points, value },
        Command::SetAutoAll { points } => simulation::Command::SetAutoAll { points },
        Command::ChangePhysically { point, value } => {
            simulation::Command::ChangePhysically { point, value }
        }
        Command::Resize { equipment, sizes } => {
            simulation::Command::Edit(Edit::Resize { equipment, sizes })
        }
        Command::ChangeSetting {
            equipment,
            setting,
            value,
        } => simulation::Command::Edit(Edit::ChangeSetting {
            equipment,
            setting,
            value,
        }),
        Command::Add {
            equipment,
            connections,
        } => simulation::Command::Edit(Edit::Add {
            equipment: *equipment,
            connections,
        }),
        Command::Replace {
            equipment,
            with,
            sizes,
        } => simulation::Command::Edit(Edit::Replace {
            equipment,
            type_id: with,
            sizes,
        }),
        Command::Move {
            equipment,
            room,
            position,
            rotation_deg,
        } => simulation::Command::Edit(Edit::Move {
            equipment,
            room,
            position,
            rotation_deg,
        }),
        Command::Remove { equipment } => simulation::Command::Edit(Edit::Remove { equipment }),
        Command::Connect { connection } => simulation::Command::Edit(Edit::Connect {
            connection: *connection,
        }),
        Command::Disconnect { connection } => {
            simulation::Command::Edit(Edit::Disconnect { connection })
        }
        Command::ConnectTo { equipment, ends } => {
            simulation::Command::Edit(Edit::ConnectTo { equipment, ends })
        }
        Command::FindConnectionPoints { equipment } => {
            return connection_points(&equipment, control)
                .await
                .map(Answer::Points);
        }
        Command::UseWeather { year, from } => simulation::Command::UseWeather { year, from },
        Command::FollowWeather => simulation::Command::FollowWeather,
        Command::Undo => simulation::Command::Undo,
        Command::StartProgram { equipment } => {
            order(equipment, ProgramOrder::Start, control).await?;
            return Ok(Answer::Done);
        }
        Command::StopProgram { equipment } => {
            order(equipment, ProgramOrder::Stop, control).await?;
            return Ok(Answer::Done);
        }
        Command::Save => {
            files.save(control).await?;
            return Ok(Answer::Done);
        }
        Command::SaveAs { folder } => {
            files.save_as(&folder, control).await?;
            return Ok(Answer::Done);
        }
        Command::SetFilm { film } => {
            ask(control, |answer| Request::SetFilm { film, answer }).await?;
            return Ok(Answer::Done);
        }
        Command::KeepMoment => {
            if recordings.now().is_some() {
                return Err("the run is being recorded, and a recording cannot go back".to_owned());
            }
            ask(control, Request::Keep).await?;
            return Ok(Answer::Done);
        }
        Command::ReturnToMoment { keep } => {
            go_back(keep, control, recordings).await?;
            return Ok(Answer::Done);
        }
        Command::SaveMoment { file } => {
            save_moment(&file, control).await?;
            return Ok(Answer::Done);
        }
        Command::ListTemplates => {
            let (found, problems) = templates.list().await?;
            return Ok(Answer::Templates(found, problems));
        }
        Command::CopyTemplate {
            template,
            folder,
            options,
        } => {
            let copied = templates.copy(template, &folder, options, control).await?;
            return Ok(Answer::Copied(copied));
        }
        Command::SaveAsTemplate { name } => {
            templates
                .save_as(name, files.folder().await, control)
                .await?;
            return Ok(Answer::Done);
        }
        Command::WaitForProgram { equipment } => {
            order(equipment, ProgramOrder::WaitForYours, control).await?;
            return Ok(Answer::Done);
        }
        Command::SetProgramTiming { equipment, timing } => {
            order(equipment, ProgramOrder::Time(timing), control).await?;
            return Ok(Answer::Done);
        }
        Command::SetProtocol {
            equipment,
            protocol,
            on,
        } => simulation::Command::Edit(Edit::SetProtocol {
            equipment,
            protocol,
            on,
        }),
        Command::OpenNetwork { address } => {
            network.gate().open(address).await?;
            return Ok(Answer::Done);
        }
        Command::CloseNetwork => {
            network.gate().close().await?;
            return Ok(Answer::Done);
        }
        Command::ListNetworkInterfaces => {
            // It can take a moment on a computer with many of them.
            let found = task::spawn_blocking(interfaces).await;
            let found = found.map_err(|error| error.to_string())?;
            let found = found.map_err(|error| format!("the system does not tell: {error}"))?;
            return Ok(Answer::Interfaces(found));
        }
        Command::ExportAddresses {
            device,
            protocol,
            for_others,
            format,
        } => {
            let mut lists = network.now().to_vec();
            if for_others {
                lists = lists.iter().filter_map(AddressList::for_others).collect();
            }
            lists.retain(|it| protocol.is_none_or(|protocol| it.protocol == protocol));
            let file = address_file(&lists, device.as_ref(), protocol, format);
            return file.map(Answer::File);
        }
        command @ (Command::StartRecording { .. }
        | Command::StopRecording
        | Command::NameBms { .. }
        | Command::ListRecordings
        | Command::OpenRecording { .. }
        | Command::ReadRecording { .. }) => {
            let asked = recordings.carry_out(command).await?;
            return Ok(asked.map_or(Answer::Done, Answer::Recorded));
        }
    };
    let (answer, answered) = oneshot::channel();
    // Nobody may be left to hear the answer, and that is fine.
    let answer = Box::new(|outcome| drop(answer.send(outcome)));
    control.send(Request::Change(command, answer));
    let outcome = answered.await.map_err(|_| "the clock has ended")?;
    outcome.map_err(|refused| refused.to_string())?;
    Ok(Answer::Done)
}

/// What the ports of `equipment` can be connected to. The routes are worked out here, and
/// not on the thread of the clock.
async fn connection_points(
    equipment: &Id,
    control: &Control<Request>,
) -> Result<Vec<PortPoints>, String> {
    let (show, shown) = oneshot::channel();
    control.send(Request::Look(Box::new(move |_, simulation| {
        // The client may have left in the meantime.
        drop(show.send(Arc::clone(simulation.building())));
    })));
    let building = shown.await.map_err(|_| "the clock has ended")?;
    let ports = building.connection_points(equipment)?;
    Ok(ports.into_iter().map(PortPoints::from).collect())
}

/// What `bsim-core addresses` writes for `device`, or for all of them.
fn address_file(
    network: &[AddressList],
    device: Option<&Id>,
    protocol: Option<ProtocolName>,
    format: FileFormat,
) -> Result<String, String> {
    let mut file = Vec::new();
    let written = match device {
        None => match format {
            FileFormat::Csv => write_csv(network, &mut file),
            FileFormat::Json => write_json(network, &mut file),
        },
        Some(device) => {
            let list = network.iter().find(|it| it.device == *device);
            let list = list.ok_or_else(|| match protocol {
                Some(protocol) => format!("{device} cannot be reached there over {protocol}"),
                None => format!("{device} cannot be reached there"),
            })?;
            match format {
                FileFormat::Csv => write_csv([list], &mut file),
                FileFormat::Json => write_json(list, &mut file),
            }
        }
    };
    written.map_err(|error| error.to_string())?;
    String::from_utf8(file).map_err(|error| error.to_string())
}

/// Waits until the order has been carried out.
async fn order(
    equipment: Id,
    order: ProgramOrder,
    control: &Control<Request>,
) -> Result<(), String> {
    let request = |answer| Request::Order {
        equipment,
        order,
        answer,
    };
    ask(control, request).await
}

/// Sends the request that `make` makes, and waits for the answer.
async fn ask(
    control: &Control<Request>,
    make: impl FnOnce(simulation::Done) -> Request,
) -> Result<(), String> {
    let (answer, answered) = oneshot::channel();
    control.send(make(Box::new(|outcome| drop(answer.send(outcome)))));
    answered.await.map_err(|_| "the clock has ended")?
}

/// Knows what the client was told, and finds out what is new.
struct Follower {
    control: Control<Request>,
    network: AddressBook,
    recordings: Arc<Recordings>,
    told: Option<Told>,
}

struct Told {
    building: Arc<Building>,
    network: Arc<[AddressList]>,
    model: Model,
    /// In the order of the points in the model.
    values: Vec<Values>,
    commands: Vec<(PointId, Commands)>,
    room_temperatures: BTreeMap<Id, f64>,
    people_in_rooms: BTreeMap<Id, f64>,
    flows: Vec<(BranchId, Flow)>,
    electricity: Vec<(electric_network::PartId, ElectricFlow)>,
    refrigerant_circuits: Vec<RefrigerantCircuit>,
    frost: BTreeMap<String, FrostNow>,
    cases: BTreeMap<String, CaseNow>,
    /// How much of the activity list.
    activity: usize,
    /// How much each program has said.
    programs: BTreeMap<Id, Known>,
    /// How often the run had gone back to a kept moment.
    returns: u64,
}

/// The rooms where the number is another one than the client knows. `None` when it is so in none.
fn changed_rooms(told: &BTreeMap<Id, f64>, now: &BTreeMap<Id, f64>) -> Option<BTreeMap<Id, f64>> {
    let changed = now.iter().filter(|&(id, it)| told.get(id) != Some(it));
    let changed: BTreeMap<_, _> = changed.map(|(id, &it)| (id.clone(), it)).collect();
    (!changed.is_empty()).then_some(changed)
}

/// What is copied from the simulation between two steps. The rest of the work is
/// done outside the thread of the clock.
pub(crate) struct Picture {
    pub now: Moment,
    pub building: Arc<Building>,
    /// `None` when the building is the one that the client knows.
    pub points: Option<Vec<PointInfo>>,
    /// In the order of the points.
    pub values: Vec<Values>,
    /// Of the points that the network may write.
    pub commands: Vec<(PointId, Commands)>,
    pub weather: WeatherNow,
    pub room_temperatures: BTreeMap<Id, f64>,
    pub people_in_rooms: BTreeMap<Id, f64>,
    pub flows: Vec<(BranchId, Flow)>,
    pub electricity: Vec<(electric_network::PartId, ElectricFlow)>,
    /// The handles of the breakers that switched themselves off.
    pub tripped: Vec<PointId>,
    pub without_power: Vec<Id>,
    pub refrigerant_circuits: Vec<RefrigerantCircuit>,
    /// By the evaporator.
    pub frost: BTreeMap<String, FrostNow>,
    /// By the display case.
    pub cases: BTreeMap<String, CaseNow>,
    pub programs: Vec<(Id, link::Status)>,
    pub equipment_problems: Vec<EquipmentProblem>,
    pub can_undo: bool,
    pub has_unsaved_changes: bool,
    /// What did not match the saved moment that the run started from, if it did.
    pub differences: Option<Arc<[Difference]>>,
    /// The devices with a controller that does not work. [`Self::silent_devices`] says which
    /// do not answer.
    pub silent: Vec<Id>,
    /// What is new in the list.
    pub activity: Vec<Activity>,
    /// How often the run has gone back to a kept moment.
    pub returns: u64,
}

impl Follower {
    fn new(control: Control<Request>, network: AddressBook, recordings: Arc<Recordings>) -> Self {
        Self {
            control,
            network,
            recordings,
            told: None,
        }
    }

    /// The messages that bring the client up to date. `None` when the clock has
    /// ended.
    async fn news(&mut self) -> Option<Vec<ServerMessage>> {
        let picture = self.look().await?;
        let status = self.control.status();
        let network = self.network.now();
        let silent = picture.silent_devices(&self.network, &network);
        let mut messages = Vec::new();
        let mut changes = None;

        if let Some(points) = picture.points {
            let differences = picture.differences.as_deref();
            let model = Model {
                // A moment may be from before someone changed it in the building.
                start: picture.now.start(),
                differences: differences.map(|it| it.iter().map(ToString::to_string).collect()),
                ..Model::new(&picture.building, points, network.to_vec())
            };
            match &mut self.told {
                None => {
                    messages.push(ServerMessage::Model(Box::new(model.clone())));
                    self.told = Some(Told {
                        building: picture.building,
                        network: Arc::clone(&network),
                        model,
                        values: Vec::new(),
                        commands: Vec::new(),
                        room_temperatures: BTreeMap::new(),
                        people_in_rooms: BTreeMap::new(),
                        flows: Vec::new(),
                        electricity: Vec::new(),
                        refrigerant_circuits: Vec::new(),
                        frost: BTreeMap::new(),
                        cases: BTreeMap::new(),
                        activity: 0,
                        programs: BTreeMap::new(),
                        returns: picture.returns,
                    });
                }
                Some(told) => {
                    changes = Some(model.changes_since(&told.model));
                    told.building = picture.building;
                    told.network = Arc::clone(&network);
                    told.model = model;
                    // Every point may have moved in the list, so tell them all.
                    told.values.clear();
                    told.commands.clear();
                    told.flows.clear();
                    told.electricity.clear();
                }
            }
        }
        let told = self.told.as_mut()?;
        let went_back = told.returns != picture.returns;
        if went_back {
            // All of this is of a time that does not count any more.
            told.returns = picture.returns;
            told.values.clear();
            told.commands.clear();
            told.room_temperatures.clear();
            told.people_in_rooms.clear();
            told.flows.clear();
            told.electricity.clear();
            told.refrigerant_circuits.clear();
            told.frost.clear();
            told.cases.clear();
            told.activity = 0;
        }
        // A device gets its address a moment after it came to the building.
        if !Arc::ptr_eq(&told.network, &network) {
            told.model.network = network.to_vec();
            told.network = network;
            let changes = changes.get_or_insert_with(ModelChanges::default);
            changes.network = Some(told.model.network.clone());
        }

        let points = told.model.points.iter().zip(&picture.values).enumerate();
        let points = points
            .filter(|&(i, (_, values))| told.values.get(i) != Some(values))
            .map(|(_, (point, &values))| (point.id.clone(), values.into()))
            .collect();
        told.values = picture.values;
        let commands = picture.commands.iter().enumerate();
        let priorities: BTreeMap<_, _> = commands
            .filter(|&(i, it)| told.commands.get(i) != Some(it))
            .map(|(_, (id, commands))| (id.clone(), commands.into()))
            .collect();
        told.commands = picture.commands;
        let temperatures = changed_rooms(&told.room_temperatures, &picture.room_temperatures);
        told.room_temperatures = picture.room_temperatures;
        let people = changed_rooms(&told.people_in_rooms, &picture.people_in_rooms);
        told.people_in_rooms = picture.people_in_rooms;
        let flows = picture.flows.iter().enumerate();
        let flows: BTreeMap<_, _> = flows
            .filter(|&(i, it)| told.flows.get(i) != Some(it))
            .map(|(_, (id, flow))| (id.to_string(), *flow))
            .collect();
        told.flows = picture.flows;
        let electricity = picture.electricity.iter().enumerate();
        let electricity: BTreeMap<_, _> = electricity
            .filter(|&(i, it)| told.electricity.get(i) != Some(it))
            .map(|(_, (id, flow))| (id.to_string(), *flow))
            .collect();
        told.electricity = picture.electricity;
        let circuits = picture.refrigerant_circuits;
        let circuits = (circuits != told.refrigerant_circuits).then(|| {
            told.refrigerant_circuits.clone_from(&circuits);
            circuits
        });
        let frost = (picture.frost != told.frost).then(|| {
            told.frost.clone_from(&picture.frost);
            picture.frost
        });
        let cases = (picture.cases != told.cases).then(|| {
            told.cases.clone_from(&picture.cases);
            picture.cases
        });
        told.activity += picture.activity.len();
        let programs = picture.programs.into_iter().map(|(equipment, status)| {
            let known = told.programs.entry(equipment.clone()).or_default();
            Program::new(equipment, status, known)
        });
        let programs = programs.collect();

        let Access {
            open_on,
            not_served,
        } = self.network.gate().now();
        messages.push(ServerMessage::State(Box::new(State {
            time: picture.now.date_time(),
            seconds: picture.now.seconds(),
            mode: ClockMode::from(status.mode),
            true_speed: status.true_speed,
            held_by: status.held_by,
            can_undo: picture.can_undo,
            has_unsaved_changes: picture.has_unsaved_changes,
            weather: picture.weather,
            programs,
            equipment_problems: picture.equipment_problems,
            silent,
            open_on,
            not_served,
            model: changes,
            went_back,
            points,
            priorities: (!priorities.is_empty()).then_some(priorities),
            room_temperatures: temperatures,
            people_in_rooms: people,
            flows: (!flows.is_empty()).then_some(flows),
            electricity: (!electricity.is_empty()).then_some(electricity),
            tripped: picture.tripped,
            without_power: picture.without_power,
            refrigerant_circuits: circuits,
            frost,
            cases,
            activity: picture.activity.into_iter().map(Into::into).collect(),
            recording: self.recordings.now(),
        })));
        Some(messages)
    }

    async fn look(&self) -> Option<Picture> {
        let told = self.told.as_ref();
        let building = told.map(|told| Arc::clone(&told.building));
        let (activity, returns) = told.map_or((0, 0), |told| (told.activity, told.returns));

        let (show, shown) = oneshot::channel();
        self.control
            .send(Request::Look(Box::new(move |now, simulation| {
                let is_same_run = simulation.returns() == returns;
                let activity = if is_same_run { activity } else { 0 };
                let picture = Picture::take(now, simulation, building.as_ref(), activity);
                // The client may have left in the meantime.
                drop(show.send(picture));
            })));
        shown.await.ok()
    }
}

impl Picture {
    /// The devices that do not answer on the network, in the order of the building.
    /// `lists` is what `network` says now.
    pub fn silent_devices(&self, network: &AddressBook, lists: &[AddressList]) -> Vec<Id> {
        // The program of a device with a server of its own answers, or does not, whatever it
        // says over the equipment link.
        let own_server = |id: &Id| lists.iter().any(|it| it.own_server && it.device == *id);
        // One behind a gateway is only reached through that.
        let is_cut_off = |id: &Id| {
            let mut its_own = lists.iter().filter(|it| it.device == *id).peekable();
            let behind_silent = |it: &AddressList| {
                it.gateway
                    .as_ref()
                    .is_some_and(|it| self.silent.contains(it))
            };
            its_own.peek().is_some() && its_own.all(behind_silent)
        };
        let silent = self.building.equipment().iter().map(|it| &it.id);
        let silent = silent.filter(|&id| match own_server(id) {
            true => !network.answers(id),
            false => self.silent.contains(id) || is_cut_off(id),
        });
        silent.cloned().collect()
    }

    /// For a client that knows this `building` and this much of the `activity`.
    pub fn take(
        now: Moment,
        simulation: &Simulation,
        building: Option<&Arc<Building>>,
        activity: usize,
    ) -> Self {
        let points = simulation.points();
        let is_known = building.is_some_and(|it| Arc::ptr_eq(it, simulation.building()));
        let infos = || {
            points.iter().map(|(device, spec, _)| {
                let id = PointId::new(device.clone(), spec.value.id.clone());
                PointInfo::new(id, spec)
            })
        };
        let programs = simulation.programs().iter().filter_map(|(id, program)| {
            let status = program.status.clone()?;
            Some((id.clone(), status))
        });
        let air = simulation.air_passing();
        let air = air.map(|(id, passing)| (id.clone(), Flow::of_air(passing)));
        let water = simulation.water_passing();
        let water = water.map(|(id, passing)| (id.clone(), Flow::of_water(passing)));
        let electricity = simulation.electricity_passing();
        let devices = simulation.building().equipment().iter().map(|it| &it.id);
        let without_power = devices.clone().filter(|id| !simulation.has_power(id));
        let silent = devices.filter(|id| simulation.is_silent(id));
        Self {
            now,
            building: Arc::clone(simulation.building()),
            points: (!is_known).then(|| infos().collect()),
            values: points.iter().map(|(_, _, values)| values).collect(),
            commands: points.commands_of_all().collect(),
            weather: WeatherNow::new(simulation.building(), simulation.outdoors()),
            // Smaller changes cannot be seen.
            room_temperatures: simulation
                .rooms()
                .map(|it| (it.id.clone(), (it.temperature * 100.0).round() / 100.0))
                .collect(),
            people_in_rooms: simulation
                .people(now)
                .map(|(id, people)| (id.clone(), people))
                .collect(),
            flows: air.chain(water).collect(),
            electricity: electricity
                .map(|(id, flow)| (id.clone(), flow.into()))
                .collect(),
            tripped: simulation.tripped().cloned().collect(),
            without_power: without_power.cloned().collect(),
            refrigerant_circuits: simulation
                .refrigerant_circuits()
                .iter()
                .map(RefrigerantCircuit::new)
                .collect(),
            frost: simulation
                .coils()
                .map(|it| (it.id.to_string(), FrostNow::new(&it)))
                .collect(),
            cases: simulation
                .cases()
                .map(|it| (it.id.to_string(), CaseNow::new(&it)))
                .collect(),
            programs: programs.collect(),
            equipment_problems: simulation
                .equipment_problems()
                .iter()
                .cloned()
                .map(EquipmentProblem::from)
                .collect(),
            can_undo: simulation.can_undo(),
            has_unsaved_changes: simulation.has_unsaved_changes(),
            differences: simulation.differences().cloned(),
            silent: silent.cloned().collect(),
            // The list is shorter again after the run has gone back.
            activity: points.activity().get(activity..).unwrap_or(&[]).to_vec(),
            returns: simulation.returns(),
        }
    }
}
