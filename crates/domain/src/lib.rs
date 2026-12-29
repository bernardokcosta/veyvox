//! The rules of Veyvox as pure functions and types.
//!
//! Nothing here reads a database, a socket or the clock: callers pass in the
//! facts and get a decision back. The rules are described in `docs/systems/`.

#[cfg(feature = "typescript")]
mod typescript;

pub mod accounts;
pub mod ids;
pub mod mentions;
pub mod permissions;
pub mod stickers;
