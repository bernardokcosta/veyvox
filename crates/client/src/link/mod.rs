//! The connection to the server, on a computer and in a browser.

#[cfg(not(target_arch = "wasm32"))]
#[path = "computer.rs"]
mod socket;
#[cfg(target_arch = "wasm32")]
#[path = "page.rs"]
mod socket;

use std::{io, pin::Pin, time::Duration};

use tokio::sync::mpsc;
use veyvox_protocol::ClientEvent;

use self::socket::Stream;
pub use self::socket::http_client;
#[cfg(not(target_arch = "wasm32"))]
pub use self::socket::{OpenSocket, open_socket, outside_client, prepare_encryption};
use crate::{
    Origin, Token,
    connection::{Action, Connection, Notice},
    tasks,
    time::{Instant, sleep_until, timeout},
};

/// How long opening a socket or sending something may take.
const PATIENCE: Duration = Duration::from_secs(20);
/// Events the client did not look at yet. The server stops keeping more itself, and
/// starts over with whoever does not keep up.
const NOTICES: usize = 256;
/// What the client wants to say and nobody took yet.
const COMMANDS: usize = 64;

/// The connection of a signed-in account, driven by a task of its own. It ends when this
/// is dropped.
#[derive(Debug)]
pub struct Link {
    commands: mpsc::Sender<Command>,
    notices: mpsc::Receiver<Notice>,
}

/// Talks over a [`Link`] from elsewhere.
#[derive(Debug, Clone)]
pub struct Speaker(mpsc::Sender<Command>);

#[derive(Debug)]
enum Command {
    Send(ClientEvent),
    Check { network_changed: bool },
}

impl Link {
    /// Connects, and connects again for as long as this exists. Needs a tokio runtime on a
    /// computer.
    #[must_use]
    pub fn open(http: reqwest::Client, origin: Origin, token: &Token) -> Self {
        let (commands, orders) = mpsc::channel(COMMANDS);
        let (told, notices) = mpsc::channel(NOTICES);
        let driver = Driver {
            http,
            origin,
            start: Instant::now(),
            connection: Connection::new(token.clone(), Duration::ZERO, rand::random),
            socket: Socket::None,
            orders,
            told,
        };
        tasks::begin(driver.run());
        Self { commands, notices }
    }

    /// The next thing to know. `None` once the connection ended for good.
    pub async fn next(&mut self) -> Option<Notice> {
        self.notices.recv().await
    }

    /// Something that can say things while another waits for [`Self::next`].
    #[must_use]
    pub fn speaker(&self) -> Speaker {
        Speaker(self.commands.clone())
    }
}

impl Speaker {
    /// Says something. `false` if it cannot be taken now. Without a session it is lost,
    /// like everything said while a connection breaks.
    #[must_use]
    pub fn say(&self, event: ClientEvent) -> bool {
        self.0.try_send(Command::Send(event)).is_ok()
    }

    /// The network changed, or somebody came back to the app.
    pub fn check(&self, network_changed: bool) {
        // With a full queue the driver is awake anyway.
        let _ = self.0.try_send(Command::Check { network_changed });
    }
}

/// A socket on its way.
#[cfg(not(target_arch = "wasm32"))]
type Attempt = Pin<Box<dyn Future<Output = io::Result<Stream>> + Send>>;
#[cfg(target_arch = "wasm32")]
type Attempt = Pin<Box<dyn Future<Output = io::Result<Stream>>>>;

enum Socket {
    None,
    Opening(Attempt),
    Open(Stream),
}

enum Step {
    Opened(io::Result<Stream>),
    /// `None` if the connection is over.
    Received(Option<String>),
}

impl Socket {
    /// What happens next. Never comes without a socket.
    async fn step(&mut self) -> Step {
        match self {
            Self::None => std::future::pending().await,
            Self::Opening(attempt) => Step::Opened(attempt.await),
            Self::Open(stream) => Step::Received(stream.next().await),
        }
    }
}

struct Driver {
    http: reqwest::Client,
    origin: Origin,
    start: Instant,
    connection: Connection,
    socket: Socket,
    orders: mpsc::Receiver<Command>,
    told: mpsc::Sender<Notice>,
}

impl Driver {
    async fn run(mut self) {
        loop {
            self.act().await;
            while let Some(notice) = self.connection.next_notice() {
                if self.told.send(notice).await.is_err() {
                    return;
                }
            }

            let deadline = self.connection.deadline().map(|after| self.start + after);
            tokio::select! {
                order = self.orders.recv() => match order {
                    Some(Command::Send(event)) => {
                        tracing::trace!(?event, "said");
                        if !self.connection.send(&event) {
                            tracing::debug!("nobody to say it to");
                        }
                    }
                    Some(Command::Check { network_changed }) => {
                        self.connection.check(network_changed, self.start.elapsed());
                    }
                    None => {
                        self.connection.stop();
                        self.act().await;
                        return;
                    }
                },
                step = self.socket.step() => self.happened(step),
                () = sleep_until(deadline.unwrap_or(self.start)), if deadline.is_some() => {
                    self.connection.wake(self.start.elapsed());
                }
            }
        }
    }

    fn happened(&mut self, step: Step) {
        let now = self.start.elapsed();
        match step {
            Step::Opened(Ok(stream)) => {
                self.socket = Socket::Open(stream);
                self.connection.opened(now);
            }
            Step::Opened(Err(error)) => {
                tracing::info!(%error, "no connection");
                self.closed();
            }
            Step::Received(Some(text)) => self.connection.received(&text, now),
            Step::Received(None) => self.closed(),
        }
    }

    fn closed(&mut self) {
        self.socket = Socket::None;
        self.connection.closed(self.start.elapsed());
    }

    async fn act(&mut self) {
        while let Some(action) = self.connection.next_action() {
            match action {
                Action::Open => {
                    self.socket =
                        Socket::Opening(Box::pin(dial(self.http.clone(), self.origin.clone())));
                }
                Action::Send(text) => {
                    let Socket::Open(stream) = &mut self.socket else {
                        continue;
                    };
                    let sent = timeout(PATIENCE, stream.send(text)).await;
                    if !matches!(sent, Ok(true)) {
                        self.closed();
                    }
                }
                Action::Close => {
                    if let Socket::Open(stream) = &mut self.socket {
                        let _ = timeout(PATIENCE, stream.close()).await;
                    }
                    self.socket = Socket::None;
                }
            }
        }
    }
}

async fn dial(http: reqwest::Client, origin: Origin) -> io::Result<Stream> {
    timeout(PATIENCE, Stream::open(http, origin))
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
}
