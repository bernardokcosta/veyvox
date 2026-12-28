//! `veyvox-play`, see the library.

use std::env;

use anyhow::Result;
use tokio::io::{stdin, stdout};
use tracing_subscriber::EnvFilter;
use veyvox_play::Config;

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let config = Config::from_env(|name| env::var(name).ok())?;
    veyvox_play::run(config, stdin(), stdout()).await
}
