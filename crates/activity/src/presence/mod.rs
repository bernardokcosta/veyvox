//! Games that tell what is played in them.
//!
//! Many tell it to Discord, over a socket or pipe of this computer with a known name. By
//! listening there too, what they tell can be shown here. Nothing of it goes to Discord.
//!
//! There are ten names. One that another program listens at is left to it, so a game can
//! find Discord first if that runs; then only what Discord shows is richer.

mod connection;
mod frame;
mod shown;
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "unix.rs")]
mod system;
mod told;

use std::{sync::Arc, time::Duration};

use futures_util::future::join_all;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    runtime::Handle,
    sync::{Semaphore, watch},
    task::{AbortHandle, JoinSet},
    time::sleep,
};

use self::{shown::Pushes, system::Listener};

pub(crate) use self::{shown::Push, system::Place};

/// How many names there are: programs try them in turn.
const NAMES: usize = 10;
/// The most programs at once. Nobody plays that many games.
const MOST_PROGRAMS: usize = 32;
/// How long something is still shown when a program is gone: some connect again at once.
const GRACE: Duration = Duration::from_millis(2500);
/// How long to wait when no connection can be taken, like when there are too many files.
const AGAIN: Duration = Duration::from_secs(1);

/// The usual places on this computer.
pub(crate) fn places() -> Vec<Place> {
    system::places("discord-ipc")
}

/// Listens to programs until it is dropped.
pub(crate) struct Server(AbortHandle);

impl Server {
    /// Listens at all places nobody else listens at. `shown` gets what is to be shown.
    pub(crate) fn start(
        runtime: &Handle,
        places: Vec<Place>,
        shown: watch::Sender<Option<Push>>,
    ) -> Self {
        let task = runtime.spawn(async move {
            let guests = Guests {
                pushes: Arc::new(Pushes::new(shown)),
                space: Arc::new(Semaphore::new(MOST_PROGRAMS)),
            };
            let listeners = join_all(places.into_iter().map(Listener::open)).await;
            let listeners: Vec<_> = listeners.into_iter().flatten().collect();
            tracing::debug!(count = listeners.len(), "listening to games");
            join_all(
                listeners
                    .into_iter()
                    .map(|listener| guests.welcome(listener)),
            )
            .await;
        });

        Self(task.abort_handle())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The programs that are connected.
struct Guests {
    pushes: Arc<Pushes>,
    space: Arc<Semaphore>,
}

impl Guests {
    async fn welcome(&self, mut listener: Listener) {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                stream = listener.next() => match stream {
                    Ok(stream) => {
                        if let Some(task) = self.serve(stream) {
                            connections.spawn(task);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "a game could not connect");
                        sleep(AGAIN).await;
                    }
                },
                Some(_) = connections.join_next() => {}
            }
        }
    }

    /// Nothing if there is no space: the program is sent away.
    fn serve(
        &self,
        stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    ) -> Option<impl Future<Output = ()> + Send + 'static> {
        let space = Arc::clone(&self.space).try_acquire_owned().ok()?;
        let pushes = Arc::clone(&self.pushes);

        Some(async move {
            let _space = space;
            let number = pushes.number();
            if let Err(error) = connection::talk(stream, number, &pushes).await {
                tracing::debug!(%error, "a game is gone");
            }
            if pushes.has(number) {
                sleep(GRACE).await;
                pushes.set(number, None);
            }
        })
    }
}

#[cfg(test)]
mod tests;
