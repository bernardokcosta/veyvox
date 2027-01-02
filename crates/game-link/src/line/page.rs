//! Connections of a browser: WebTransport and WebSocket.
//!
//! `web-sys` has WebTransport only behind a flag for the compiler, so it is asked for by its
//! names here.

use std::{
    cell::{Cell, RefCell},
    pin::Pin,
    rc::Rc,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::sync::mpsc::{self, UnboundedReceiver, unbounded_channel};
use veyvox_client::{
    Origin,
    time::{Elapsed, timeout},
};
use veyvox_pages::realtime::{
    Way,
    wire::{Frames, framed},
};
use veyvox_protocol::games::Admission;
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    BinaryType, CloseEvent, MessageEvent, ReadableStream, ReadableStreamDefaultReader, WebSocket,
    WritableStream, WritableStreamDefaultWriter,
    js_sys::{Array, ArrayBuffer, Function, Object, Promise, Reflect, Uint8Array, global},
};

use super::{ARRIVED, MOST_RELAY_WAITING, MOST_WAITING, Step, read_relayed, relayed};

const TRANSPORT: &str = "WebTransport";
/// Fast messages that may wait. The network is behind; more would arrive too late.
const MOST_FAST_WAITING: usize = 4;
/// Fast messages older than this, in milliseconds, are thrown away before they are sent.
/// After the network stood still for 0.7 s, 95 % of the inputs then took 129 ms, and 153 to
/// 268 ms without it (120 ms there and back, 5 % loss). Another congestion control than
/// `low-latency` took over 400.
const FAST_KEPT_MS: f64 = 100.0;
/// Fast messages that the browser keeps until they are read. By itself it keeps one, and of two
/// that arrive together the first was lost: a tenth of them, on a network that loses none.
const MOST_FAST_ARRIVED: f64 = 64.0;

/// Whether this browser can connect without going through the server.
#[must_use]
pub fn has_direct_way() -> bool {
    Reflect::has(&global(), &TRANSPORT.into()).unwrap_or(false)
}

/// Why a connection ended.
#[derive(Debug, thiserror::Error)]
enum Problem {
    #[error("the certificate has no fingerprint")]
    Certificate,
    #[error("nobody answers")]
    Silence(#[from] Elapsed),
    #[error("a message is longer than anything that is sent")]
    TooLong,
    #[error("the browser says {0}")]
    Browser(String),
    #[error("the other end closed it")]
    Closed,
}

impl From<JsValue> for Problem {
    fn from(problem: JsValue) -> Self {
        Self::Browser(format!("{problem:?}"))
    }
}

enum Kind {
    Direct(Rc<Direct>),
    Relayed(Rc<Relayed>),
}

/// A connection. It ends when this is dropped.
pub(crate) struct Line {
    kind: Kind,
    steps: mpsc::Receiver<Step>,
    /// What connects and reads. It goes on while somebody waits for the next step.
    work: Pin<Box<dyn Future<Output = Result<(), Problem>>>>,
}

impl Line {
    /// Connects to `veyvox-play` over QUIC, within this time.
    pub(crate) fn direct(admission: &Admission, patience: Duration) -> Self {
        let (happened, steps) = mpsc::channel(ARRIVED);
        let line = Rc::<Direct>::default();
        let (url, certificate) = (admission.url.clone(), admission.certificate.clone());
        let own = Rc::clone(&line);
        Self {
            kind: Kind::Direct(line),
            steps,
            work: Box::pin(
                async move { own.connect(&url, &certificate, patience, &happened).await },
            ),
        }
    }

    /// Connects through the server over a WebSocket, within this time.
    pub(crate) fn relayed(
        admission: &Admission,
        patience: Duration,
        server: &Origin,
        _http: reqwest::Client,
    ) -> Self {
        let (happened, steps) = mpsc::channel(ARRIVED);
        let line = Rc::<Relayed>::default();
        let (address, ticket) = (address(server, &admission.relay), admission.ticket.clone());
        let own = Rc::clone(&line);
        Self {
            kind: Kind::Relayed(line),
            steps,
            work: Box::pin(async move { own.connect(&address, ticket, patience, &happened).await }),
        }
    }

