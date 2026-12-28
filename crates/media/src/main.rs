//! Carries voice, cameras and screens. The server starts it, tells it who is in which
//! call, and hands on what clients say about their media. It knows no accounts, has
//! no database, and lives as long as the server does.
//!
//! It runs as several processes: one that knows the calls, see [`supervisor`], and for
//! each port a worker that carries some of them, see [`worker`]. The core of mediasoup
//! is C++ that faces the internet and ends its process when something is wrong. This
//! way that interrupts only the calls of one worker.

mod addresses;
mod call;
mod calls;
mod codecs;
mod config;
mod engine;
mod sound;
mod supervisor;
mod worker;

use std::{env, future::Future, io};

use anyhow::{Result, bail};
use tokio::{
    io::{AsyncWriteExt as _, BufWriter, stdout},
    runtime,
    sync::mpsc,
};
use tracing_subscriber::EnvFilter;
use veyvox_protocol::media::FromMedia;

use crate::config::Config;

/// Events that wait to be written.
const EVENTS: usize = 4096;
/// Threads of a worker for what is said about the media. The media itself has its own.
const WORKER_THREADS: usize = 2;

fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .init();

    let config = Config::from_env(|name| env::var(name).ok())?;
    match env::args().nth(1).as_deref() {
        None => run(
            &mut runtime::Builder::new_current_thread(),
            supervisor::run(config),
        ),
        Some(worker::ARGUMENT) => run(
            runtime::Builder::new_multi_thread().worker_threads(WORKER_THREADS),
            worker::run(config),
        ),
        Some(other) => bail!("it does not know what {other} means"),
    }
}

fn run(runtime: &mut runtime::Builder, program: impl Future<Output = Result<()>>) -> Result<()> {
    runtime.enable_all().build()?.block_on(program)
}

/// Writes events to whoever started this process.
async fn write_events(mut events: mpsc::Receiver<FromMedia>) -> io::Result<()> {
    let mut sink = BufWriter::new(stdout());
    while let Some(event) = events.recv().await {
        veyvox_link::write(&mut sink, &event).await?;
        while let Ok(event) = events.try_recv() {
            veyvox_link::write(&mut sink, &event).await?;
        }
        sink.flush().await?;
    }
    Ok(())
}
