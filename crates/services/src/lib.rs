//! What Veyvox does: its features, with their queries and their rules, and no
//! knowledge of HTTP or WebSocket.
//!
//! Everything starts from an [`App`]. A feature checks permissions against the
//! [`facts`], changes the database in one [`Store::write`](veyvox_store::Store::write),
//! and from there, once the change is stored, updates the facts and tells people
//! through the [`hub`].

pub mod accounts;
pub mod administration;
mod app;
mod assets;
pub mod bookmarks;
pub mod bots;
pub mod channels;
pub mod clock;
mod conversations;
pub mod dms;
pub mod embeds;
pub mod facts;
mod failure;
pub mod files;
pub mod game_icons;
pub mod games;
pub mod gifs;
pub mod hub;
mod id_generator;
mod images;
pub mod instance;
pub mod limits;
pub mod media;
pub mod messages;
pub mod notification_settings;
mod outbound;
pub mod pins;
pub mod play;
mod pokes;
pub mod presence;
pub mod push;
mod reactions;
mod read_states;
pub mod ready;
pub mod social;
pub mod soundboard;
pub mod spaces;
pub mod stickers;
pub mod storage;
mod typing;
pub mod uploads;
pub mod voice;
pub mod webhooks;

pub use app::{App, Conversation, Parts, Settings};
pub use assets::AssetId;
pub use failure::{Failure, Refusal, Result};
pub use veyvox_store as store;
