//! What somebody does at their computer, for others to see: the games that run, what games
//! tell about themselves, and the music and videos that play.
//!
//! It is found out on this computer and stays there until the program around this crate
//! tells it to a server. See `docs/systems/activity-presence.md`.

mod board;
mod detect;
mod dictionary;
mod files;
mod icons;
mod library;
mod media;
mod presence;
mod processes;
mod streaming;
#[cfg(test)]
mod testing;
mod text;
mod watcher;

pub use detect::{Binding, Program};
pub use watcher::{Options, Watcher};

/// The list of games this version came with.
const GAMES: &str = include_str!("../../../packages/desktop/resources/games.json");

/// Milliseconds since 1970.
fn now() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.ok()
        .and_then(|now| i64::try_from(now.as_millis()).ok())
        .unwrap_or_default()
}
