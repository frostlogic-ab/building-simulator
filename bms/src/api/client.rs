//! One connected client.
//!
//! It looks at the BMS itself when something has changed and it is ready for the
//! next message. A slow client therefore gets fewer pictures, and never old ones
//! that were kept for it.

use std::sync::Arc;
use std::time::Duration;

use bsim_local_api::{Socket, close, id_of, send};
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use tokio::select;
use tokio::time::{MissedTickBehavior, interval};
use tokio_tungstenite::tungstenite::{Error, Message};

use super::protocol::{ClientMessage, ServerMessage};
use super::{Answer, Handle};

/// The shortest time between two states. At a high speed the BMS reads more often
/// than anyone can see.
const STATE_INTERVAL: Duration = Duration::from_millis(50);

/// Serves a client until it leaves or the BMS ends.
pub async fn serve(
    mut socket: Socket,
    project: Arc<ServerMessage>,
    mut handle: Handle,
) -> Result<(), Error> {
    send(&mut socket, &*project).await?;
    // Before the loop, so that a state comes before the answer to any command.
    handle.changes.mark_unchanged();
    let Some(mut told) = handle.look().await else {
        return Ok(());
    };
    send(&mut socket, &ServerMessage::State(Box::new(told.clone()))).await?;

    let mut ticks = interval(STATE_INTERVAL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Those that take long. The client gets its states in the meantime.
    let mut searches = FuturesUnordered::new();
    loop {
        select! {
            _ = ticks.tick() => {
                match handle.changes.has_changed() {
                    Ok(false) => continue,
                    Ok(true) => handle.changes.mark_unchanged(),
                    Err(_) => return Ok(()),
                }
                let Some(state) = handle.look().await else {
                    return Ok(());
                };
                let news = state.since(&told);
                told = state;
                send(&mut socket, &ServerMessage::State(Box::new(news))).await?;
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
                    Ok(ClientMessage { command, .. }) if command.is_search() => {
                        let handle = handle.clone();
                        searches.push(async move { (id, handle.carry_out(command).await) });
                        continue;
                    }
                    Ok(message) => handle.carry_out(message.command).await,
                    Err(error) => Err(error.to_string()),
                };
                send(&mut socket, &answer_to(id, done).await).await?;
            }
            Some((id, done)) = searches.next() => {
                send(&mut socket, &answer_to(id, done).await).await?;
            }
        }
    }
}

async fn answer_to(id: u32, done: Result<Answer, String>) -> ServerMessage {
    match done {
        Ok(Answer::Done) => ServerMessage::Accepted { id },
        Ok(Answer::Trend(reading)) => match reading.done().await {
            Ok(trend) => ServerMessage::Trend {
                id,
                times_ms: trend.times,
                values: trend.values,
            },
            Err(reason) => ServerMessage::Refused { id, reason },
        },
        Ok(Answer::Found(devices)) => ServerMessage::Found { id, devices },
        Ok(Answer::Untrusted(certificate)) => ServerMessage::Untrusted { id, certificate },
        Err(reason) => ServerMessage::Refused { id, reason },
    }
}
