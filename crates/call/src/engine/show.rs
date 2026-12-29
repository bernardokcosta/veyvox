//! How the pictures of a call get to the window.
//!
//! The engine has them, and the window is another process: only where they are is told.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

/// A camera or a shared screen that can be looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// Whose it is. `None` for what this client captures itself.
    pub user_id: Option<UserId>,
    /// Which of the two.
    pub source: Source,
}

/// Something that is on the screen of this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Drawn {
    /// What.
    pub view: View,
    /// How long its longer side is there, in pixels. Pictures are never larger.
    pub longest: u32,
    /// Whether the window cannot have them from the graphics card.
    pub in_memory: bool,
}

/// Where the pictures of a view are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// What the system knows it by.
    pub name: String,
    /// How wide they are.
    pub width: u32,
    /// How high they are.
    pub height: u32,
    /// Whether they are on the graphics card, and not in memory.
    pub is_on_card: bool,
}
