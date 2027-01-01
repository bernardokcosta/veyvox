//! What the server does by itself, again and again.

use std::time::Duration;

use tokio::time::{Instant, MissedTickBehavior, interval_at};
use veyvox_services::{Result, storage::CHECK_MINUTES};
use veyvox_store::backups::Reason;

use crate::{Server, backups};

const SECOND: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_hours(1);
const DAY: Duration = Duration::from_hours(24);
const DISK: Duration = Duration::from_mins(CHECK_MINUTES as u64);
/// How often it is seen whether an update can be installed. What is the newest version is
/// asked every six hours.
const UPDATE: Duration = Duration::from_mins(10);

/// Starts all of it. It ends with the program.
pub fn start(server: &Server) {
    every(
        server,
        HOUR,
        "forgetting old requests",
        |server| async move { server.app.forget_send_keys().await },
    );
    every(
        server,
        HOUR,
        "deleting groups without members",
        |server| async move { server.app.delete_empty_groups().await },
    );
    every(
        server,
        HOUR,
        "deleting unfinished uploads",
        |server| async move { server.app.remove_expired_uploads().await.map(drop) },
    );
    every(
        server,
        DAY,
        "deleting files nobody sees",
        |server| async move { server.app.clean_storage(false).await.map(drop) },
    );
    every(
        server,
        DISK,
        "making room on the disk",
        |server| async move { server.app.relieve_disk().await.map(drop) },
    );
    // Not at once: whoever has just started it wants to use it.
    after(
        server,
        UPDATE,
        UPDATE,
        "updating Veyvox",
        |server| async move { server.app.update_by_itself().await },
    );

    start_games(server);

    if let Some(period) = server.config.backups.every {
        // Not at once, or a server that cannot stay up would soon have only copies of
        // its last minutes.
        after(server, period, period, "making a backup", back_up);
    }
}

/// Finds the games that are installed, and then lets them go on second by second.
fn start_games(server: &Server) {
    let app = server.app.clone();
    tokio::spawn(async move {
        if let Err(failure) = app.start_games().await {
            tracing::error!(%failure, "games cannot be played");
        }
        app.prepare_games().await;
    });
    every(server, SECOND, "letting games go on", |server| async move {
        // By itself: a game that takes long does not hold up the others.
        tokio::spawn(async move { server.app.tick_games().await });
        Ok(())
    });

    let period = server.config.update_games_every;
    after(
        server,
        period,
        period,
        "updating games",
        |server| async move {
            server.app.update_games().await;
            Ok(())
        },
    );
}

async fn back_up(server: Server) -> Result<()> {
    let started = Instant::now();
    let made = backups::make(&server.config, Reason::Scheduled).await;
    server.metrics.count_backup(made.is_ok(), started.elapsed());

    let path = made?;
    tracing::info!(path = %path.display(), "a backup was made");
    // By itself: one that takes long must not keep the next backup from being made.
    tokio::spawn(server.config.backups.clone().take_away(path));
    Ok(())
}

/// Does something now and then after every `period`. One time that fails, or takes
/// longer than the period, does not keep the next from happening.
fn every<Work, Done>(server: &Server, period: Duration, name: &'static str, work: Work)
where
    Work: Fn(Server) -> Done + Send + 'static,
    Done: Future<Output = Result<()>> + Send,
{
    after(server, Duration::ZERO, period, name, work);
}

/// The same, but waits before the first time.
fn after<Work, Done>(
    server: &Server,
    wait: Duration,
    period: Duration,
    name: &'static str,
    work: Work,
) where
    Work: Fn(Server) -> Done + Send + 'static,
    Done: Future<Output = Result<()>> + Send,
{
    let server = server.clone();
    tokio::spawn(async move {
        let mut ticks = interval_at(Instant::now() + wait, period);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            if let Err(failure) = work(server.clone()).await {
                tracing::error!(%failure, "{name} failed");
            }
        }
    });
}
