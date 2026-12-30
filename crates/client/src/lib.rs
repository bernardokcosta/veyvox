//! What every Veyvox client knows and does, without a screen: signing in, the
//! connection to the server, and what the server said so far.
//!
//! Nothing here knows the system it runs on. This crate also compiles for browsers; what is
//! different there is in `link`, `files`, `tasks` and `time`. See `docs/systems/clients.md`.

pub mod activity;
pub mod api;
pub mod commands;
pub mod connection;
pub mod files;
mod giphy;
mod invite;
pub mod link;
mod origin;
pub mod reports;
pub mod session;
pub mod stickers;
mod tasks;
pub mod time;
mod token;
pub mod world;

pub use invite::{NoInvite, invite_link, read_invite};
pub use origin::{NoOrigin, Origin};
pub use token::Token;
