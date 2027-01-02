//! The rules of an arena in which people shoot at each other, as an example for games in real
//! time. See `docs/systems/games-platform.md`.
//!
//! One module is on the server and in the page. The server calculates a [`World`] and sends
//! [pictures](wire::Picture) of it. The page has a [`Client`], which calculates the steps of its
//! own player before the server does, with the same [`Body::step`](body::Body::step).
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "seats, steps and parts of them are small"
)]

pub mod body;
pub mod client;
mod exports;
pub mod space;
pub mod wire;
pub mod world;

pub use self::{client::Client, world::World};
