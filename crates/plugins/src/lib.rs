//! Runs the server part of a game in a sandbox.
//!
//! A game is a WebAssembly module: a program that reads calls from its standard input
//! and writes answers to its standard output. This works for any language that makes
//! such programs. The module gets no files, no network and no other programs, and has
//! a limit on memory and on the time of each call. What it needs from the server it
//! asks for in the same way, through a [`Host`].
//!
//! # Messages
//!
//! Each one is its length, as four bytes with the lowest first, and then JSON in UTF-8
//! of at most [`MAX_FRAME`] bytes:
//!
//! - `{"type":"call","method":"getState","args":[…]}` asks for something.
//! - `{"type":"return","value":…}` is the answer.
//! - `{"type":"throw","name":"Error","message":"…"}` is the answer if it went wrong.
//!
//! The server calls the game, one call at a time. While the game works on one it may
//! call the server the same way and then reads the answer. The first call is `start`.
//! When there is nothing more to read, the program ends.
//!
//! Nothing here knows what a game may ask for, or where games come from.

mod cache;
mod clock;
mod guest;
mod instance;
mod message;
mod sandbox;
mod wasi;

pub use guest::Ending;
pub use instance::{CallError, Instance, Limits};
pub use message::{MAX_FRAME, Thrown};
pub use sandbox::{Program, Sandbox, SandboxError};
pub use serde_json::value::RawValue;

/// What games can ask the server for. Called on the game's own thread, which may be
/// blocked. The game waits meanwhile, and its time goes on.
pub trait Host: Send + Sync + 'static {
    /// Answers a call of the game.
    ///
    /// # Errors
    ///
    /// What the game gets thrown.
    fn call(
        &self,
        method: &str,
        arguments: Vec<serde_json::Value>,
    ) -> Result<serde_json::Value, Thrown>;

    /// The game wrote a line for people who look for a mistake in it.
    fn print(&self, line: &str);
}
