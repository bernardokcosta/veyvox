//! The process that the server talks to. It keeps the workers running and carries no
//! packets itself, so nothing that comes from the internet can end it.

use std::{env, io, path::Path};

use anyhow::Result;
use tokio::{
    io::{BufReader, stdin},
    sync::mpsc,
    task::JoinSet,
    time::{Instant, sleep_until},
};
use veyvox_link::process::{News, Program, keep_running};
use veyvox_protocol::media::{FromMedia, ToMedia};

use crate::{EVENTS, calls::Calls, config::Config, worker, write_events};

/// Orders of the server that are not looked at yet. More wait in the pipe.
const ORDERS: usize = 1024;
/// What workers said and is not handed on yet.
const NEWS: usize = 1024;

/// Keeps the workers running until the server is gone, and then ends them.
pub async fn run(config: Config) -> Result<()> {
    let this = env::current_exe()?;
    let (news, mut heard) = mpsc::channel(NEWS);
    // They end with this function, and their programs with them.
    let mut keepers = JoinSet::new();
    for index in 0..config.workers {
        let program = worker_program(&this, &config, index);
        let label = move |news: News<ToMedia, FromMedia>| (usize::from(index), news);
        keepers.spawn(keep_running(program, news.clone(), label));
    }
    tracing::info!(
        "voice and video on ports {} to {}",
        config.port,
        config.port + config.workers - 1
    );

    let (events, written) = mpsc::channel(EVENTS);
    let mut writer = tokio::spawn(write_events(written));
    events.send(FromMedia::Started).await?;

    // Reading is a task of its own because half a message must not be forgotten when
    // a worker says something meanwhile.
    let (sender, mut orders) = mpsc::channel(ORDERS);
    let mut reader = tokio::spawn(read_orders(sender));
    let mut calls = Calls::new(config.workers);
    loop {
        let wakes_at = calls.wakes_at();
        tokio::select! {
            order = orders.recv() => match order {
                Some(order) => calls.obey(order, Instant::now()),
                None => break,
            },
            Some((index, news)) = heard.recv() => calls.hear(index, news, Instant::now()),
            () = sleep_until(wakes_at.unwrap_or_else(Instant::now)), if wakes_at.is_some() => {
                calls.wake(Instant::now());
            }
        }
        for event in calls.take_events() {
            events.send(event).await?;
        }
    }

    writer.abort();
    keepers.shutdown().await;
    drop((&mut writer).await);
    (&mut reader).await??;
    Ok(())
}

/// This program again, as the worker at a position. Each has a port of its own.
fn worker_program(this: &Path, config: &Config, index: u16) -> Program {
    config
        .for_worker(index)
        .variables()
        .into_iter()
        .fold(
            Program::new(format!("media worker {index}"), this),
            |program, (name, value)| program.with_variable(name, value),
        )
        .with_argument(worker::ARGUMENT)
}

async fn read_orders(orders: mpsc::Sender<ToMedia>) -> io::Result<()> {
    let mut source = BufReader::new(stdin());
    while let Some(order) = veyvox_link::read(&mut source).await? {
        if orders.send(order).await.is_err() {
            break;
        }
    }
    Ok(())
}
