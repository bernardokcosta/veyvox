//! Carries real-time games: what one player does reaches the others, or the rules of the
//! game that are calculated here 128 times a second.
//!
//! The server starts this program, tells it who may enter which room, and hears from
//! it what games say. It knows no accounts and has no database.

mod config;
mod congestion;
mod connection;
mod door;
mod pace;
mod relay;
mod room;
mod rooms;
mod simulation;
mod stun;
mod wire;

use std::sync::Arc;

use anyhow::Result;
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader, BufWriter},
    net::UdpSocket,
    sync::mpsc,
};
use veyvox_protocol::play::FromPlay;

pub use crate::{
    config::Config,
    wire::{HEADER, MAX_FAST, MAX_RELIABLE, MAX_SEATS},
};
use crate::{door::Door, rooms::Rooms, simulation::Simulations};

/// Events that wait to be written.
const EVENTS: usize = 4096;

/// Does what `orders` say until they end, and writes what happens to `news`.
///
/// # Errors
///
/// Fails if the port cannot be used, or if an order makes no sense.
pub async fn run(
    config: Config,
    orders: impl AsyncRead + Unpin,
    news: impl AsyncWrite + Unpin + Send + 'static,
) -> Result<()> {
    let (door, certificate) = Door::open(config)?;
    let relay = relay::open().await?;
    let stun = UdpSocket::bind(&*config.addresses(config.stun_port)).await;
    if let Err(error) = &stun {
        tracing::warn!(%error, port = config.stun_port, "players are not told their address");
    }
    let stun = stun.ok();
    let (events, written) = mpsc::channel(EVENTS);
    let rooms = Arc::new(Rooms::new(Simulations::new()?, events.clone()));

    let started = FromPlay::Started {
        port: door.port(),
        relay_port: relay.local_addr()?.port(),
        stun_port: match &stun {
            Some(socket) => Some(socket.local_addr()?.port()),
            None => None,
        },
        certificate,
    };
    tracing::info!("games on UDP port {}", door.port());

    let writer = tokio::spawn(write_events(news, written));
    events.send(started).await?;
    let door = tokio::spawn(door.keep(rooms.clone(), events));
    let relay = tokio::spawn(relay::keep(relay, rooms.clone()));
    let stun = stun.map(|socket| tokio::spawn(stun::keep(socket)));

    let mut orders = BufReader::new(orders);
    let result = loop {
        match veyvox_link::read(&mut orders).await {
            Ok(Some(order)) => rooms.obey(order),
            // The server is gone.
            Ok(None) => break Ok(()),
            Err(error) => break Err(error.into()),
        }
    };

    for task in [door, relay].into_iter().chain(stun) {
        task.abort();
    }
    writer.abort();
    result
}

async fn write_events(
    sink: impl AsyncWrite + Unpin,
    mut events: mpsc::Receiver<FromPlay>,
) -> std::io::Result<()> {
    let mut sink = BufWriter::new(sink);
    while let Some(event) = events.recv().await {
        veyvox_link::write(&mut sink, &event).await?;
        while let Ok(event) = events.try_recv() {
            veyvox_link::write(&mut sink, &event).await?;
        }
        sink.flush().await?;
    }
    Ok(())
}
