//! The program that carries the calls of this computer, see the library beside it. The app
//! starts it, once more with another argument for films and songs, and with a third one for each
//! film that is made lighter.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{cell::Cell, env, io, path::Path, pin::pin, process};

use anyhow::{Context as _, Result};
use serde::{Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncWriteExt as _, BufReader, BufWriter, stdin, stdout},
    runtime,
    sync::mpsc,
};
use tracing_subscriber::EnvFilter;
use veyvox_call::player::{ARGUMENT, LIGHTER};
use veyvox_call_host::{NEWS, ProcessId, carry, lighter, play};

/// Orders that were read and wait to be carried out. The app has room for the others.
const ORDERS: usize = 64;
/// Threads for what is said about media. The media itself has its own.
const THREADS: usize = 2;

fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .init();
    veyvox_video::see_every_pixel();

    let mut arguments = env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == LIGHTER) {
        let mut file = || arguments.next().context("which file?");
        let (from, to) = (file()?, file()?);
        return make_lighter(from.as_ref(), to.as_ref());
    }

    // A game that is shared takes all there is. Without this the pictures and the sound of the
    // call wait behind it, for everybody in the call.
    #[cfg(not(target_os = "android"))]
    veyvox_platform::power::raise_priority();

    let runtime = runtime::Builder::new_multi_thread()
        .worker_threads(THREADS)
        .enable_all()
        .build()?;
    let argument = env::args().nth(1);
    if argument.as_deref() == Some(ARGUMENT) {
        return runtime.block_on(serve(play));
    }
    // What the app itself plays is no part of a shared screen.
    let app = argument.map(|number| number.parse());
    let app = app.transpose().context("the number of a process")?;
    let app = app.map_or_else(ProcessId::own, ProcessId);
    runtime.block_on(serve(async |orders, news| carry(app, orders, news).await))
}

/// Ends when nobody hears how far it is any more: then the app is gone.
fn make_lighter(from: &Path, to: &Path) -> Result<()> {
    let runtime = runtime::Builder::new_current_thread().build()?;
    let is_over = Cell::new(false);
    let mut said = None;
    let mut tell = |percent: u8| {
        if said.replace(percent) == Some(percent) {
            return;
        }
        let written = runtime.block_on(async {
            let mut sink = stdout();
            veyvox_link::write(&mut sink, &percent).await?;
            sink.flush().await
        });
        is_over.set(written.is_err());
    };
    let done = lighter(from, to, &|| is_over.get(), &mut tell);
    let code = match done {
        Ok(()) => 0,
        Err(problem) => {
            tracing::info!(%problem, "a film stays as it is");
            1
        }
    };
    // As below.
    process::exit(code)
}

/// Does what the app says and tells it what happens, until it is gone.
async fn serve<Order: DeserializeOwned, Told: Serialize + Sync>(
    work: impl AsyncFnOnce(mpsc::Receiver<Order>, mpsc::Sender<Told>) -> Result<()>,
) -> Result<()> {
    let (give, orders) = mpsc::channel(ORDERS);
    let (tell, told) = mpsc::channel(NEWS);
    let mut work = pin!(work(orders, tell));
    let done = tokio::select! {
        done = &mut work => done,
        heard = hear(give) => heard,
        written = write(told) => written.context("nobody hears it"),
    };
    if let Err(problem) = done {
        tracing::error!(%problem, "the end");
        process::exit(1);
    }
    // The system closes everything at once. Taken apart piece by piece, one thread of
    // WebRTC can still want something of another that ended before it, and that is a crash.
    process::exit(0)
}

async fn hear<Order: DeserializeOwned>(give: mpsc::Sender<Order>) -> Result<()> {
    let mut orders = BufReader::new(stdin());
    while let Some(order) = veyvox_link::read(&mut orders).await? {
        if give.send(order).await.is_err() {
            break;
        }
    }
    Ok(())
}

async fn write<Told: Serialize + Sync>(mut news: mpsc::Receiver<Told>) -> io::Result<()> {
    let mut sink = BufWriter::new(stdout());
    while let Some(first) = news.recv().await {
        veyvox_link::write(&mut sink, &first).await?;
        while let Ok(next) = news.try_recv() {
            veyvox_link::write(&mut sink, &next).await?;
        }
        sink.flush().await?;
    }
    Ok(())
}
