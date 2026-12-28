//! Carries voice, cameras and screens. The server starts it, tells it who is in which
//! call, and hands on what clients say about their media. It knows no accounts, has
//! no database, and lives as long as the server does.

mod addresses;
mod call;
mod codecs;
mod config;
mod sound;
mod workers;

use std::{collections::HashMap, env, sync::Arc};

use anyhow::Result;
use mediasoup::prelude::WorkerManager;
use tokio::{
    io::{AsyncWriteExt as _, BufReader, BufWriter, stdin, stdout},
    sync::mpsc,
};
use tracing_subscriber::EnvFilter;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::media::{FromMedia, MediaEvent, Peer, ToMedia};

use crate::{addresses::Addresses, call::Call, config::Config, workers::MediaWorker};

/// Orders that wait for a call. One that does not get to them is stuck.
const ORDERS: usize = 1024;
/// Events that wait to be written.
const EVENTS: usize = 4096;

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let config = Config::from_env(|name| env::var(name).ok())?;
    let manager = WorkerManager::new();
    let workers = MediaWorker::start_all(&manager, &config).await?;
    tracing::info!(
        "voice and video on ports {} to {}",
        config.port,
        config.port + config.workers - 1
    );

    let (events, written) = mpsc::channel(EVENTS);
    let writer = tokio::spawn(write_events(written));
    events.send(FromMedia::Started).await?;

    let mut calls = Calls {
        workers,
        addresses: Addresses::new(&config.public_hosts),
        events,
        open: HashMap::new(),
        rooms: HashMap::new(),
    };
    let mut orders = BufReader::new(stdin());
    while let Some(order) = veyvox_link::read(&mut orders).await? {
        calls.pass_on(order).await;
    }

    // The server is gone.
    drop(calls);
    writer.abort();
    Ok(())
}

async fn write_events(mut events: mpsc::Receiver<FromMedia>) -> std::io::Result<()> {
    let mut sink = BufWriter::new(stdout());
    while let Some(event) = events.recv().await {
        veyvox_link::write(&mut sink, &event).await?;
        while let Ok(event) = events.try_recv() {
            veyvox_link::write(&mut sink, &event).await?;
        }
        sink.flush().await?;
    }
    Ok(())
}

/// The calls that are going on.
struct Calls {
    workers: Vec<Arc<MediaWorker>>,
    addresses: Addresses,
    events: mpsc::Sender<FromMedia>,
    open: HashMap<ConversationId, OpenCall>,
    rooms: HashMap<Peer, ConversationId>,
}

struct OpenCall {
    orders: mpsc::Sender<ToMedia>,
    worker: usize,
    people: usize,
}

impl Calls {
    async fn pass_on(&mut self, order: ToMedia) {
        let peer = match &order {
            ToMedia::Enter { peer, room, .. } => {
                if let Err(error) = self.open_for(*peer, *room).await {
                    tracing::error!(%error, "a call cannot be opened");
                    let event = MediaEvent::Unavailable;
                    drop(
                        self.events
                            .send(FromMedia::Tell { peer: *peer, event })
                            .await,
                    );
                    return;
                }
                *peer
            }
            ToMedia::Allow { peer, .. }
            | ToMedia::Leave { peer }
            | ToMedia::Ask { peer, .. }
            | ToMedia::Sound { peer, .. } => *peer,
        };

        let is_leaving = matches!(order, ToMedia::Leave { .. });
        let Some(room) = self.rooms.get(&peer).copied() else {
            return;
        };
        if let Some(call) = self.open.get(&room)
            && call.orders.try_send(order).is_err()
        {
            tracing::error!("a call does not get to what it is told");
        }
        if is_leaving {
            self.close_for(peer, room);
        }
    }

    /// Opens a call for the first one in it, on the thread that has the least to do.
    async fn open_for(&mut self, peer: Peer, room: ConversationId) -> Result<()> {
        if let Some(call) = self.open.get_mut(&room) {
            call.people += 1;
            self.rooms.insert(peer, room);
            return Ok(());
        }

        let mut load = vec![0; self.workers.len()];
        for call in self.open.values() {
            if let Some(people) = load.get_mut(call.worker) {
                *people += call.people;
            }
        }
        let (index, worker) = self
            .workers
            .iter()
            .enumerate()
            .min_by_key(|(index, _)| load.get(*index).copied())
            .ok_or_else(|| anyhow::anyhow!("no worker runs"))?;

        let call = Call::new(
            worker.open_router().await?,
            worker.server.clone(),
            self.addresses.clone(),
            self.events.clone(),
        );
        let (orders, waiting) = mpsc::channel(ORDERS);
        tokio::spawn(call.run(waiting));
        self.open.insert(
            room,
            OpenCall {
                orders,
                worker: index,
                people: 1,
            },
        );
        self.rooms.insert(peer, room);
        Ok(())
    }

    fn close_for(&mut self, peer: Peer, room: ConversationId) {
        self.rooms.remove(&peer);
        if let Some(call) = self.open.get_mut(&room) {
            call.people -= 1;
            if call.people == 0 {
                self.open.remove(&room);
            }
        }
    }
}
