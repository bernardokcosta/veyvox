//! Writes the types of the protocol for TypeScript.
//!
//! ```text
//! protocol-types <file> [--check]
//! ```
//!
//! With `--check` it writes nothing and fails if the file is not what it would write.

use std::{env, fs, process::ExitCode};

fn main() -> ExitCode {
    let (options, files): (Vec<_>, Vec<_>) = env::args()
        .skip(1)
        .partition(|argument| argument.starts_with("--"));
    let [file] = files.as_slice() else {
        eprintln!("usage: protocol-types <file> [--check]");
        return ExitCode::FAILURE;
    };
    let declarations = veyvox_protocol::typescript::declarations();

    if options.iter().any(|option| option == "--check") {
        // Git may write other line ends on Windows.
        let is_current =
            fs::read_to_string(file).is_ok_and(|text| text.replace("\r\n", "\n") == declarations);
        if !is_current {
            eprintln!("{file} is not what crates/protocol says. Run `pnpm protocol`.");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    match fs::write(file, declarations) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{file} cannot be written: {error}");
            ExitCode::FAILURE
        }
    }
}
