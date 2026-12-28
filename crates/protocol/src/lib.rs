//! What the server says and hears: the JSON of the HTTP API and of the WebSocket.
//!
//! Types here hold data and know how it is written. Names follow the wire, where
//! ids and permissions are decimal strings.
#![expect(
    clippy::struct_excessive_bools,
    reason = "messages carry independent facts"
)]

mod embed_id;
#[macro_use]
mod error;
mod error_codes;
mod event;
pub mod media;
mod message;
mod patch;
pub mod play;
mod space;
#[cfg(feature = "typescript")]
pub mod typescript;
mod user;
mod voice;

pub use embed_id::{EmbedId, NoEmbedId};
pub use error::{Details, ErrorBody, RateLimitScope};
pub use error_codes::ErrorCode;
pub use event::{ClientEvent, Ready, Refused, ServerEvent, VoiceSnapshot};
pub use message::*;
pub use patch::Patch;
pub use space::*;
pub use user::*;
pub use voice::*;
