//! The connections of the present call, and who works on them.
//!
//! What is sent and what is received go over two connections that know nothing of each
//! other. Each has a task that does one thing after the other.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fmt,
    rc::Rc,
    time::Duration,
};

use futures_util::future::{AbortHandle, abortable};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use veyvox_call::{
    engine::{
        ConnectionState, Counters, EngineNews, Keep, Layer, Link, LinkNews, LinkOrder, Outgoing,
    },
    negotiation::{
        self, Abilities, Capabilities, IceParameters, NegotiationError, Receiving, Sending,
        TransportOptions,
    },
};
use veyvox_client::time::{sleep, timeout};
use veyvox_protocol::media::{Direction, MediaRequest, Source};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Event, RtcPeerConnection, RtcPeerConnectionState, RtcRtpTransceiverDirection,
    RtcRtpTransceiverInit, RtcSdpType, RtcSessionDescriptionInit,
    js_sys::{JSON, Object, Reflect},
};

use super::{
    capture::Feeds,
    gallery::Gallery,
    news::News,
    receiving::{Offered, ReceiveSide},
    sending::SendSide,
    sound::Sound,
};
use crate::{
    browser::{Listener, done},
    stats::{self, Remote, Stats},
};

/// More than a call ever has to do at once. Who does not keep up with this is stuck.
const ORDERS: usize = 1024;
/// How often the connections are measured.
const COUNT_EVERY: Duration = Duration::from_secs(1);
/// Longer than any computer was seen to need to find out what its graphics card encodes. A
/// call must not wait for a browser that never answers.
const LOOK_AT_CARD: Duration = Duration::from_secs(5);

/// Why something of a connection does not work.
#[derive(Debug)]
pub(super) enum RtcError {
    /// The browser says no.
    Refused(String),
    /// Both ends have nothing in common.
    Negotiation(NegotiationError),
    /// The server did not say what it was asked for.
    NotTaken(&'static str),
    /// The rules of the call sent something else than they should.
    Unreadable(serde_json::Error),
}

impl fmt::Display for RtcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(error) => write!(f, "WebRTC: {error}"),
            Self::Negotiation(error) => error.fmt(f),
            Self::NotTaken(what) => write!(f, "the server did not take {what}"),
            Self::Unreadable(error) => write!(f, "not readable: {error}"),
        }
    }
}

impl From<JsValue> for RtcError {
    fn from(error: JsValue) -> Self {
        Self::Refused(format!("{error:?}"))
    }
}

impl From<NegotiationError> for RtcError {
    fn from(error: NegotiationError) -> Self {
        Self::Negotiation(error)
    }
}

impl From<serde_json::Error> for RtcError {
    fn from(error: serde_json::Error) -> Self {
        Self::Unreadable(error)
    }
}

/// The way to the server: questions and what is said to the rules of the call.
#[derive(Clone)]
pub(super) struct Server(Rc<Asking>);

struct Asking {
    link: Link,
    news: Rc<News>,
    next: Cell<u32>,
    waiting: RefCell<HashMap<u32, oneshot::Sender<Option<Value>>>>,
}

impl Server {
    fn new(link: Link, news: Rc<News>) -> Self {
        Self(Rc::new(Asking {
            link,
            news,
            next: Cell::new(0),
            waiting: RefCell::default(),
        }))
    }

    pub(super) fn tell(&self, news: LinkNews) {
        self.0.news.tell(EngineNews::Link(self.0.link, news));
    }

    /// The answer, or `None` if there is none or it is no.
    pub(super) async fn ask(&self, request: MediaRequest) -> Option<Value> {
        let ticket = self.0.next.get();
        self.0.next.set(ticket.wrapping_add(1));
        let (answer, answered) = oneshot::channel();
        self.0.waiting.borrow_mut().insert(ticket, answer);
        self.tell(LinkNews::Ask { ticket, request });
        answered.await.ok().flatten()
    }

    fn answer(&self, ticket: u32, data: Option<Value>) {
        let waiting = self.0.waiting.borrow_mut().remove(&ticket);
        if let Some(waiting) = waiting {
            // Who asked may have given up.
            let _ = waiting.send(data);
        }
    }

