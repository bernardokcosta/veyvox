//! Icons of the games people play. See `docs/systems/activity-presence.md`.

use serde::{Deserialize, Serialize};
use veyvox_domain::stickers::AssetId;

/// The largest picture somebody can send, in bytes.
pub const MAX_GAME_ICON: u64 = 512 * 1024;

/// A picture somebody sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameIconUpload {
    /// It in base64.
    pub image: String,
}

/// An icon the server has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameIcon {
    /// Which one. The same picture has the same.
    pub id: AssetId,
    /// Where everybody finds it.
    pub url: String,
}
