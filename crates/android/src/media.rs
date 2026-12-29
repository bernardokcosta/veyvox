//! What carries calls and plays films. On a computer these are other programs, which a phone
//! does not allow, so here they are threads of the app.

use std::{sync::Arc, thread, time::Duration};

use anyhow::Result;
use tokio::{
    sync::{mpsc, oneshot},
    time::sleep,
};
use veyvox_call::{
    engine::{EngineNews, EngineOrder},
    player::{PlayerNews, PlayerOrder},
};
use veyvox_call_host::{NEWS, ProcessId};
use veyvox_link::process::{News, ORDERS};
use veyvox_native::programs::{Run, Running};

/// How long to wait before something that failed begins again.
const PAUSE: Duration = Duration::from_secs(2);

/// What carries calls.
pub(crate) fn calls() -> Run<EngineOrder, EngineNews> {
    run("calls", |orders, news| {
        veyvox_call_host::carry(ProcessId::own(), orders, news)
    })
}

/// What plays films and songs.
pub(crate) fn films() -> Run<PlayerOrder, PlayerNews> {
    run("films", veyvox_call_host::play)
}

/// Runs `work` for as long as somebody waits for it, and again whenever it ends.
fn run<Order, Said, Work>(
    name: &'static str,
    work: impl Fn(mpsc::Receiver<Order>, mpsc::Sender<Said>) -> Work + Copy + Send + Sync + 'static,
) -> Run<Order, Said>
where
    Order: Send + 'static,
    Said: Send + 'static,
    Work: Future<Output = Result<()>> + 'static,
{
    Arc::new(move |news| {
        let running: Running = Box::pin(async move {
            loop {
                once(name, work, &news).await;
                if news.send(News::Ended).await.is_err() {
                    return;
                }
                sleep(PAUSE).await;
            }
        });
        Some(running)
    })
}

/// Runs it once, and says what it says. It ends when nobody has its orders any more.
async fn once<Order, Said, Work>(
    name: &'static str,
    work: impl Fn(mpsc::Receiver<Order>, mpsc::Sender<Said>) -> Work + Send + 'static,
    news: &mpsc::Sender<News<Order, Said>>,
) where
    Order: Send + 'static,
    Said: Send + 'static,
    Work: Future<Output = Result<()>> + 'static,
{
    let (orders, for_it) = mpsc::channel(ORDERS);
    let (by_it, mut says) = mpsc::channel(NEWS);
    let (ended, has_ended) = oneshot::channel::<()>();
    let thread = thread::Builder::new().name(name.into()).spawn(move || {
        // It has a runtime of its own, so that sound never waits for the page.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name(name)
            .enable_all()
            .build();
        match runtime {
            Ok(runtime) => {
                if let Err(error) = runtime.block_on(work(for_it, by_it)) {
                    tracing::error!(name, ?error, "it failed, and begins again");
                }
                // A device that never answers must not keep the next one from starting.
                runtime.shutdown_background();
            }
            Err(error) => tracing::error!(name, %error, "it has no threads"),
        }
        drop(ended);
    });
    if let Err(error) = thread {
        tracing::error!(name, %error, "it has no thread");
        return;
    }
    if news.send(News::Started(orders)).await.is_err() {
        return;
    }
    while let Some(said) = says.recv().await {
        if news.send(News::Said(said)).await.is_err() {
            return;
        }
    }
    // It says nothing any more, and has everything given back once it ended.
    let _ = has_ended.await;
}
