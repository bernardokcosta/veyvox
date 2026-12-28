//! Runs the server part of a game that is written in JavaScript.
//!
//! It is a program for the sandbox of `veyvox-plugins`: the game's script is the first
//! message it reads, and from there on it answers calls for that script. Calls of the
//! game to the server go the same way, see `prelude.js`. The engine is Boa, which is
//! written in Rust, so this is one WebAssembly module without anything else.

mod engine;
mod frames;

use std::io::{self, Read, Write};

pub use frames::MAX_FRAME;

use self::{engine::Engine, frames::Channel};

/// Why the program ended before it was told to.
#[derive(Debug, thiserror::Error)]
pub enum Broken {
    /// The messages stopped in the middle, or are none.
    #[error("the server cannot be understood: {0}")]
    Channel(#[from] io::Error),
    /// The engine does not work, whatever the script is.
    #[error("the engine failed: {0}")]
    Engine(String),
}

/// Reads a script and then answers calls for it, until there are no more.
///
/// # Errors
///
/// Fails if the messages make no sense. What is wrong with a script is an answer.
pub fn run(input: impl Read + 'static, output: impl Write + 'static) -> Result<(), Broken> {
    let mut channel = Channel::new(input, output);
    let Some(script) = channel.read()? else {
        return Ok(());
    };
    Engine::new(channel)?.run(&script)
}
