//! Gives the engine room for its stack.

use std::env;

/// Scripts that call themselves deeply, and the parser of the engine, need more than
/// the megabyte there is otherwise.
const STACK: u32 = 8 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|family| family == "wasm") {
        println!("cargo:rustc-link-arg-bins=-zstack-size={STACK}");
        // Below everything else, so running out of it is noticed instead of writing
        // over other data.
        println!("cargo:rustc-link-arg-bins=--stack-first");
    }
}
