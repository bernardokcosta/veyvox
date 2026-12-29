//! What the server says and hears: the JSON of the HTTP API and of the WebSocket.
//!
//! Types here hold data and know how it is written. Names follow the wire, where
//! ids and permissions are decimal strings.
#![expect(
    clippy::struct_excessive_bools,
    reason = "messages carry independent facts"
)]

mod account;
pub mod admin;
pub mod bots;
pub mod channels;
pub mod commands;
mod dm;
mod embed_id;
#[macro_use]
mod error;
mod error_codes;
mod event;
pub mod game_icons;
pub mod games;
mod gif;
mod instance;
mod kept;
pub mod media;
mod message;
mod patch;
mod people;
pub mod play;
pub mod soundboard;
mod space;
pub mod spaces;
pub mod stickers;
mod system;
#[cfg(feature = "typescript")]
pub mod typescript;
mod user;
mod voice;
pub mod webhooks;

pub use account::*;
pub use dm::*;
pub use embed_id::{EmbedId, NoEmbedId};
pub use error::{Details, ErrorBody, RateLimitScope};
pub use error_codes::ErrorCode;
pub use event::{ClientEvent, Ready, Refused, ServerEvent, VoiceSnapshot};
pub use gif::{Gif, GifAvailability, GifPage};
pub use instance::{InstanceInfo, PROTOCOL};
pub use kept::*;
pub use message::*;
pub use patch::Patch;
pub use people::*;
pub use space::*;
pub use stickers::{is_sticker, sticker_address};
pub use system::{CallStatus, Removal, SpaceSnapshot, SystemEvent};
pub use user::*;
pub use voice::*;

/// Reads a field that can be missing or `null`, which are two things: nobody looked, or
/// there is nothing. Goes with `#[serde(default)]`.
#[expect(
    clippy::option_option,
    reason = "a field can be missing, null or a value"
)]
fn told<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}