    /// What happens next.
    pub(crate) async fn step(&mut self) -> Step {
        tokio::select! {
            // What arrived comes before the end.
            biased;
            step = self.steps.recv() => step.unwrap_or(Step::Ended),
            ended = &mut self.work => {
                if let Err(problem) = ended {
                    tracing::info!(%problem, "no connection to the other players");
                }
                Step::Ended
            }
        }
    }

    /// Sends a message. `false` if that means the end, since too much waits.
    #[expect(clippy::needless_pass_by_value, reason = "a computer keeps it")]
    pub(crate) fn send(&self, message: Vec<u8>, way: Way) -> bool {
        match &self.kind {
            Kind::Direct(line) => line.send(&message, way),
            Kind::Relayed(line) => line.send(&message, way),
        }
    }

    /// Whether fast messages wait here, so that more of them would only arrive later.
    pub(crate) fn is_behind(&self) -> bool {
        match &self.kind {
            Kind::Direct(line) => line.fast_waiting.get() > 1,
            Kind::Relayed(line) => line.waiting() > MOST_RELAY_WAITING / 2,
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        match &self.kind {
            Kind::Direct(line) => line.close(),
            Kind::Relayed(line) => line.close(),
        }
    }
}

fn address(server: &Origin, path: &str) -> String {
    let mut address = server.at(path);
    let scheme = if server.is_plain() { "ws" } else { "wss" };
    // Fails only for addresses that are not of the web, and those are no servers.
    let _ = address.set_scheme(scheme);
    address.into()
}

/// A connection over QUIC.
#[derive(Default)]
struct Direct {
    connection: RefCell<Option<JsValue>>,
    sinks: RefCell<Option<Sinks>>,
    /// How many fast messages wait.
    fast_waiting: Rc<Cell<usize>>,
    /// How many bytes of reliable ones.
    reliable_waiting: Rc<Cell<usize>>,
}

/// Where messages go once there is a connection.
#[derive(Clone)]
struct Sinks {
    datagrams: JsValue,
    fast: WritableStreamDefaultWriter,
    reliable: WritableStreamDefaultWriter,
}

impl Direct {
    async fn connect(
        &self,
        url: &str,
        certificate: &str,
        patience: Duration,
        steps: &mpsc::Sender<Step>,
    ) -> Result<(), Problem> {
        let connection = open(url, certificate)?;
        self.connection.replace(Some(connection.clone()));
        // It is rejected when the connection fails, and that is known without it.
        let closed: Promise = get(&connection, "closed")?.unchecked_into();
        spawn_local(async move {
            let _ = JsFuture::from(closed).await;
        });

        let stream = timeout(patience, async {
            let ready: Promise = get(&connection, "ready")?.unchecked_into();
            JsFuture::from(ready).await?;
            let streams = reader(&get(&connection, "incomingBidirectionalStreams")?);
            next(&streams).await?.ok_or(Problem::Closed)
        })
        .await??;

        let datagrams = get(&connection, "datagrams")?;
        Reflect::set(&datagrams, &"outgoingMaxAge".into(), &FAST_KEPT_MS.into())?;
        let most = MOST_FAST_ARRIVED.into();
        Reflect::set(&datagrams, &"incomingHighWaterMark".into(), &most)?;
        let fast = writable(&datagrams)?.get_writer()?;
        let reliable = get(&stream, "writable")?.unchecked_into::<WritableStream>();
        let messages = reader(&get(&datagrams, "readable")?);
        let bytes = reader(&get(&stream, "readable")?);
        self.sinks.replace(Some(Sinks {
            datagrams,
            fast,
            reliable: reliable.get_writer()?,
        }));
        tell(steps, Step::Connected).await?;

        let datagrams = async {
            while let Some(message) = next(&messages).await? {
                let message = message.unchecked_into::<Uint8Array>().to_vec();
                // Whoever is this far behind is better off with the next one.
                let _ = steps.try_send(Step::Received(message, Way::Fast));
            }
            Err(Problem::Closed)
        };
        let stream = async {
            let mut frames = Frames::default();
            while let Some(piece) = next(&bytes).await? {
                frames.push(&piece.unchecked_into::<Uint8Array>().to_vec());
                while let Some(message) = frames.take().map_err(|_| Problem::TooLong)? {
                    tell(steps, Step::Received(message, Way::Reliable)).await?;
                }
            }
            Err(Problem::Closed)
        };
        tokio::select! {
            ended = datagrams => ended,
            ended = stream => ended,
        }
    }

