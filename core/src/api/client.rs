//! One connected client.
//!
//! Each client looks at the simulation itself, when it is ready for the next
//! message. A slow client therefore gets fewer pictures of the state, never old
//! ones that were kept for it. Events are not lost, because the simulation keeps
//! the activity list and the client knows how far it has read. Nothing in the
//! simulation ever waits for a client.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde::de::IgnoredAny;
use tokio::net::TcpStream;
use tokio::select;
use tokio::sync::oneshot;
use tokio::time::{Instant, MissedTickBehavior, interval_at};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error, Message};

use super::protocol::{
    ClientMessage, ClockMode, Command, Model, PointInfo, Program, ServerMessage, State,
};
use crate::clock::{Control, Moment};
use crate::model::Building;
use crate::points::{Activity, PointId, Sender, Values};
use crate::simulation::{self, Request, Simulation};

/// The time between two states: 20 a second.
const STATE_INTERVAL: Duration = Duration::from_millis(50);

/// Serves a client until it leaves or the clock ends.
pub async fn serve(
    mut socket: WebSocketStream<TcpStream>,
    control: Control<Request>,
) -> Result<(), Error> {
    let mut follower = Follower::new(control.clone());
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
                    Ok(message) => carry_out(message.command, &control).await,
                    Err(error) => Err(error.to_string()),
                };
                let answer = match done {
                    Ok(()) => ServerMessage::Accepted { id },
                    Err(reason) => ServerMessage::Refused { id, reason },
                };
                send(&mut socket, &answer).await?;
            }
        }
    }
}

async fn send_all(
    socket: &mut WebSocketStream<TcpStream>,
    messages: &[ServerMessage],
) -> Result<(), Error> {
    for message in messages {
        send(socket, message).await?;
    }
    Ok(())
}

async fn send(
    socket: &mut WebSocketStream<TcpStream>,
    message: &ServerMessage,
) -> Result<(), Error> {
    let text = serde_json::to_string(message).expect("every message fits in JSON");
    socket.send(Message::text(text)).await
}

/// Ends the connection with a client that does not follow the protocol.
async fn close(socket: &mut WebSocketStream<TcpStream>, reason: &'static str) -> Result<(), Error> {
    let frame = CloseFrame {
        code: CloseCode::Policy,
        reason: reason.into(),
    };
    socket.close(Some(frame)).await
}

/// The id of a message, also when its command makes no sense. Without one there
/// is nothing to answer to.
fn id_of(text: &str) -> Option<u32> {
    #[derive(Deserialize)]
    struct AnyMessage {
        id: u32,
        #[serde(rename = "command")]
        _command: IgnoredAny,
    }
    let message: AnyMessage = serde_json::from_str(text).ok()?;
    Some(message.id)
}

/// Waits until the command is applied. The error says why it was refused.
async fn carry_out(command: Command, control: &Control<Request>) -> Result<(), String> {
    let command = match command {
        Command::SetMode { mode } => {
            control.set_mode(mode.try_into()?);
            return Ok(());
        }
        Command::Write { point, value } => simulation::Command::Write {
            who: Sender::You,
            point,
            value,
        },
        Command::SetHand { point, value } => simulation::Command::SetHand { point, value },
        Command::SetAuto { point } => simulation::Command::SetAuto { point },
    };
    let (answer, answered) = oneshot::channel();
    // Nobody may be left to hear the answer, and that is fine.
    let answer = Box::new(|outcome| drop(answer.send(outcome)));
    control.send(Request::Change(command, answer));
    let outcome = answered.await.map_err(|_| "the clock has ended")?;
    outcome.map_err(|refused| refused.to_string())
}

/// Knows what the client was told, and finds out what is new.
struct Follower {
    control: Control<Request>,
    told: Option<Told>,
}

struct Told {
    building: Arc<Building>,
    model: Model,
    /// In the order of the points in the model.
    values: Vec<Values>,
    /// How much of the activity list.
    activity: usize,
}

/// What is copied from the simulation between two steps. The rest of the work is
/// done outside the thread of the clock.
struct Picture {
    now: Moment,
    building: Arc<Building>,
    /// `None` when the building is the one that the client knows.
    points: Option<Vec<PointInfo>>,
    /// In the order of the points.
    values: Vec<Values>,
    programs: Vec<Program>,
    /// What is new in the list.
    activity: Vec<Activity>,
}

impl Follower {
    fn new(control: Control<Request>) -> Self {
        Self {
            control,
            told: None,
        }
    }

    /// The messages that bring the client up to date. `None` when the clock has
    /// ended.
    async fn news(&mut self) -> Option<Vec<ServerMessage>> {
        let picture = self.look().await?;
        let status = self.control.status();
        let mut messages = Vec::new();
        let mut changes = None;

        if let Some(points) = picture.points {
            let model = Model::new(&picture.building, points);
            match &mut self.told {
                None => {
                    messages.push(ServerMessage::Model(Box::new(model.clone())));
                    self.told = Some(Told {
                        building: picture.building,
                        model,
                        values: Vec::new(),
                        activity: 0,
                    });
                }
                Some(told) => {
                    changes = Some(model.changes_since(&told.model));
                    told.building = picture.building;
                    told.model = model;
                    // Every point may have moved in the list, so tell them all.
                    told.values.clear();
                }
            }
        }
        let told = self.told.as_mut()?;

        let points = told.model.points.iter().zip(&picture.values).enumerate();
        let points = points
            .filter(|&(i, (_, values))| told.values.get(i) != Some(values))
            .map(|(_, (point, &values))| (point.id.clone(), values.into()))
            .collect();
        told.values = picture.values;
        told.activity += picture.activity.len();

        messages.push(ServerMessage::State(Box::new(State {
            time: picture.now.date_time(),
            seconds: picture.now.seconds(),
            mode: ClockMode::from(status.mode),
            true_speed: status.true_speed,
            held_by: status.held_by,
            programs: picture.programs,
            model: changes,
            points,
            activity: picture.activity.into_iter().map(Into::into).collect(),
        })));
        Some(messages)
    }

    async fn look(&self) -> Option<Picture> {
        let told = self.told.as_ref();
        let building = told.map(|told| Arc::clone(&told.building));
        let activity = told.map_or(0, |told| told.activity);

        let (show, shown) = oneshot::channel();
        self.control
            .send(Request::Look(Box::new(move |now, simulation| {
                let picture = Picture::take(now, simulation, building.as_ref(), activity);
                // The client may have left in the meantime.
                drop(show.send(picture));
            })));
        shown.await.ok()
    }
}

impl Picture {
    /// For a client that knows this `building` and this much of the `activity`.
    fn take(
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
            Some(Program::new(id.clone(), status))
        });
        Self {
            now,
            building: Arc::clone(simulation.building()),
            points: (!is_known).then(|| infos().collect()),
            values: points.iter().map(|(_, _, values)| values).collect(),
            programs: programs.collect(),
            activity: points.activity()[activity..].to_vec(),
        }
    }
}
