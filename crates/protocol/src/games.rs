//! Games people play in a call: which there are, what they may do, and their rooms.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::IgnoredAny};
use serde_json::value::RawValue;
use veyvox_domain::ids::UserId;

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

/// What a game can do without. It is off until an admin allows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OptionalPermission {
    /// Connect players directly, which lets them see each other's IP address.
    #[serde(rename = "realtime.direct")]
    RealtimeDirect,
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

/// Something a game can do without, and what an admin decided about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    /// What.
    pub permission: OptionalPermission,
    /// Whether the game has it.
    pub allowed: bool,
    /// Whether the game asks for it and no admin has said yes or no.
    pub undecided: bool,
}

/// What admins decided about what games can do without.
pub type Decisions = BTreeMap<OptionalPermission, bool>;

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
    pub optional_permissions: Vec<Offered>,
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
    /// What it can do without, which is off unless it is allowed.
    pub optional_permissions: BTreeSet<OptionalPermission>,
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
    /// What the admin decided about what it can do without.
    #[serde(default)]
    pub optional_permissions: Decisions,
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
    /// What it may do of what it can do without. Counts for rooms opened from then on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optional_permissions: Option<Decisions>,
}

/// What the players of a room can do besides playing. This is decided when the room is
/// opened, and stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    /// Whether their clients can send each other messages in real time.
    #[serde(
        default,
        rename = "realtime",
        skip_serializing_if = "is_off",
        serialize_with = "one",
        deserialize_with = "is_there"
    )]
    pub is_realtime: bool,
    /// Whether they may be connected directly, and so learn each other's address.
    #[serde(
        default,
        rename = "realtimeDirect",
        skip_serializing_if = "is_off",
        serialize_with = "one",
        deserialize_with = "is_there"
    )]
    pub is_direct: bool,
    /// Whether the rules of the game are calculated on the server.
    #[serde(
        default,
        rename = "realtimeSimulation",
        skip_serializing_if = "is_off",
        serialize_with = "one",
        deserialize_with = "is_there"
    )]
    pub is_simulated: bool,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde calls it so")]
const fn is_off(is_on: &bool) -> bool {
    !*is_on
}

/// Features have a version, which is the first one of each so far.
#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde calls it so")]
fn one<S: Serializer>(_: &bool, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u8(1)
}

/// A feature is on in whatever version it is there.
fn is_there<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(deserializer).map(|_| true)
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
    /// What the server knows about it.
    #[serde(default)]
    pub features: Features,
}

/// A room that was just opened.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedRoom {
    /// Its id.
    pub room_id: String,
    /// The version it runs.
    pub version: String,
    /// What its players may do.
    pub features: Features,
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
    /// Who tells the client its address, for finding a direct way to other players. Only
    /// if the game may do that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stun: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_feature_is_written_with_its_version_and_only_if_it_is_there() {
        let features = Features {
            is_realtime: true,
            is_direct: false,
            is_simulated: true,
        };
        let written = json!({ "realtime": 1, "realtimeSimulation": 1 });

        assert_eq!(serde_json::to_value(features).unwrap(), written);
        assert_eq!(
            serde_json::from_value::<Features>(written).unwrap(),
            features
        );
        // A later version is the same feature.
        let later: Features = serde_json::from_value(json!({ "realtimeDirect": 2 })).unwrap();
        assert!(later.is_direct);
    }
}
