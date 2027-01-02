//! How the players of a game send each other many small messages a second.
//!
//! The messages go over QUIC between a client and `veyvox-play`, on a port of its own.
//! The server says who may take part. It gives a client a ticket, which is good for one
//! connection, and the same ticket to `veyvox-play`.

use std::{ops::RangeInclusive, path::PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::ids::UserId;

/// How often a second the rules of a game can ask for.
pub const TICKS_PER_SECOND: RangeInclusive<u32> = 10..=128;

/// The meeting place of the players of one room of a game. Never used twice while the
/// server runs.
pub type Arena = u64;

/// What the server tells `veyvox-play`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ToPlay {
    /// The first player of a room comes.
    Open {
        /// Where they meet.
        arena: Arena,
        /// The rules of the game, if they are calculated on the server. Without them the
        /// players only reach each other.
        simulation: Option<Simulation>,
    },
    /// Somebody may come, once, and soon.
    Admit {
        /// Where to.
        arena: Arena,
        /// What they show.
        ticket: String,
        /// Who it is.
        player: UserId,
    },
    /// Somebody may not be there any more.
    Remove {
        /// From where.
        arena: Arena,
        /// Who.
        player: UserId,
    },
    /// The part of the game in the server has something to say to its rules here, such
    /// as that the match begins.
    Tell {
        /// Where.
        arena: Arena,
        /// What.
        message: Value,
    },
    /// The room is over.
    Close {
        /// Which.
        arena: Arena,
    },
}

/// The rules of a game as a WebAssembly module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Simulation {
    /// Its file.
    pub module: PathBuf,
    /// How often a second they are calculated, see [`TICKS_PER_SECOND`].
    pub ticks_per_second: u32,
    /// What the game wants it to know, such as the map and the seed.
    pub setup: Value,
}

/// What `veyvox-play` tells the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum FromPlay {
    /// It is ready for players.
    Started {
        /// The UDP port it listens on.
        port: u16,
        /// Where on this computer it takes those whose network lets no UDP through.
        relay_port: u16,
        /// The SHA-256 of its certificate, in base64.
        certificate: String,
    },
    /// It has a new certificate. Connections that exist go on.
    Certificate {
        /// The SHA-256 of it, in base64.
        certificate: String,
    },
    /// A game that runs here has something to say to its part in the server, such as
    /// who won.
    Said {
        /// Where.
        arena: Arena,
        /// What.
        message: Value,
    },
    /// A game that runs here failed. Its players cannot go on.
    Failed {
        /// Where.
        arena: Arena,
        /// Why, for the log and the developer of the game.
        reason: String,
    },
}

/// Who takes part. A client gets it when it comes, and again with every change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Roster {
    /// The seat of the client that reads this.
    pub seat: u8,
    /// How often a second the game is calculated on the server. `None` if it is not.
    pub ticks_per_second: Option<u32>,
    /// Everybody, the client included.
    pub players: Vec<Player>,
}

/// Somebody who takes part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    /// What messages call them. Stays the same when they come back.
    pub seat: u8,
    /// Who it is.
    pub user_id: UserId,
    /// Whether they are there now.
    pub connected: bool,
}