    /// Tells the certificate that is in an SDP of this end.
    pub(super) async fn connect(&self, direction: Direction, own: &str) -> Result<(), RtcError> {
        let parameters =
            negotiation::dtls_parameters(own).ok_or(NegotiationError::Unreadable("certificate"))?;
        let request = MediaRequest::Connect {
            direction,
            dtls_parameters: serde_json::to_value(parameters)?,
        };
        self.ask(request)
            .await
            .map(|_| ())
            .ok_or(RtcError::NotTaken("the certificate"))
    }
}

/// Something to do on the connection for sending.
enum SendOrder {
    Restart(Value),
    Send(Source, u32, Outgoing),
    /// There is another track of this.
    Follow(Source),
    Tune(Source, Vec<Layer>, Option<u8>, Keep),
    Stop(Source),
}

/// Something to do on the connection for receiving.
enum ReceiveOrder {
    Restart(Value),
    Receive(Offered),
    Forget(String),
}

/// The connections of one start of the media.
struct Running {
    link: Link,
    server: Server,
    send: mpsc::Sender<SendOrder>,
    receive: mpsc::Sender<ReceiveOrder>,
    work: AbortHandle,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.work.abort();
    }
}

/// What the connections need of everything else.
#[derive(Clone)]
struct Parts {
    feeds: Rc<Feeds>,
    sound: Rc<Sound>,
    gallery: Rc<Gallery>,
    news: Rc<News>,
    is_inspected: Rc<Cell<bool>>,
}

/// The connections of the present call.
pub(super) struct Links {
    parts: Parts,
    running: Rc<RefCell<Option<Running>>>,
}

impl Links {
    pub(super) fn new(
        feeds: Rc<Feeds>,
        sound: Rc<Sound>,
        gallery: Rc<Gallery>,
        news: Rc<News>,
    ) -> Self {
        let running = Rc::new(RefCell::new(None::<Running>));
        let of_feeds = Rc::clone(&running);
        feeds.follow(move |source| {
            if let Some(running) = &*of_feeds.borrow() {
                running.send(SendOrder::Follow(source));
            }
        });
        Self {
            parts: Parts {
                feeds,
                sound,
                gallery,
                news,
                is_inspected: Rc::default(),
            },
            running,
        }
    }

    pub(super) fn inspect(&self, is_wanted: bool) {
        self.parts.is_inspected.set(is_wanted);
    }

    /// Carries out an order. Those for connections that ended already are left out.
    pub(super) fn order(&self, link: Link, order: LinkOrder) {
        if let LinkOrder::Open {
            capabilities,
            send,
            receive,
        } = order
        {
            let ends = Ends {
                capabilities,
                send,
                receive,
            };
            let running = self.open(link, ends);
            let old = self.running.borrow_mut().replace(running);
            drop(old);
            return;
        }

        let mut running = self.running.borrow_mut();
        let Some(present) = running.as_ref().filter(|running| running.link == link) else {
            return;
        };
        if matches!(order, LinkOrder::Close) {
            let old = running.take();
            drop(running);
            drop(old);
            return;
        }
        present.order(order);
    }

    fn open(&self, link: Link, ends: Ends) -> Running {
        let server = Server::new(link, Rc::clone(&self.parts.news));
        let (send, send_orders) = mpsc::channel(ORDERS);
        let (receive, receive_orders) = mpsc::channel(ORDERS);

        let opening = Opening {
            parts: self.parts.clone(),
            server: server.clone(),
        };
        let (work, handle) = abortable(opening.run(ends, send_orders, receive_orders));
        wasm_bindgen_futures::spawn_local(async move {
            // It ends when somebody ends it.
            let _ = work.await;
        });
        Running {
            link,
            server,
            send,
            receive,
            work: handle,
        }
    }
}

impl Running {
    fn send(&self, order: SendOrder) {
        if self.send.try_send(order).is_err() {
            self.is_stuck();
        }
    }

    fn receive(&self, order: ReceiveOrder) {
        if self.receive.try_send(order).is_err() {
            self.is_stuck();
        }
    }

