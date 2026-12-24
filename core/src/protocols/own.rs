//! The servers in programs of your own. Nothing can be seen of them from here but whether
//! they answer, so they are asked now and then, as any program on the network could.

use std::time::Duration;

use futures_util::future::join_all;
use tokio::sync::watch;
use tokio::{select, time};

use super::{AddressList, Answering, Device, modbus};
use crate::equipment::description::OwnServer;
use crate::model::Id;

/// From one question to the next, in real time. A server also has this long to answer.
const INTERVAL: Duration = Duration::from_secs(1);

/// A server that must be there.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Server {
    device: Id,
    /// `None` when the simulator listens at its address for another device. An answer from
    /// there would not be from the program.
    server: Option<OwnServer>,
}

/// The servers of all `devices` that have one, when every device is where `lists` says.
pub(super) fn servers(devices: &[Device], lists: &[AddressList]) -> Vec<Server> {
    let ours = |id: &Id| {
        let mut own = lists.iter().filter(|it| it.own_server);
        let own = own.find(|it| it.device == *id);
        let mut others = lists.iter().filter(|it| !it.own_server);
        // The same number is another port in a protocol that does not use TCP.
        let place = |it: &AddressList| (it.protocol, it.host, it.port);
        own.is_some_and(|own| others.any(|it| place(it) == place(own)))
    };
    let servers = devices.iter().filter_map(|it| {
        let server = it.own_server.clone()?;
        Some(Server {
            device: it.id.clone(),
            server: (!ours(&it.id)).then_some(server),
        })
    });
    servers.collect()
}

/// Asks all `servers` once a second whether they are there, for as long as devices are
/// followed.
pub(super) async fn ask(
    mut servers: watch::Receiver<Vec<Server>>,
    answering: watch::Sender<Answering>,
) {
    loop {
        let now = servers.borrow_and_update().clone();
        let asked = now.iter().map(|it| async {
            let answers = match &it.server {
                Some(server) => time::timeout(INTERVAL, answers(server)).await,
                None => Ok(false),
            };
            (it.device.clone(), answers.unwrap_or(false))
        });
        let found: Answering = join_all(asked).await.into_iter().collect();
        answering.send_replace(found);
        select! {
            () = time::sleep(INTERVAL), if !now.is_empty() => {}
            changed = servers.changed() => if changed.is_err() {
                return;
            }
        }
    }
}

async fn answers(server: &OwnServer) -> bool {
    match server {
        OwnServer::ModbusTcp(server) => modbus::answers(server).await,
    }
}
