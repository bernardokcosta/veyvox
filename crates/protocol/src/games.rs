//! Games people play in a call: which there are, what they may do, and their rooms.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use veyvox_domain::ids::UserId;

/// The version of what the page of a game and a client say to each other: of `veyvox.js`, which
/// the server brings, and of `veyvox_pages::bridge`. It grows when one side would not
/// understand the other.
pub const PAGE_PROTOCOL: u32 = 1;

/// What a game may do. Its manifest asks for it, and it does not get installed
/// without.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Permission {
    /// Ask who is in the call.
    #[serde(rename = "voice.presence")]
    VoicePresence,
    /// Read names and pictures.
    #[serde(rename = "profiles.read")]
    ProfilesRead,
    /// Read the ranking.
    #[serde(rename = "ranking.read")]
    RankingRead,
    /// Write results of rounds.
    #[serde(rename = "ranking.write")]
    RankingWrite,
    /// Let the clients of players send each other messages in real time.
    #[serde(rename = "realtime.data")]
    RealtimeData,
}

/// What a game offers besides playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Capabilities {
    /// It has a ranking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranking: Option<bool>,
    /// It has players that are no people.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bots: Option<bool>,
}

/// Whether a game can be played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameStatus {
    /// It is on its way here.
    Installing,
    /// It can.
    Installed,
    /// Something went wrong, see `lastError`.
    Error,
}

/// A version that waits until an admin agrees to what it asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingUpdate {
    /// The version.
    pub version: String,
    /// What it asks for that the game does not have yet.
    pub permissions: BTreeSet<Permission>,
}

/// A game as admins of the instance see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct InstalledGame {
    pub id: String,
    pub manifest_url: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub homepage: Option<String>,
    pub min_players: i64,
    pub max_players: i64,
    pub capabilities: Capabilities,
    pub auto_update: bool,
    pub enabled_by_default: bool,
    pub status: GameStatus,
    pub last_error: Option<String>,
    pub installed_at: String,
    pub updated_at: String,
    pub last_checked_at: Option<String>,
    pub has_icon: bool,
    pub has_cover: bool,
    /// Whether it is off for the whole instance.
    pub disabled: bool,
    /// What a rollback returns to.
    pub previous_version: Option<String>,
    pub permissions: BTreeSet<Permission>,
    pub pending_update: Option<PendingUpdate>,
}

/// A game that can be played.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct AvailableGame {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub min_players: i64,
    pub max_players: i64,
    pub capabilities: Capabilities,
    pub icon_url: String,
    pub cover_url: String,
}

/// A game that a space can switch on and off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceGame {
    /// The game.
    #[serde(flatten)]
    pub game: AvailableGame,
    /// Whether it is on in the space.
    pub enabled: bool,
    /// Whether it is on where nobody chose.
    pub enabled_by_default: bool,
    /// Whether it can be played at all.
    pub status: GameStatus,
}

/// What a game asks for, for an admin to decide on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct InstallPreview {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    /// What it needs.
    pub permissions: BTreeSet<Permission>,
    pub signed: bool,
    /// The manifest this is about, for installing exactly that.
    pub manifest_hash: String,
}

/// What to install.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallRequest {
    /// Where its manifest is.
    pub manifest_url: String,
    /// Which manifest the admin saw. Another one is not installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_hash: Option<String>,
}

/// What an admin changes about a game.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[expect(missing_docs, reason = "the names say it")]
pub struct GameChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_by_default: Option<bool>,
    /// Whether it is off for the whole instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
}

/// Where a room stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Its players wait for others.
    Lobby,
    /// They play.
    Playing,
    /// It is over.
    Finished,
}

/// A room that is open, as its game describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct GameRoom {
    pub room_id: String,
    pub game_id: String,
    pub version: String,
    pub phase: Phase,
    pub player_count: u32,
    pub max_players: u32,
    pub host_id: Option<UserId>,
    pub host_name: Option<String>,
}

/// A room that was just opened.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedRoom {
    /// Its id.
    pub room_id: String,
    /// The version it runs.
    pub version: String,
    /// What the game says to whoever opened it.
    pub result: Option<Box<RawValue>>,
}

/// What a client needs to play in real time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Admission {
    /// Where to connect with `WebTransport`. The ticket is in it.
    pub url: String,
    /// The SHA-256 of the certificate it has there, in base64.
    pub certificate: String,
    /// The other way in, a WebSocket of this server. The ticket is the first message.
    pub relay: String,
    /// Good for one connection, whichever way.
    pub ticket: String,
}
