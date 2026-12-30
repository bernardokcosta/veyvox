//! The connection of a game to the other players and to its rules on the server.
//!
//! [`Session`] has everything about it but the network and the clock: whoever keeps one
//! says what arrives and what time it is, and does what [`Session::take`] says. The program
//! at the other end is `veyvox-play`.

mod limit;
mod quality;
mod session;
pub mod wire;

use std::{collections::BTreeMap, time::Duration};

use serde::{Deserialize, Serialize};
use veyvox_protocol::games::Admission;

pub use self::{
    session::Session,
    wire::{Data, Way},
};

/// How often [`Session::tick`] wants to be called.
pub const TICK: Duration = Duration::from_millis(25);

/// Who somebody is, for a game.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Person {
    pub display_name: String,
    pub avatar_url: Option<String>,
}

/// Who is in a call, by the id.
pub type People = BTreeMap<String, Person>;

/// Why somebody is not let in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoAdmission {
    /// They are not in the call any more.
    Closed,
    /// The game may not do this.
    NotPermitted,
    /// It is worth another try.
    Later,
}

/// Whom a game sends something.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum To {
    /// Everybody else.
    All,
    /// Its rules on the server.
    Game,
    /// These people, by their ids.
    People(Vec<String>),
}

/// Something a game sends.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Parcel {
    pub to: To,
    pub way: Way,
    pub data: Data,
}

/// How far a connection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Everything arrives.
    Open,
    /// It is made, for the first time or again.
    Reconnecting,
    /// It is over.
    Closed,
}

/// Why something was not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// A message is longer than it may be.
    TooLarge,
    /// These were too many.
    RateLimited,
    /// Somebody it is for is not there.
    NotPeer,
    /// The game may not do this.
    NotPermitted,
    /// There is no connection.
    Closed,
}

/// Another player.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    /// Who it is.
    pub user_id: String,
    /// What they are called.
    pub display_name: String,
    /// What they look like.
    pub avatar_url: Option<String>,
    /// Whether they are connected.
    #[serde(rename = "connected")]
    pub is_connected: bool,
    /// Where they sit.
    pub seat: u8,
}

/// What a game hears of its connection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "type")]
pub enum Heard {
    /// How far it is.
    #[serde(rename = "host:realtime_state", rename_all = "camelCase")]
    State {
        /// How far.
        state: State,
        /// Whether more is sent than the network carries.
        #[serde(rename = "congested")]
        is_congested: bool,
        /// There and back, in milliseconds.
        #[serde(skip_serializing_if = "Option::is_none")]
        rtt_ms: Option<u32>,
        /// Fast messages that got lost lately, in percent.
        #[serde(skip_serializing_if = "Option::is_none")]
        loss_percent: Option<u32>,
    },
    /// Who else is there.
    #[serde(rename = "host:realtime_peers", rename_all = "camelCase")]
    Peers {
        /// The others.
        peers: Vec<Peer>,
        /// One's own place.
        seat: u8,
        /// How often a second the rules are calculated, if the server does that.
        #[serde(skip_serializing_if = "Option::is_none")]
        ticks_per_second: Option<u32>,
    },
    /// Somebody sent something.
    #[serde(rename = "host:realtime_message")]
    Message {
        /// A user id, or `game`.
        from: String,
        /// Which way it came.
        #[serde(rename = "channel")]
        way: Way,
        /// What.
        #[serde(skip_serializing_if = "Data::is_bytes")]
        data: Data,
    },
    /// Something was not done.
    #[serde(rename = "host:realtime_error")]
    Error {
        /// Why.
        code: Trouble,
    },
}

/// Which way to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Route {
    /// To `veyvox-play`, over QUIC.
    Direct,
    /// Through the server, over a WebSocket, for networks without UDP.
    Relay,
}

/// What a [`Session`] wants done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// The game hears this.
    Tell(Heard),
    /// To ask the server to be let in. [`Session::admitted`] takes the answer.
    Admit,
    /// To connect, within this time. [`Session::connected`] or [`Session::lost`] says what
    /// came of it.
    Connect(Admission, Route, Duration),
    /// To send this.
    Send(Vec<u8>, Way),
    /// To end the connection, or the attempt.
    HangUp,
    /// Another player says how to connect directly.
    Signal(String, serde_json::Value),
}