    fn is_stuck(&self) {
        tracing::error!("the connections of the call do not keep up");
        self.server.tell(LinkNews::State {
            direction: Direction::Send,
            state: ConnectionState::Failed,
        });
    }

    fn order(&self, order: LinkOrder) {
        match order {
            LinkOrder::Open { .. } | LinkOrder::Close => {}
            LinkOrder::Answer { ticket, data } => self.server.answer(ticket, Some(data)),
            LinkOrder::NoAnswer { ticket } => self.server.answer(ticket, None),
            LinkOrder::Restart {
                direction: Direction::Send,
                ice_parameters,
            } => self.send(SendOrder::Restart(ice_parameters)),
            LinkOrder::Restart {
                direction: Direction::Receive,
                ice_parameters,
            } => self.receive(ReceiveOrder::Restart(ice_parameters)),
            LinkOrder::Send {
                source,
                turn,
                outgoing,
            } => self.send(SendOrder::Send(source, turn, outgoing)),
            LinkOrder::Tune {
                source,
                layers,
                largest,
                keep,
            } => self.send(SendOrder::Tune(source, layers, largest, keep)),
            LinkOrder::Stop { source } => self.send(SendOrder::Stop(source)),
            LinkOrder::Receive {
                track,
                user_id,
                source,
                id,
                rtp_parameters,
            } => self.receive(ReceiveOrder::Receive(Offered {
                track,
                remote: Remote { user_id, source },
                id,
                parameters: rtp_parameters,
            })),
            LinkOrder::Forget { track } => self.receive(ReceiveOrder::Forget(track)),
        }
    }
}

/// What the server says about its ends.
struct Ends {
    capabilities: Value,
    send: Value,
    receive: Value,
}

/// Everything that is needed to begin.
struct Opening {
    parts: Parts,
    server: Server,
}

/// A connection, which is closed when nobody works on it any more, also if that ends early.
struct Open {
    connection: RtcPeerConnection,
    _states: Listener<Event>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.connection.close();
    }
}

impl Opening {
    async fn run(
        self,
        ends: Ends,
        send_orders: mpsc::Receiver<SendOrder>,
        receive_orders: mpsc::Receiver<ReceiveOrder>,
    ) {
        let server = self.server.clone();
        let is_inspected = Rc::clone(&self.parts.is_inspected);
        let (send, receive, connections) = match self.prepare(ends).await {
            Ok(prepared) => prepared,
            Err(error) => {
                server.tell(LinkNews::NotOpened {
                    error: error.to_string(),
                });
                return;
            }
        };

        let names = Names::default();
        let measuring = Measuring {
            server,
            connections,
            names: names.clone(),
            is_inspected,
        };
        tokio::join!(
            run_send(send, send_orders, names.sent),
            run_receive(receive, receive_orders, names.received),
            measuring.run(),
        );
    }

    async fn prepare(self, ends: Ends) -> Result<(SendSide, ReceiveSide, [Open; 2]), RtcError> {
        let theirs: Capabilities = serde_json::from_value(ends.capabilities)?;
        let send_options: TransportOptions = serde_json::from_value(ends.send)?;
        let receive_options: TransportOptions = serde_json::from_value(ends.receive)?;
        look_at_card().await;
        let own = abilities().await?;
        let receivable = negotiation::receivable(&own.plays, &theirs);
        let sends = negotiation::sendable(&own.sends, &theirs);

        let send = self.connect(Direction::Send)?;
        let receive = self.connect(Direction::Receive)?;
        self.server.tell(LinkNews::Opened {
            capabilities: serde_json::to_value(receivable)?,
            sends,
        });

        let Parts {
            feeds,
            sound,
            gallery,
            ..
        } = self.parts;
        Ok((
            SendSide::new(
                send.connection.clone(),
                Sending::new(send_options, theirs),
                feeds,
                self.server.clone(),
            ),
            ReceiveSide::new(
                receive.connection.clone(),
                Receiving::new(receive_options),
                sound,
                gallery,
                self.server,
            ),
            [send, receive],
        ))
    }

