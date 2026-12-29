//! What plays on Windows, from what its own controls for media show.
//!
//! Windows tells when something about a player changes. All players are then read again,
//! which takes some milliseconds, and only the interesting one is told about.

mod sessions;
mod window;

use std::{sync::Arc, time::Duration};

use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
    task::AbortHandle,
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
};

use self::sessions::{Session, Sessions, choose};
use super::News;

/// Changes come in groups: a new song has a new title, then a new length.
const TOGETHER: Duration = Duration::from_millis(100);
/// How often the title of a window is read, which nobody tells about.
const WINDOW: Duration = Duration::from_secs(2);
/// How often players are read even if none told anything, as some forget to.
const ANYWAY: Duration = Duration::from_secs(20);
/// How long to wait before trying again where the controls do not work.
const AGAIN: Duration = Duration::from_secs(60);
/// A player that does not answer must not keep the others from being read.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long `NetEase` has to play without telling Windows before a person is told.
const HIDDEN: Duration = Duration::from_secs(10);

/// Listens to players until it is dropped.
pub(crate) struct Listening(AbortHandle);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Tells what plays. `netease` are the processes of that player, whose window is only
/// looked for while there are some.
pub(crate) fn listen(
    runtime: &Handle,
    netease: watch::Receiver<Vec<u32>>,
    tell: impl Fn(News) + Send + Sync + 'static,
) -> Listening {
    let task = runtime.spawn(async move {
        loop {
            if let Err(error) = follow(netease.clone(), &tell).await {
                tracing::warn!(%error, "players are not listened to");
            }
            tell(News::Silence);
            sleep(AGAIN).await;
        }
    });

    Listening(task.abort_handle())
}

async fn follow(
    mut netease: watch::Receiver<Vec<u32>>,
    tell: &(impl Fn(News) + Send + Sync),
) -> windows::core::Result<()> {
    let changed = Arc::new(Notify::new());
    let mut sessions = Sessions::open(&changed).await?;
    let mut hidden = Hidden::default();
    let mut window = interval(WINDOW);
    let mut anyway = interval(ANYWAY);
    window.set_missed_tick_behavior(MissedTickBehavior::Delay);
    anyway.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut players = sessions.read().await?;

    loop {
        let processes = netease.borrow_and_update().clone();
        let is_open = players.iter().any(Session::is_netease);
        let song = (!processes.is_empty() && !is_open)
            .then(|| window::song(&processes))
            .flatten();
        if hidden.is_too_long(song.is_some(), Instant::now()) {
            tell(News::PlaysHidden);
        }
        let track = choose(&players, crate::now()).or(song);
        tell(track.map_or(News::Silence, News::Plays));

        tokio::select! {
            () = changed.notified() => {
                sleep(TOGETHER).await;
                players = sessions.read().await?;
            }
            _ = anyway.tick() => players = sessions.read().await?,
            _ = window.tick(), if !processes.is_empty() && !is_open => {}
            Ok(()) = netease.changed() => {}
        }
    }
}

/// How long something has played that Windows does not know. A person is told once.
#[derive(Debug, Default)]
struct Hidden {
    since: Option<Instant>,
    is_told: bool,
}

impl Hidden {
    fn is_too_long(&mut self, plays: bool, now: Instant) -> bool {
        if !plays || self.is_told {
            self.since = None;
            return false;
        }

        let since = *self.since.get_or_insert(now);
        self.is_told = now.duration_since(since) >= HIDDEN;
        self.is_told
    }
}

/// Waits for an answer of Windows, but not for ever.
async fn answer<T>(
    asked: windows::core::Result<impl IntoFuture<Output = windows::core::Result<T>>>,
) -> windows::core::Result<T> {
    let late = |_| windows::core::Error::from(windows::Win32::Foundation::E_ABORT);
    timeout(PATIENCE, asked?.into_future())
        .await
        .map_err(late)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_is_told_once_that_a_player_hides() {
        let start = Instant::now();
        let mut hidden = Hidden::default();
        let mut after =
            |seconds, plays| hidden.is_too_long(plays, start + Duration::from_secs(seconds));

        assert!(!after(0, true));
        assert!(!after(9, true));
        assert!(!after(10, false), "it stopped");
        assert!(!after(11, true), "it begins again");
        assert!(after(21, true));
        assert!(!after(60, true), "told already");
    }

    /// Reads what plays on this computer. Only that it works is told, not what plays.
    #[tokio::test]
    async fn players_of_this_computer_are_read() {
        let changed = Arc::new(Notify::new());
        // A computer without the parts of Windows for media has none.
        let Ok(mut sessions) = Sessions::open(&changed).await else {
            return;
        };

        assert!(sessions.read().await.is_ok());
    }
}
