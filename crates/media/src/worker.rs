//! A process that carries calls on one port. It does what the supervisor tells it, and
//! ends when it cannot any more: a new one is the only thing that helps then.

use std::{collections::HashMap, future::Future, process, time::Duration};

use anyhow::{Result, bail};
use mediasoup::prelude::WorkerManager;
use tokio::{
    io::{BufReader, stdin},
    sync::mpsc,
    time::{sleep, timeout},
};
use veyvox_domain::ids::ConversationId;
use veyvox_link::process::ORDERS;
use veyvox_protocol::media::{FromMedia, Peer, ToMedia};

use crate::{
    EVENTS, addresses::Addresses, call::Call, config::Config, engine::Engine, write_events,
};

/// What the command line says for a worker.
pub const ARGUMENT: &str = "worker";
/// How often the media thread is asked whether it is still there.
const CHECK_EVERY: Duration = Duration::from_secs(5);
/// It answers within milliseconds. One that needs this long is stuck.
const STUCK: Duration = Duration::from_secs(10);

/// Carries calls until the supervisor is gone.
pub async fn run(config: Config) -> Result<()> {
    let engine = Engine::start(&WorkerManager::new(), &config).await?;
    let (events, written) = mpsc::channel(EVENTS);
    let writer = tokio::spawn(write_events(written));
    events.send(FromMedia::Started).await?;

    // A task of its own, because everything else waits for that thread too.
    let media = engine.worker.clone();
    tokio::spawn(async move {
        until_stuck(|| async { media.dump().await.is_ok() }).await;
        tracing::error!("the media thread is stuck");
        // Not `exit`, which cleans up and may wait for that thread.
        process::abort();
    });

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

/// Ends once something does not answer any more, or not well. A stuck thread says nothing by
/// itself, and whoever is in its calls would wait forever.
async fn until_stuck<Answer: Future<Output = bool>>(is_fine: impl Fn() -> Answer) {
    loop {
        sleep(CHECK_EVERY).await;
        if !timeout(STUCK, is_fine()).await.unwrap_or(false) {
            return;
        }
    }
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
            // Somebody would stay unmuted, or in a call they left.
            bail!("a call does not get to what it is told");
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

#[cfg(test)]
mod tests {
    use std::{cell::Cell, future::pending};

    use tokio::time::Instant;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn something_that_stops_answering_is_noticed_and_nothing_else() {
        let begin = Instant::now();
        let asked = Cell::new(0);

        until_stuck(|| async {
            asked.set(asked.get() + 1);
            if asked.get() == 100 {
                pending::<()>().await;
            }
            // Slow is not stuck.
            sleep(STUCK / 2).await;
            true
        })
        .await;

        assert_eq!(asked.get(), 100);
        assert_eq!(begin.elapsed(), CHECK_EVERY * 100 + STUCK / 2 * 99 + STUCK);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_that_is_an_error_is_enough() {
        until_stuck(|| async { false }).await;
    }
}
