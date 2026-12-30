//! Connects a game to the other players, on a computer and in a browser.
//!
//! What is said there and when is decided by [`veyvox_pages::bridge::Game`]. Here are the
//! clock and the network for it: QUIC to `veyvox-play`, and a WebSocket to the server for
//! networks and browsers without that.

mod line;

use std::time::Duration;

use tokio::sync::mpsc;
use veyvox_client::{
    Origin,
    time::{Instant, sleep_until},
};
use veyvox_pages::{
    bridge::{Act, Game, Speaker, ToPage},
    engine::{Answer, Fact, Wish},
    realtime::{NoAdmission, Route, TICK},
};
use veyvox_protocol::games::Admission;

pub use crate::line::has_direct_way;
use crate::line::{Line, Step};

/// What a game is told.
#[derive(Debug)]
pub enum Told {
    /// Its page said something: JSON, and the bytes that belong to it.
    Said(Speaker, String, Option<Vec<u8>>),
    /// Something changed.
    Learned(Fact),
    /// The server answered.
    Answered(Answer),
    /// The server lets somebody in to the other players, or not.
    Admitted(Result<Admission, NoAdmission>),
}

/// What a game wants done by others.
#[derive(Debug)]
pub enum Wanted {
    /// By its page.
    Page(ToPage),
    /// By the app.
    Wish(Wish),
}

/// Plays a game until nobody can tell it anything any more. Every connection it has ends
/// with it.
pub async fn play(
    mut game: Game,
    server: Origin,
    http: reqwest::Client,
    mut told: mpsc::Receiver<Told>,
    mut want: impl FnMut(Wanted),
) {
    let start = Instant::now();
    let mut line = None;
    let mut next_tick = start;

    loop {
        tokio::select! {
            it = told.recv() => {
                let Some(it) = it else {
                    return;
                };
                tell(&mut game, it, start.elapsed());
            }
            step = next(&mut line) => {
                let now = start.elapsed();
                match step {
                    Step::Connected => game.connected(now),
                    Step::Received(message, way) => game.receive(&message, way, now),
                    Step::Ended => {
                        line = None;
                        game.lost(now);
                    }
                }
            }
            () = sleep_until(next_tick), if game.needs_ticks() => {
                // What was missed is over.
                next_tick = Instant::now() + TICK;
                game.tick(line.as_ref().is_some_and(Line::is_behind), start.elapsed());
            }
        }

        while let Some(act) = game.take() {
            match act {
                Act::Page(message) => want(Wanted::Page(message)),
                Act::Wish(wish) => want(Wanted::Wish(wish)),
                Act::Connect(admission, route, patience) => {
                    line = Some(connect(&admission, route, patience, &server, &http));
                }
                Act::Send(message, way) => {
                    if line.as_ref().is_some_and(|line| !line.send(message, way)) {
                        line = None;
                        game.lost(start.elapsed());
                    }
                }
                Act::HangUp => line = None,
            }
        }
    }
}

fn tell(game: &mut Game, told: Told, now: Duration) {
    match told {
        Told::Said(speaker, json, bytes) => game.said(speaker, &json, bytes, now),
        Told::Learned(fact) => game.learn(fact),
        Told::Answered(answer) => game.answered(answer),
        Told::Admitted(admission) => game.admitted(admission, now),
    }
}

fn connect(
    admission: &Admission,
    route: Route,
    patience: Duration,
    server: &Origin,
    http: &reqwest::Client,
) -> Line {
    match route {
        Route::Direct => Line::direct(admission, patience),
        Route::Relay => Line::relayed(admission, patience, server, http.clone()),
    }
}

/// What the network does next. Never comes without a connection.
async fn next(line: &mut Option<Line>) -> Step {
    match line {
        Some(line) => line.step().await,
        None => std::future::pending().await,
    }
}
