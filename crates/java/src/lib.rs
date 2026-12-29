//! Android as seen from Rust: most of it can only be asked in Java.
//!
//! There is one method on each side, and what goes through them is JSON: a [`Question`] to the
//! class `Shell`, and what [`Told`] has back to whoever [listens](bridge::listen). So Rust has
//! a type for everything, and only [`bridge`] touches the machinery between the two. The Java
//! sources are in `crates/android/java`.

#[cfg(target_os = "android")]
pub mod bridge;
mod words;

pub use words::*;