    fn connect(&self, direction: Direction) -> Result<Open, RtcError> {
        let connection = connect()?;
        let (server, of_listener) = (self.server.clone(), connection.clone());
        let states = Listener::new(&connection, "connectionstatechange", move |_: Event| {
            server.tell(LinkNews::State {
                direction,
                state: state_of(of_listener.connection_state()),
            });
        })?;
        Ok(Open {
            connection,
            _states: states,
        })
    }
}

fn connect() -> Result<RtcPeerConnection, JsValue> {
    let wish = web_sys::RtcConfiguration::new();
    wish.set_bundle_policy(web_sys::RtcBundlePolicy::MaxBundle);
    RtcPeerConnection::new_with_configuration(&wish)
}

/// What this browser can play and send. It is the same as long as the page is open.
async fn abilities() -> Result<Abilities, RtcError> {
    thread_local! {
        static OWN: RefCell<Option<Abilities>> = const { RefCell::new(None) };
    }
    if let Some(own) = OWN.with_borrow(Clone::clone) {
        return Ok(own);
    }

    let connection = connect()?;
    for (kind, direction) in [
        ("audio", RtcRtpTransceiverDirection::Recvonly),
        ("video", RtcRtpTransceiverDirection::Recvonly),
        ("video", RtcRtpTransceiverDirection::Sendonly),
    ] {
        let wish = RtcRtpTransceiverInit::new();
        wish.set_direction(direction);
        connection.add_transceiver_with_str_and_init(kind, &wish);
    }
    let offer = done(connection.create_offer()).await;
    connection.close();
    let own = Abilities::of(&text_of(&offer?)?);
    OWN.set(Some(own.clone()));
    Ok(own)
}

/// Lets the browser find out what the graphics card can encode, once for each page.
///
/// Chromium does that when a page makes its first connection, and the page stands still
/// meanwhile: 1.4 to 2.3 seconds on a computer with Windows. Asked like this it looks without
/// stopping the page, and the first connection then takes 2 ms.
async fn look_at_card() {
    thread_local! {
        static DID: Cell<bool> = const { Cell::new(false) };
    }
    if DID.replace(true) {
        return;
    }
    // Which one is asked about does not matter, only that it looks.
    let question = object(&serde_json::json!({
        "type": "webrtc",
        "video": {
            "contentType": "video/H264",
            "width": 1280,
            "height": 720,
            "bitrate": 2_000_000,
            "framerate": 30,
        },
    }));
    let Some(window) = web_sys::window() else {
        return;
    };
    // Only a hint: browsers without it, or that refuse the question, connect without it.
    let asked = Reflect::get(&window.navigator(), &"mediaCapabilities".into())
        .and_then(|about| {
            let ask = Reflect::get(&about, &"encodingInfo".into())?;
            let ask: web_sys::js_sys::Function = ask.dyn_into()?;
            ask.call1(&about, &question)
        })
        .and_then(wasm_bindgen::JsCast::dyn_into);
    if let Ok(asked) = asked {
        let _ = timeout(LOOK_AT_CARD, done(asked)).await;
    }
}

const fn state_of(state: RtcPeerConnectionState) -> ConnectionState {
    match state {
        RtcPeerConnectionState::Connecting => ConnectionState::Connecting,
        RtcPeerConnectionState::Connected => ConnectionState::Connected,
        RtcPeerConnectionState::Disconnected => ConnectionState::Disconnected,
        RtcPeerConnectionState::Failed => ConnectionState::Failed,
        RtcPeerConnectionState::Closed => ConnectionState::Closed,
        _ => ConnectionState::New,
    }
}

/// An object of the browser with these fields.
pub(super) fn object(fields: &Value) -> JsValue {
    // It was written a moment ago, so it can be read.
    JSON::parse(&fields.to_string()).unwrap_or_default()
}

/// What an offer or an answer says.
pub(super) fn text_of(description: &JsValue) -> Result<String, JsValue> {
    let text = Reflect::get(description, &"sdp".into())?;
    text.as_string().ok_or(text)
}

pub(super) fn description(kind: RtcSdpType, text: &str) -> RtcSessionDescriptionInit {
    let description = RtcSessionDescriptionInit::new(kind);
    description.set_sdp(text);
    description
}

