//! Runs the program inside the test and plays over real connections.
#![expect(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    reason = "a test that cannot go on has failed"
)]

mod games;
mod players;
mod support;
