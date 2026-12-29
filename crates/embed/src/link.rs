//! What the app says, and what it is told.

use std::{ffi::c_int, io, sync::Arc, thread};

use anyhow::{Context as _, Result};
use cef::{ImplTask, Task, ThreadId, WrapTask, post_task, rc::Rc as _, wrap_task};
use parking_lot::Mutex;
use tokio::{
    io::{AsyncWriteExt as _, BufReader, BufWriter},
    runtime::{Builder, Handle},
    sync::mpsc::{self, error::TrySendError},
};
use veyvox_client::link::http_client;
use veyvox_pages::engine::{PageNews, PageOrder};

use crate::{end::end, pages};

/// News that wait to be written. The app always reads them.
const NEWS: usize = 4096;
/// Threads for what is said and for the connections of games.
const THREADS: usize = 2;

/// Says something to the app, from any thread and without waiting.
#[derive(Clone)]
pub(crate) struct News(mpsc::Sender<PageNews>);

impl News {
    pub(crate) fn tell(&self, news: PageNews) {
        if let Err(TrySendError::Full(_)) = self.0.try_send(news) {
            // Without it the app would believe something else than is true. It starts this
            // program again, and both begin anew.
            tracing::error!("the app hears nothing");
            end(1);
        }
    }

    /// Says something that is said again soon. It is left out if there is much to say.
    pub(crate) fn mention(&self, news: PageNews) {
        if self.0.capacity() > self.0.max_capacity() / 2 {
            self.tell(news);
        }
    }
}

/// What everything but the pages themselves runs on.
#[derive(Clone)]
pub(crate) struct Outside {
    pub(crate) news: News,
    pub(crate) http: reqwest::Client,
    pub(crate) runtime: Handle,
}

/// Begins to do what the app says. This process ends when the app is gone.
pub(crate) fn open() -> Result<Outside> {
    let runtime = Builder::new_multi_thread()
        .worker_threads(THREADS)
        .enable_all()
        .build()
        .context("threads")?;
    let (tell, told) = mpsc::channel(NEWS);
    let outside = Outside {
        news: News(tell),
        http: http_client().context("connections")?,
        runtime: runtime.handle().clone(),
    };
    let sink = output().context("the output")?;
    let work = async {
        tokio::select! {
            read = obey() => read,
            written = write(sink, told) => written,
        }
    };
    thread::Builder::new()
        .name("link".to_owned())
        .spawn(move || {
            let ended = runtime.block_on(work);
            if let Err(problem) = &ended {
                tracing::error!(%problem, "the end");
            }
            end(ended.is_err().into());
        })
        .context("a thread")?;
    Ok(outside)
}

async fn obey() -> io::Result<()> {
    let mut orders = BufReader::new(tokio::io::stdin());
    while let Some(order) = veyvox_link::read::<PageOrder>(&mut orders).await? {
        post(|| pages::obey(order));
    }
    Ok(())
}

async fn write(
    sink: impl tokio::io::AsyncWrite + Unpin,
    mut news: mpsc::Receiver<PageNews>,
) -> io::Result<()> {
    let mut sink = BufWriter::new(sink);
    while let Some(first) = news.recv().await {
        veyvox_link::write(&mut sink, &first).await?;
        while let Ok(next) = news.try_recv() {
            veyvox_link::write(&mut sink, &next).await?;
        }
        sink.flush().await?;
    }
    Ok(())
}

/// Where the app listens. Whatever else is written to the usual output of this program and
/// of those that it starts would break what is said there, so that goes to the log.
#[cfg(unix)]
fn output() -> io::Result<tokio::fs::File> {
    let app = rustix::io::dup(rustix::stdio::stdout())?;
    rustix::stdio::dup2_stdout(rustix::stdio::stderr())?;
    Ok(tokio::fs::File::from_std(std::fs::File::from(app)))
}

/// Where the app listens. The processes that this one starts do not have it on Windows.
#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "elsewhere it can fail")]
fn output() -> io::Result<tokio::io::Stdout> {
    Ok(tokio::io::stdout())
}

type Work = Box<dyn FnOnce() + Send>;

wrap_task! {
    struct Once {
        work: Arc<Mutex<Option<Work>>>,
    }

    impl Task {
        fn execute(&self) {
            let work = self.work.lock().take();
            if let Some(work) = work {
                work();
            }
        }
    }
}

/// Does something on the thread of CEF, where everything about pages is. In the order it was
/// asked for.
pub(crate) fn post(work: impl FnOnce() + Send + 'static) {
    let work: Work = Box::new(work);
    let is_taken: c_int = post_task(
        ThreadId::UI,
        Some(&mut Once::new(Arc::new(Mutex::new(Some(work))))),
    );
    if is_taken == 0 {
        tracing::warn!("CEF is not there");
    }
}
