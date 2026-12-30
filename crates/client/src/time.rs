//! A clock and waiting, the same on a computer and in a browser.

#[cfg(not(target_arch = "wasm32"))]
pub use tokio::time::{Instant, error::Elapsed, sleep, sleep_until, timeout};
#[cfg(target_arch = "wasm32")]
pub use wasmtimer::{
    std::Instant,
    tokio::{error::Elapsed, sleep, sleep_until, timeout},
};
