//! Connections of a computer: QUIC, and a WebSocket over the same client as all requests.

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use quinn::VarIntBoundsExceeded;
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{error::Elapsed, timeout},
};
use tokio_tungstenite::tungstenite::{self, Message};
use veyvox_client::{Origin, link::open_socket};
use veyvox_link::steady::SteadyFactory;
use veyvox_pages::realtime::{
    Way,
    wire::{Frames, framed},
};
use veyvox_protocol::games::Admission;
use wtransport::{
    ClientConfig, Connection, Endpoint, config::QuicTransportConfig, tls::Sha256Digest,
};

use super::{ARRIVED, MOST_RELAY_WAITING, MOST_WAITING, Step, read_relayed, relayed};

/// Reliable messages that wait to be written.
const QUEUE: usize = 1024;
/// Fast messages that wait for the window of QUIC, in bytes: four of the longest. The
/// oldest makes room, since more of them would only arrive later.
const DATAGRAMS_WAITING: usize = 4 * 1200;
/// More than one of them waits: the network is behind.
const BEHIND: usize = 1200;
/// As on the other end, see `crates/play/src/door.rs`.
const SILENCE: Duration = Duration::from_secs(10);
const SIGN_OF_LIFE: Duration = Duration::from_secs(2);

/// Whether this computer can connect without going through the server. Only its network may
/// say no.
#[must_use]
pub const fn has_direct_way() -> bool {
    true
}