    fn send(&self, message: &[u8], way: Way) -> bool {
        let Some(sinks) = self.sinks.borrow().clone() else {
            return true;
        };
        if way == Way::Fast && message.len() <= most(&sinks.datagrams) {
            if self.fast_waiting.get() < MOST_FAST_WAITING {
                write(&sinks.fast, message, &self.fast_waiting, 1);
            }
            return true;
        }
        let bytes = framed(message);
        if self.reliable_waiting.get() + bytes.len() > MOST_WAITING {
            return false;
        }
        write(&sinks.reliable, &bytes, &self.reliable_waiting, bytes.len());
        true
    }

    fn close(&self) {
        if let Some(connection) = self.connection.take()
            && let Ok(close) = get(&connection, "close")
        {
            // It throws if it is over already.
            let _ = close.unchecked_into::<Function>().call0(&connection);
        }
    }
}

/// Begins to connect to who has this certificate, and to nobody else.
fn open(url: &str, certificate: &str) -> Result<JsValue, Problem> {
    let fingerprint = STANDARD
        .decode(certificate)
        .map_err(|_| Problem::Certificate)?;
    let hash = Object::new();
    Reflect::set(&hash, &"algorithm".into(), &"sha-256".into())?;
    let fingerprint = Uint8Array::from(fingerprint.as_slice());
    Reflect::set(&hash, &"value".into(), &fingerprint)?;
    let options = Object::new();
    let hashes = Array::of1(&hash);
    Reflect::set(&options, &"serverCertificateHashes".into(), &hashes)?;
    let control = "low-latency".into();
    Reflect::set(&options, &"congestionControl".into(), &control)?;

    let transport: Function = get(&global(), TRANSPORT)?
        .dyn_into()
        .map_err(|_| Problem::Browser(format!("there is no {TRANSPORT}")))?;
    let words = Array::of2(&url.into(), &options);
    Ok(Reflect::construct(&transport, &words)?)
}

/// Where datagrams go. The standard renamed it, and browsers have one name or the other.
fn writable(datagrams: &JsValue) -> Result<WritableStream, Problem> {
    let create = get(datagrams, "createWritable")?.dyn_into::<Function>();
    let writable = match create {
        Ok(create) => create.call0(datagrams)?,
        Err(_) => get(datagrams, "writable")?,
    };
    Ok(writable.unchecked_into())
}

/// The longest datagram, in bytes.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is some hundreds of bytes"
)]
fn most(datagrams: &JsValue) -> usize {
    let most = get(datagrams, "maxDatagramSize").ok();
    let most = most.and_then(|most| most.as_f64());
    most.map_or(usize::MAX, |most| most as usize)
}

fn get(from: &JsValue, name: &str) -> Result<JsValue, JsValue> {
    Reflect::get(from, &name.into())
}

fn reader(stream: &JsValue) -> ReadableStreamDefaultReader {
    let stream = stream.unchecked_ref::<ReadableStream>();
    stream.get_reader().unchecked_into()
}

/// The next thing in a stream, or nothing at its end.
async fn next(reader: &ReadableStreamDefaultReader) -> Result<Option<JsValue>, JsValue> {
    let next = JsFuture::from(reader.read()).await?;
    let is_done = get(&next, "done")?.is_truthy();
    let value = get(&next, "value")?;
    Ok((!is_done).then_some(value))
}

