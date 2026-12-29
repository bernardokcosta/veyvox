//! Time, sleep and priority on Linux.

use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};
use tokio::{task::JoinHandle, time::sleep};
use zbus::{Connection, export::futures_util::StreamExt as _, proxy, zvariant::OwnedFd};

use crate::power::Power;

/// Less than the five seconds that the system waits at most.
const FAREWELL: Duration = Duration::from_secs(1);

pub(crate) fn uptime() -> Duration {
    let time = clock_gettime(ClockId::Boottime);
    let seconds = u64::try_from(time.tv_sec).unwrap_or_default();
    Duration::new(seconds, u32::try_from(time.tv_nsec).unwrap_or_default())
}

/// Nobody but an administrator can raise it, and nothing is slowed down here because its
/// window is covered.
pub(crate) const fn raise_priority() {}

/// The system tells until this is dropped.
pub(crate) struct Watch(JoinHandle<()>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1",
    gen_blocking = false
)]
trait Manager {
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<OwnedFd>;

    #[zbus(signal)]
    fn prepare_for_sleep(&self, is_before: bool) -> zbus::Result<()>;
}

type Tell = Box<dyn Fn(Power) + Send + Sync>;

#[expect(clippy::unnecessary_wraps, reason = "other systems can refuse at once")]
pub(crate) fn watch(tell: Tell) -> Result<Watch, zbus::Error> {
    Ok(Watch(tokio::spawn(async move {
        let result = async {
            let connection = Connection::system().await?;
            listen(&connection, &tell).await
        };
        if let Err(error) = result.await {
            tracing::info!(%error, "nobody tells when the computer sleeps");
        }
    })))
}

async fn listen(connection: &Connection, tell: &Tell) -> zbus::Result<()> {
    let manager = ManagerProxy::new(connection).await?;
    let mut news = manager.receive_prepare_for_sleep().await?;
    // As long as this is open the system waits a moment before it sleeps.
    let mut lock = wait_for_us(&manager).await;
    while let Some(signal) = news.next().await {
        if signal.args()?.is_before {
            tell(Power::Sleeps);
            sleep(FAREWELL).await;
            lock = None;
        } else {
            tell(Power::Woke);
            lock = wait_for_us(&manager).await;
        }
    }
    drop(lock);
    Ok(())
}

async fn wait_for_us(manager: &ManagerProxy<'_>) -> Option<OwnedFd> {
    let lock = manager.inhibit("sleep", "Veyvox", "Leaves calls", "delay");
    lock.await
        .inspect_err(|error| tracing::debug!(%error, "the system does not wait before it sleeps"))
        .ok()
}

#[proxy(
    interface = "org.freedesktop.ScreenSaver",
    default_service = "org.freedesktop.ScreenSaver",
    default_path = "/org/freedesktop/ScreenSaver",
    gen_blocking = false
)]
trait ScreenSaver {
    fn inhibit(&self, who: &str, why: &str) -> zbus::Result<u32>;
}

/// Keeps the screen on while it is there: the desktop does it for as long as somebody is
/// connected who asked for it.
pub(crate) struct Awake(JoinHandle<()>);

impl Drop for Awake {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[expect(clippy::unnecessary_wraps, reason = "other systems can refuse at once")]
pub(crate) fn keep_awake(why: &str) -> Result<Awake, zbus::Error> {
    let why = why.to_owned();
    Ok(Awake(tokio::spawn(async move {
        let result = async {
            // One of its own, which ends with this.
            let connection = Connection::session().await?;
            let screen = ScreenSaverProxy::new(&connection).await?;
            screen.inhibit("Veyvox", &why).await?;
            zbus::Result::Ok(connection)
        };
        match result.await {
            Ok(_connection) => std::future::pending().await,
            Err(error) => tracing::info!(%error, "the screen can go dark"),
        }
    })))
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::used_underscore_binding,
        reason = "the macro for methods that are called through D-Bus names all of them"
    )]

    use tokio::{net::UnixStream, sync::mpsc, time::timeout};
    use zbus::{SignalContext, connection::Builder, interface};

    use super::*;

    struct Computer(mpsc::UnboundedSender<OwnedFd>);

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Computer {
        fn inhibit(&self, what: &str, _who: &str, _why: &str, mode: &str) -> OwnedFd {
            assert_eq!((what, mode), ("sleep", "delay"));
            let (own, other) = std::os::unix::net::UnixStream::pair().unwrap();
            self.0.send(std::os::fd::OwnedFd::from(own).into()).unwrap();
            std::os::fd::OwnedFd::from(other).into()
        }

        #[zbus(signal)]
        async fn prepare_for_sleep(
            context: &SignalContext<'_>,
            is_before: bool,
        ) -> zbus::Result<()>;
    }

    #[tokio::test]
    async fn the_computer_waits_before_it_sleeps_and_says_that_it_woke() {
        const PLACE: &str = "/org/freedesktop/login1";
        let (own, other) = UnixStream::pair().unwrap();
        let (locked, mut locks) = mpsc::unbounded_channel();
        let computer = async {
            let guid = zbus::Guid::generate();
            let builder = Builder::unix_stream(other).server(guid).unwrap().p2p();
            let builder = builder.serve_at(PLACE, Computer(locked)).unwrap();
            builder.build().await.unwrap()
        };
        let own = async { Builder::unix_stream(own).p2p().build().await.unwrap() };
        let (computer, own) = tokio::join!(computer, own);
        let (tell, mut told) = mpsc::unbounded_channel();
        let tell: Tell = Box::new(move |power| tell.send(power).unwrap());
        let _task = tokio::spawn(async move { listen(&own, &tell).await });
        let long = Duration::from_secs(5);
        let lock = timeout(long, locks.recv()).await.unwrap().unwrap();

        let context = SignalContext::new(&computer, PLACE).unwrap();
        Computer::prepare_for_sleep(&context, true).await.unwrap();
        assert_eq!(
            timeout(long, told.recv()).await.unwrap(),
            Some(Power::Sleeps)
        );
        // The app lets go of its end when it has had its moment.
        let mut lock = std::os::unix::net::UnixStream::from(std::os::fd::OwnedFd::from(lock));
        lock.set_read_timeout(Some(long)).unwrap();
        let read =
            tokio::task::spawn_blocking(move || std::io::Read::read(&mut lock, &mut [0]).unwrap());
        assert_eq!(read.await.unwrap(), 0);

        Computer::prepare_for_sleep(&context, false).await.unwrap();
        assert_eq!(timeout(long, told.recv()).await.unwrap(), Some(Power::Woke));
        assert!(timeout(long, locks.recv()).await.unwrap().is_some());
    }
}
