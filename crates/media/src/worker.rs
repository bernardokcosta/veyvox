//! A process that carries calls on one port. It does what the supervisor tells it, and
//! ends when it cannot any more: a new one is the only thing that helps then.

use std::collections::HashMap;

use anyhow::Result;
use mediasoup::prelude::WorkerManager;
use tokio::{
    io::{BufReader, stdin},
    sync::mpsc,
};
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::media::{FromMedia, Peer, ToMedia};

use crate::{
    EVENTS, addresses::Addresses, call::Call, config::Config, engine::Engine, write_events,
};

/// What the command line says for a worker.
pub const ARGUMENT: &str = "worker";
/// Orders that wait for a call. One that does not get to them is stuck.
const ORDERS: usize = 1024;

/// Carries calls until the supervisor is gone.
pub async fn run(config: Config) -> Result<()> {
    let engine = Engine::start(&WorkerManager::new(), &config).await?;
    let (events, written) = mpsc::channel(EVENTS);
    let writer = tokio::spawn(write_events(written));
    events.send(FromMedia::Started).await?;

    let mut calls = Calls {
        engine,
        addresses: Addresses::new(&config.public_hosts),
        events,
        open: HashMap::new(),
        rooms: HashMap::new(),
    };
    let mut orders = BufReader::new(stdin());
    while let Some(order) = veyvox_link::read(&mut orders).await? {
        calls.pass_on(order).await?;
    }

    drop(calls);
    writer.abort();
    Ok(())
}

/// The calls this process carries.
struct Calls {
    engine: Engine,
    addresses: Addresses,
    events: mpsc::Sender<FromMedia>,
    open: HashMap<ConversationId, OpenCall>,
    rooms: HashMap<Peer, ConversationId>,
}

struct OpenCall {
    orders: mpsc::Sender<ToMedia>,
    people: usize,
}

impl Calls {
    async fn pass_on(&mut self, order: ToMedia) -> Result<()> {
        let peer = order.peer();
        if let ToMedia::Enter { room, .. } = order {
            self.open_for(peer, room).await?;
        }

        let is_leaving = matches!(order, ToMedia::Leave { .. });
        let Some(room) = self.rooms.get(&peer).copied() else {
            return Ok(());
        };
        if let Some(call) = self.open.get(&room)
            && call.orders.try_send(order).is_err()
        {
            tracing::error!("a call does not get to what it is told");
        }
        if is_leaving {
            self.close_for(peer, room);
        }
        Ok(())
    }

    /// Opens a call for the first one in it.
    async fn open_for(&mut self, peer: Peer, room: ConversationId) -> Result<()> {
        if let Some(call) = self.open.get_mut(&room) {
            call.people += 1;
        } else {
            let call = Call::new(
                self.engine.open_router().await?,
                self.engine.server.clone(),
                self.addresses.clone(),
                self.events.clone(),
            );
            let (orders, waiting) = mpsc::channel(ORDERS);
            tokio::spawn(call.run(waiting));
            self.open.insert(room, OpenCall { orders, people: 1 });
        }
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