/// Writes something, and counts it as waiting until it is on its way.
fn write(sink: &WritableStreamDefaultWriter, bytes: &[u8], waiting: &Rc<Cell<usize>>, size: usize) {
    let waiting = Rc::clone(waiting);
    waiting.update(|it| it + size);
    let written = JsFuture::from(sink.write_with_chunk(&Uint8Array::from(bytes)));
    spawn_local(async move {
        // What fails here ends the connection, and whoever reads from it notices.
        let _ = written.await;
        waiting.update(|it| it.saturating_sub(size));
    });
}

/// A connection through the server.
#[derive(Default)]
struct Relayed(RefCell<Option<WebSocket>>);

impl Relayed {
    async fn connect(
        &self,
        address: &str,
        ticket: String,
        patience: Duration,
        steps: &mpsc::Sender<Step>,
    ) -> Result<(), Problem> {
        let socket = WebSocket::new(address)?;
        socket.set_binary_type(BinaryType::Arraybuffer);
        self.0.replace(Some(socket.clone()));
        let (_listeners, mut messages) = listen(&socket, ticket);

        // A ticket that is not good gets no answer.
        let mut message = timeout(patience, messages.recv()).await?;
        tell(steps, Step::Connected).await?;
        while let Some(bytes) = message.flatten() {
            let step = read_relayed(&bytes).ok_or(Problem::Closed)?;
            tell(steps, step).await?;
            message = messages.recv().await;
        }
        Err(Problem::Closed)
    }

    fn waiting(&self) -> usize {
        let socket = self.0.borrow();
        let waiting = socket.as_ref().map_or(0, WebSocket::buffered_amount);
        usize::try_from(waiting).unwrap_or(usize::MAX)
    }

    fn send(&self, message: &[u8], way: Way) -> bool {
        if way == Way::Fast && self.waiting() > MOST_RELAY_WAITING {
            return true;
        }
        if let Some(socket) = &*self.0.borrow() {
            // An error says that it is not open, which is noticed anyway.
            let _ = socket.send_with_u8_array(&relayed(message, way));
        }
        self.waiting() <= MOST_WAITING
    }

    fn close(&self) {
        if let Some(socket) = self.0.take() {
            socket.set_onopen(None);
            socket.set_onmessage(None);
            socket.set_onclose(None);
            let _ = socket.close();
        }
    }
}

/// They have to live as long as the socket.
struct Listeners {
    _open: Closure<dyn FnMut()>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(CloseEvent)>,
}

/// Shows the ticket as soon as there is a socket, and hears what comes: messages, and nothing
/// when it is over. The server sends as much as the game does, so nothing holds it back.
fn listen(socket: &WebSocket, ticket: String) -> (Listeners, UnboundedReceiver<Option<Vec<u8>>>) {
    let (tell, messages) = unbounded_channel();
    let own = socket.clone();
    let open = Closure::<dyn FnMut()>::new(move || {
        let _ = own.send_with_str(&ticket);
    });
    let heard = tell.clone();
    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        if let Ok(bytes) = event.data().dyn_into::<ArrayBuffer>() {
            // Nobody listens any more once the connection is dropped.
            let _ = heard.send(Some(Uint8Array::new(&bytes).to_vec()));
        }
    });
    let close = Closure::<dyn FnMut(CloseEvent)>::new(move |_: CloseEvent| {
        let _ = tell.send(None);
    });
    socket.set_onopen(Some(open.as_ref().unchecked_ref()));
    socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
    socket.set_onclose(Some(close.as_ref().unchecked_ref()));
    let listeners = Listeners {
        _open: open,
        _message: message,
        _close: close,
    };
    (listeners, messages)
}

async fn tell(steps: &mpsc::Sender<Step>, step: Step) -> Result<(), Problem> {
    steps.send(step).await.map_err(|_| Problem::Closed)
}
