//! Only one app runs at a time. Another start brings the first one to the front, and hands
//! over the link that it was started with.

use std::{io, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _},
    sync::mpsc,
    task::JoinHandle,
    time::{sleep, timeout},
};

use crate::{identity::Identity, system::instance::Door};

/// More than any link has. What is longer is not from this app.
const LONGEST: u64 = 8 * 1024;
/// The other app is on the same computer and answers at once, or not at all.
const PATIENCE: Duration = Duration::from_secs(5);

/// What a start found.
pub enum Claim {
    /// Nobody else. As long as this is kept, nobody else will be.
    First(Instance),
    /// Another one, which knows by now what this one was started with.
    Other,
}

/// The app that runs.
pub struct Instance {
    starts: mpsc::Receiver<Vec<String>>,
    task: JoinHandle<()>,
}

impl Instance {
    /// Becomes the one app that runs, or hands `arguments` over to it. Needs a tokio
    /// runtime.
    ///
    /// # Errors
    ///
    /// If the system lets nobody be the only one. Then it is better to run anyway.
    pub async fn claim(identity: &Identity, arguments: &[String]) -> io::Result<Claim> {
        let Some(door) = Door::open(&identity.key)? else {
            let given = timeout(PATIENCE, hand_over(&identity.key, arguments));
            if !matches!(given.await, Ok(Ok(()))) {
                tracing::warn!("another app runs and does not answer");
            }
            return Ok(Claim::Other);
        };
        Ok(Claim::First(Self::behind(door)))
    }

    /// Becomes the one app that runs after the one before, which is about to end. If it does
    /// not within `patience`, this is like [`Self::claim`].
    ///
    /// # Errors
    ///
    /// If the system lets nobody be the only one. Then it is better to run anyway.
    pub async fn take_over(
        identity: &Identity,
        arguments: &[String],
        patience: Duration,
    ) -> io::Result<Claim> {
        const PAUSE: Duration = Duration::from_millis(50);
        let free = timeout(patience, async {
            loop {
                if let Some(door) = Door::open(&identity.key)? {
                    return io::Result::Ok(door);
                }
                sleep(PAUSE).await;
            }
        });
        match free.await {
            Ok(door) => Ok(Claim::First(Self::behind(door?))),
            Err(_) => Self::claim(identity, arguments).await,
        }
    }

    fn behind(door: Door) -> Self {
        let (tell, starts) = mpsc::channel(4);
        let task = tokio::spawn(listen(door, tell));
        Self { starts, task }
    }

    /// Waits for another start, and returns what it was started with.
    pub async fn next(&mut self) -> Vec<String> {
        match self.starts.recv().await {
            Some(arguments) => arguments,
            // The system tells about no start any more.
            None => std::future::pending().await,
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn hand_over(key: &str, arguments: &[String]) -> io::Result<()> {
    let mut other = Door::knock(key).await?;
    other.write_all(arguments.join("\n").as_bytes()).await?;
    other.shutdown().await
}

async fn listen(mut door: Door, tell: mpsc::Sender<Vec<String>>) {
    loop {
        let visitor = match door.next().await {
            Ok(visitor) => visitor,
            Err(error) => {
                tracing::error!(%error, "another start will not be noticed");
                return;
            }
        };
        // One after the other: each is over at once.
        match timeout(PATIENCE, read(visitor)).await {
            Ok(Ok(arguments)) => {
                if tell.send(arguments).await.is_err() {
                    return;
                }
            }
            Ok(Err(error)) => tracing::warn!(%error, "another start said nothing useful"),
            Err(_) => tracing::warn!("another start did not finish"),
        }
    }
}

async fn read(visitor: impl AsyncRead + Unpin) -> io::Result<Vec<String>> {
    let mut text = Vec::new();
    let read = visitor.take(LONGEST).read_to_end(&mut text).await;
    // Windows calls it broken when the other side has gone.
    if let Err(error) = read
        && error.kind() != io::ErrorKind::BrokenPipe
    {
        return Err(error);
    }
    let text = String::from_utf8_lossy(&text);
    Ok(text.lines().map(ToOwned::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn arguments(all: &[&str]) -> Vec<String> {
        all.iter().map(|it| (*it).to_owned()).collect()
    }

    #[tokio::test]
    async fn another_start_hands_over_what_it_was_started_with() {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::beside(folder.path());
        let Claim::First(mut first) = Instance::claim(&identity, &[]).await.unwrap() else {
            panic!("somebody runs already");
        };

        for link in ["veyvox://join/a", "veyvox://join/b"] {
            let started = arguments(&["veyvox", link]);
            let other = Instance::claim(&identity, &started).await.unwrap();
            assert!(matches!(other, Claim::Other));
            assert_eq!(timeout(PATIENCE, first.next()).await, Ok(started));
        }
    }

    #[tokio::test]
    async fn whoever_takes_over_waits_for_the_end_of_the_one_before() {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::beside(folder.path());
        let Claim::First(mut first) = Instance::claim(&identity, &[]).await.unwrap() else {
            panic!("somebody runs already");
        };
        let started = arguments(&["--restarted"]);
        let short = Duration::from_millis(120);

        // One that stays hears of the other, as usual.
        let other = Instance::take_over(&identity, &started, short).await;
        assert!(matches!(other, Ok(Claim::Other)));
        assert_eq!(timeout(PATIENCE, first.next()).await, Ok(started));

        let next = tokio::spawn({
            let identity = identity.clone();
            async move { Instance::take_over(&identity, &[], PATIENCE).await }
        });
        sleep(short).await;
        assert!(!next.is_finished());
        drop(first);
        assert!(matches!(next.await.unwrap(), Ok(Claim::First(_))));
    }

    #[tokio::test]
    async fn the_next_one_is_first_again_when_the_app_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::beside(folder.path());
        let first = Instance::claim(&identity, &[]).await.unwrap();
        assert!(matches!(first, Claim::First(_)));
        drop(first);
        // The task lets go of the door when it is next asked to run.
        tokio::task::yield_now().await;
        tokio::time::sleep(Duration::from_millis(50)).await;

        let next = Instance::claim(&identity, &[]).await.unwrap();

        assert!(matches!(next, Claim::First(_)));
    }

    #[tokio::test]
    async fn apps_with_other_folders_run_beside_each_other() {
        let first = Instance::claim(&Identity::beside(Path::new("a one")), &[]).await;
        let other = Instance::claim(&Identity::beside(Path::new("a two")), &[]).await;

        assert!(matches!(first.unwrap(), Claim::First(_)));
        assert!(matches!(other.unwrap(), Claim::First(_)));
    }
}