/// Why a connection ended.
#[derive(Debug, thiserror::Error)]
enum Problem {
    #[error("the certificate has no fingerprint")]
    Certificate,
    #[error(transparent)]
    Time(#[from] VarIntBoundsExceeded),
    #[error("nobody answers")]
    Silence(#[from] Elapsed),
    #[error(transparent)]
    Endpoint(#[from] std::io::Error),
    #[error(transparent)]
    Connecting(#[from] wtransport::error::ConnectingError),
    #[error(transparent)]
    Connection(#[from] wtransport::error::ConnectionError),
    #[error(transparent)]
    Reading(#[from] wtransport::error::StreamReadError),
    #[error(transparent)]
    Writing(#[from] wtransport::error::StreamWriteError),
    #[error("a message is longer than anything that is sent")]
    TooLong,
    #[error(transparent)]
    Socket(#[from] tungstenite::Error),
    #[error("the other end closed it")]
    Closed,
}

/// Where fast messages go.
enum Kind {
    /// Past the reliable ones, once there is a connection.
    Direct(Arc<OnceLock<Connection>>),
    /// Behind them.
    Relayed,
}

/// A connection. It ends when this is dropped.
pub(crate) struct Line {
    kind: Kind,
    steps: mpsc::Receiver<Step>,
    queue: Queue,
    task: JoinHandle<()>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What waits to be written, in order.
#[derive(Clone)]
struct Queue {
    messages: mpsc::Sender<Bytes>,
    /// How many bytes of it.
    waiting: Arc<AtomicUsize>,
}

/// The other end of it.
struct Written {
    messages: mpsc::Receiver<Bytes>,
    waiting: Arc<AtomicUsize>,
}

fn queue() -> (Queue, Written) {
    let (sender, receiver) = mpsc::channel(QUEUE);
    let waiting = Arc::new(AtomicUsize::new(0));
    let queue = Queue {
        messages: sender,
        waiting: waiting.clone(),
    };
    let written = Written {
        messages: receiver,
        waiting,
    };
    (queue, written)
}

impl Queue {
    fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }

    /// `false` if too much waits already.
    fn push(&self, message: Vec<u8>) -> bool {
        if self.waiting() + message.len() > MOST_WAITING {
            return false;
        }
        self.waiting.fetch_add(message.len(), Ordering::Relaxed);
        self.messages.try_send(message.into()).is_ok()
    }
}

impl Written {
    async fn next(&mut self) -> Option<Bytes> {
        self.messages.recv().await
    }

    /// It is on its way.
    fn done(&self, length: usize) {
        self.waiting.fetch_sub(length, Ordering::Relaxed);
    }
}

impl Line {
    /// Connects to `veyvox-play` over QUIC, within this time.
    pub(crate) fn direct(admission: &Admission, patience: Duration) -> Self {
        let connection = Arc::new(OnceLock::new());
        let kept = connection.clone();
        let (url, certificate) = (admission.url.clone(), admission.certificate.clone());
        Self::start(Kind::Direct(connection), |steps, written| async move {
            run_direct(&url, &certificate, patience, &kept, &steps, written).await
        })
    }

    /// Connects through the server over a WebSocket, within this time.
    pub(crate) fn relayed(
        admission: &Admission,
        patience: Duration,
        server: &Origin,
        http: reqwest::Client,
    ) -> Self {
        let address = server.at(&admission.relay);
        let ticket = admission.ticket.clone();
        Self::start(Kind::Relayed, |steps, written| async move {
            let opened = timeout(patience, open_socket(&http, address)).await??;
            run_relayed(opened, ticket, patience, &steps, written).await
        })
    }

    fn start<Work: Future<Output = Result<(), Problem>> + Send + 'static>(
        kind: Kind,
        work: impl FnOnce(mpsc::Sender<Step>, Written) -> Work,
    ) -> Self {
        let (happened, steps) = mpsc::channel(ARRIVED);
        let (queue, written) = queue();
        let work = work(happened, written);
        let task = tokio::spawn(async move {
            if let Err(problem) = work.await {
                tracing::info!(%problem, "no connection to the other players");
            }
        });
        Self {
            kind,
            steps,
            queue,
            task,
        }
    }

    /// What happens next.
    pub(crate) async fn step(&mut self) -> Step {
        self.steps.recv().await.unwrap_or(Step::Ended)
    }

    /// Sends a message. `false` if that means the end, since too much waits.
    pub(crate) fn send(&self, message: Vec<u8>, way: Way) -> bool {
        match &self.kind {
            Kind::Direct(connection) => {
                if way == Way::Fast
                    && let Some(connection) = connection.get()
                    && connection
                        .max_datagram_size()
                        .is_some_and(|most| message.len() <= most)
                {
                    // An error says that the connection ends, which is noticed anyway.
                    let _ = connection.send_datagram(message);
                    return true;
                }
                self.queue.push(framed(&message))
            }
            Kind::Relayed => {
                if way == Way::Fast && self.queue.waiting() > MOST_RELAY_WAITING {
                    return true;
                }
                self.queue.push(relayed(&message, way))
            }
        }
    }

    /// Whether fast messages wait here, so that more of them would only arrive later.
    pub(crate) fn is_behind(&self) -> bool {
        match &self.kind {
            Kind::Direct(connection) => connection.get().is_some_and(|connection| {
                let space = connection.quic_connection().datagram_send_buffer_space();
                DATAGRAMS_WAITING.saturating_sub(space) > BEHIND
            }),
            Kind::Relayed => self.queue.waiting() > MOST_RELAY_WAITING / 2,
        }
    }
}

fn settings(certificate: &str) -> Result<ClientConfig, Problem> {
    let fingerprint: [u8; 32] = STANDARD
        .decode(certificate)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(Problem::Certificate)?;
    let mut transport = QuicTransportConfig::default();
    transport
        .congestion_controller_factory(Arc::new(SteadyFactory))
        .datagram_send_buffer_size(DATAGRAMS_WAITING)
        .keep_alive_interval(Some(SIGN_OF_LIFE))
        .max_idle_timeout(Some(SILENCE.try_into()?));
    let mut settings = ClientConfig::builder()
        .with_bind_default()
        .with_server_certificate_hashes([Sha256Digest::new(fingerprint)])
        .build();
    settings
        .quic_config_mut()
        .transport_config(Arc::new(transport));
    Ok(settings)
}

async fn run_direct(
    url: &str,
    certificate: &str,
    patience: Duration,
    kept: &OnceLock<Connection>,
    steps: &mpsc::Sender<Step>,
    mut written: Written,
) -> Result<(), Problem> {
    let settings = settings(certificate)?;
    let (connection, (mut sink, mut source)) = timeout(patience, async {
        let connection = Endpoint::client(settings)?.connect(url).await?;
        let stream = connection.accept_bi().await?;
        Ok::<_, Problem>((connection, stream))
    })
    .await??;
    let connection = kept.get_or_init(|| connection);
    tell(steps, Step::Connected).await?;

    let datagrams = async {
        loop {
            let message = connection.receive_datagram().await?.payload();
            // Whoever is this far behind is better off with the next one.
            let _ = steps.try_send(Step::Received(message.to_vec(), Way::Fast));
        }
    };
    let stream = async {
        let mut frames = Frames::default();
        let mut buffer = vec![0; 16 * 1024];
        loop {
            let length = source.read(&mut buffer).await?.ok_or(Problem::Closed)?;
            frames.push(&buffer[..length]);
            while let Some(message) = frames.take().map_err(|_| Problem::TooLong)? {
                tell(steps, Step::Received(message, Way::Reliable)).await?;
            }
        }
    };
    let writer = async {
        while let Some(message) = written.next().await {
            sink.write_all(&message).await?;
            written.done(message.len());
        }
        Ok(())
    };
    tokio::select! {
        ended = datagrams => ended,
        ended = stream => ended,
        ended = writer => ended,
    }
}

async fn run_relayed(
    socket: veyvox_client::link::OpenSocket,
    ticket: String,
    patience: Duration,
    steps: &mpsc::Sender<Step>,
    mut written: Written,
) -> Result<(), Problem> {
    let (mut sink, mut source) = socket.split();
    sink.send(Message::text(ticket)).await?;

    let reader = async {
        // A ticket that is not good gets no answer.
        let mut message = timeout(patience, source.next()).await?;
        tell(steps, Step::Connected).await?;
        loop {
            match message.ok_or(Problem::Closed)?? {
                Message::Binary(bytes) => {
                    let step = read_relayed(&bytes).ok_or(Problem::Closed)?;
                    tell(steps, step).await?;
                }
                Message::Close(_) => return Err(Problem::Closed),
                _ => {}
            }
            message = source.next().await;
        }
    };
    let writer = async {
        while let Some(message) = written.next().await {
            let length = message.len();
            sink.send(Message::Binary(message)).await?;
            written.done(length);
        }
        Ok(())
    };
    tokio::select! {
        ended = reader => ended,
        ended = writer => ended,
    }
}

async fn tell(steps: &mpsc::Sender<Step>, step: Step) -> Result<(), Problem> {
    steps.send(step).await.map_err(|_| Problem::Closed)
}
