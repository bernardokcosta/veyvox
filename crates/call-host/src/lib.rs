//! Carries the calls of this computer or phone: it opens microphones, speakers, cameras and
//! screens, and the connections of a call. The app tells it what to do, and hears from it what
//! happens, see [`veyvox_call::engine`]. It also plays films and songs, see
//! [`veyvox_call::player`], and makes films lighter before they are sent, see [`lighter()`].
//!
//! On a computer it is a program of its own, `veyvox-call`, because it is full of what others
//! wrote: drivers of graphics cards and devices, and the WebRTC of Chromium. If one of them
//! fails, the app goes on, and starts this again. On a phone it works inside the app, which
//! may have no other programs. It decides nothing and keeps nothing.

mod canvas;
mod capture;
mod clips;
mod devices;
mod echo;
mod engine;
mod keeper;
mod lighter;
mod microphone;
mod news;
mod player;
mod room;
mod samples;
mod speakers;
mod usual;
mod voices;

use anyhow::{Result, bail};
use tokio::sync::mpsc;
pub use veyvox_audio::ProcessId;
use veyvox_call::{
    engine::{EngineNews, EngineOrder},
    player::{PlayerNews, PlayerOrder},
};

pub use crate::lighter::lighter;
use crate::{engine::Engine, news::News, player::Player};

/// News that wait to be read. The app always reads them.
pub const NEWS: usize = 4096;

/// Carries calls until nobody gives orders any more. What `app` plays is no part of a shared
/// screen. There can be one of these at a time.
///
/// # Errors
///
/// If something fails that calls cannot do without, or nobody reads the news.
pub async fn carry(
    app: ProcessId,
    orders: mpsc::Receiver<EngineOrder>,
    news: mpsc::Sender<EngineNews>,
) -> Result<()> {
    let news = News::new(news);
    let mut engine = Engine::new(news.clone(), app)?;
    work(orders, &news, |order| engine.order(order)).await
}

/// Plays films and songs until nobody gives orders any more.
///
/// # Errors
///
/// As [`carry`].
pub async fn play(
    orders: mpsc::Receiver<PlayerOrder>,
    news: mpsc::Sender<PlayerNews>,
) -> Result<()> {
    let news = News::new(news);
    let mut player = Player::new(news.clone())?;
    let act = |order| {
        player.order(order);
        Ok(())
    };
    work(orders, &news, act).await
}

async fn work<Order, Told>(
    mut orders: mpsc::Receiver<Order>,
    news: &News<Told>,
    mut act: impl FnMut(Order) -> Result<()>,
) -> Result<()> {
    loop {
        tokio::select! {
            order = orders.recv() => match order {
                Some(order) => act(order)?,
                None => return Ok(()),
            },
            // Without them the app would believe something else than is true. It starts this
            // again, and both begin anew.
            () = news.lost() => bail!("the app hears nothing"),
        }
    }
}
