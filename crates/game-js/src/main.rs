//! The program that runs in the sandbox: the engine between stdin and stdout.

use std::{io, process::ExitCode};

fn main() -> ExitCode {
    match veyvox_game_js::run(io::stdin(), io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
