//! Pages of others inside the app: games, and players of other sites.
//!
//! They run in an engine of their own, which is another program on a computer and the
//! browser itself in a browser. Here is what the app and the engine say to each other
//! ([`engine`]), the rules for what a page may reach ([`fence`]), what is around it
//! ([`frame`], and [`own`] where the app is no page itself), what a game may ask for
//! ([`bridge`]), and its connection to the other players ([`realtime`]). Nothing here knows a
//! system, a window or a network. See `docs/systems/games-platform.md`.

pub mod bridge;
pub mod engine;
pub mod fence;
pub mod frame;
pub mod own;
pub mod realtime;