async fn run_send(
    mut side: SendSide,
    mut orders: mpsc::Receiver<SendOrder>,
    names: Rc<RefCell<HashMap<String, Source>>>,
) {
    let server = side.server();
    while let Some(order) = orders.recv().await {
        match order {
            SendOrder::Restart(ice) => {
                let done = match parse_ice(ice) {
                    Ok(ice) => side.restart(ice).await,
                    Err(error) => Err(error),
                };
                restarted(&server, Direction::Send, &done);
            }
            SendOrder::Send(source, turn, outgoing) => side.send(source, turn, &outgoing).await,
            SendOrder::Follow(source) => side.follow(source).await,
            SendOrder::Tune(source, layers, largest, keep) => {
                side.tune(source, &layers, largest, keep).await;
            }
            SendOrder::Stop(source) => side.stop(source).await,
        }
        *names.borrow_mut() = side.names();
    }
}

async fn run_receive(
    mut side: ReceiveSide,
    mut orders: mpsc::Receiver<ReceiveOrder>,
    names: Rc<RefCell<HashMap<String, Remote>>>,
) {
    let server = side.server();
    while let Some(first) = orders.recv().await {
        let mut order = Some(first);
        let (mut offered, mut forgotten) = (Vec::new(), Vec::new());
        // Everything that waits is agreed on at once.
        while let Some(present) = order.take() {
            match present {
                ReceiveOrder::Receive(one) => offered.push(one),
                ReceiveOrder::Forget(track) => {
                    let count = offered.len();
                    offered.retain(|one: &Offered| one.track != track);
                    if offered.len() == count {
                        forgotten.push(track);
                    }
                }
                ReceiveOrder::Restart(ice) => {
                    let done = match parse_ice(ice) {
                        Ok(ice) => side.restart(ice).await,
                        Err(error) => Err(error),
                    };
                    restarted(&server, Direction::Receive, &done);
                }
            }
            order = orders.try_recv().ok();
        }

        if !(offered.is_empty() && forgotten.is_empty()) {
            side.change(offered, &forgotten).await;
            *names.borrow_mut() = side.names();
        }
    }
}

fn parse_ice(parameters: Value) -> Result<IceParameters, RtcError> {
    Ok(serde_json::from_value(parameters)?)
}

fn restarted(server: &Server, direction: Direction, done: &Result<(), RtcError>) {
    if let Err(error) = done {
        tracing::warn!(?direction, %error, "cannot look for a new way to the server");
    }
    server.tell(LinkNews::Restarted {
        direction,
        is_begun: done.is_ok(),
    });
}

/// What the streams of a connection are, by their mids. Statistics know nothing else.
#[derive(Clone, Default)]
struct Names {
    sent: Rc<RefCell<HashMap<String, Source>>>,
    received: Rc<RefCell<HashMap<String, Remote>>>,
}

/// Measures the connections, and closes them when it ends.
struct Measuring {
    server: Server,
    /// For sending and for receiving.
    connections: [Open; 2],
    names: Names,
    is_inspected: Rc<Cell<bool>>,
}

impl Measuring {
    async fn run(self) {
        let [sender, receiver] = &self.connections;
        loop {
            let given = read(&sender.connection).await.unwrap_or_default();
            let taken = read(&receiver.connection).await.unwrap_or_default();
            let names = self.names.sent.borrow().clone();

            let mut counters = Counters::default();
            stats::sent(&mut counters, &given, &names);
            stats::received(&mut counters, &taken);
            let Asking { link, news, .. } = &*self.server.0;
            news.mention(EngineNews::Counters(*link, counters));

            if self.is_inspected.get() {
                let mut report = stats::report_sent(&given, &names);
                stats::add_received(&mut report, &taken, &self.names.received.borrow());
                news.mention(EngineNews::Report(*link, report));
            }
            sleep(COUNT_EVERY).await;
        }
    }
}

/// Everything the browser counts of a connection.
async fn read(connection: &RtcPeerConnection) -> Option<Stats> {
    let report = done(connection.get_stats()).await.ok()?;
    let report = Object::from_entries(&report).ok()?;
    let report = String::from(JSON::stringify(&report).ok()?);
    serde_json::from_str(&report)
        .inspect_err(|error| tracing::debug!(%error, "statistics cannot be read"))
        .ok()
}
