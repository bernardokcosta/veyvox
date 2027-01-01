//! The connections of the present call, and who works on them.
//!
//! What is sent and what is received go over two connections that know nothing of each
//! other. Each has a task that does one thing after the other.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use libwebrtc::peer_connection::{PeerConnection, PeerConnectionState};
use parking_lot::Mutex;
use serde_json::Value;
use tokio::{
    runtime::Handle,
    sync::{mpsc, oneshot},
    task::JoinSet,
    time::{MissedTickBehavior, interval},
};
use veyvox_call::{
    engine::{ConnectionState, Counters, Keep, Layer, Link, LinkNews, LinkOrder, Outgoing, Report},
    negotiation::{self, Capabilities, IceParameters, Receiving, Sending, TransportOptions},
};
use veyvox_protocol::media::{Direction, MediaRequest, Source};

use crate::{
    Audience, Feeds, Remote, Rtc, RtcError,
    receiving::{Offered, ReceiveSide},
    sending::SendSide,
    stats,
};

/// More than a call ever has to do at once. Who does not keep up with this is stuck.
const ORDERS: usize = 1024;
/// How often the connections are measured.
const COUNT_EVERY: Duration = Duration::from_secs(1);

/// Hears what happens to the connections.
pub trait Teller: Send + Sync {
    /// Something happened. Must not wait.
    fn tell(&self, link: Link, news: LinkNews);
    /// How they do, about once a second.
    fn count(&self, link: Link, counters: Counters);
    /// Everything about them, as often, while that is wanted.
    fn report(&self, link: Link, report: Report);
}

/// The way to the server: questions and what is said to the rules of the call.
#[derive(Clone)]
pub(crate) struct Server(Arc<Asking>);

struct Asking {
    link: Link,
    teller: Arc<dyn Teller>,
    next: AtomicU32,
    waiting: Mutex<HashMap<u32, oneshot::Sender<Option<Value>>>>,
}

impl Server {
    fn new(link: Link, teller: Arc<dyn Teller>) -> Self {
        Self(Arc::new(Asking {
            link,
            teller,
            next: AtomicU32::new(0),
            waiting: Mutex::default(),
        }))
    }

    pub(crate) fn tell(&self, news: LinkNews) {
        self.0.teller.tell(self.0.link, news);
    }

    /// The answer, or `None` if there is none or it is no.
    pub(crate) async fn ask(&self, request: MediaRequest) -> Option<Value> {
        let ticket = self.0.next.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        self.0.waiting.lock().insert(ticket, answer);
        self.tell(LinkNews::Ask { ticket, request });
        answered.await.ok().flatten()
    }

    fn answer(&self, ticket: u32, data: Option<Value>) {
        if let Some(waiting) = self.0.waiting.lock().remove(&ticket) {
            // Who asked may have given up.
            let _ = waiting.send(data);
        }
    }

    /// Tells the certificate that is in an SDP of this end.
    pub(crate) async fn connect(&self, direction: Direction, own: &str) -> Result<(), RtcError> {
        let parameters = negotiation::dtls_parameters(own)
            .ok_or(negotiation::NegotiationError::Unreadable("certificate"))?;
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
    /// Ends them when it is dropped.
    _tasks: JoinSet<()>,
}

/// The connections of the present call.
pub struct Links {
    rtc: Rtc,
    feeds: Feeds,
    audience: Arc<dyn Audience>,
    teller: Arc<dyn Teller>,
    runtime: Handle,
    is_inspected: Arc<AtomicBool>,
    running: Mutex<Option<Running>>,
}

impl Links {
    /// There is none yet. Has to be called where tokio runs. The [`Teller`] hears a report
    /// for as long as `is_inspected`.
    #[must_use]
    pub fn new(
        rtc: Rtc,
        feeds: Feeds,
        audience: Arc<dyn Audience>,
        teller: Arc<dyn Teller>,
        is_inspected: Arc<AtomicBool>,
    ) -> Self {
        Self {
            rtc,
            feeds,
            audience,
            teller,
            runtime: Handle::current(),
            is_inspected,
            running: Mutex::new(None),
        }
    }

    /// Carries out an order. Those for connections that ended already are left out.
    pub fn order(&self, link: Link, order: LinkOrder) {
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
            let old = self.running.lock().replace(running);
            drop(old);
            return;
        }

        let mut running = self.running.lock();
        let Some(present) = running.as_ref().filter(|running| running.link == link) else {
            return;
        };
        if matches!(order, LinkOrder::Close) {
            let old = running.take();
            drop(running);
            drop(old);
            return;
        }
        if !present.order(order) {
            tracing::error!("the connections of the call do not keep up");
            present.server.tell(LinkNews::State {
                direction: Direction::Send,
                state: ConnectionState::Failed,
            });
        }
    }

    fn open(&self, link: Link, ends: Ends) -> Running {
        let server = Server::new(link, Arc::clone(&self.teller));
        let (send, send_orders) = mpsc::channel(ORDERS);
        let (receive, receive_orders) = mpsc::channel(ORDERS);

        let opening = Opening {
            rtc: self.rtc.clone(),
            feeds: self.feeds.clone(),
            audience: Arc::clone(&self.audience),
            server: server.clone(),
            is_inspected: Arc::clone(&self.is_inspected),
        };
        let mut tasks = JoinSet::new();
        tasks.spawn_on(
            opening.run(ends, send_orders, receive_orders),
            &self.runtime,
        );
        Running {
            link,
            server,
            send,
            receive,
            _tasks: tasks,
        }
    }
}

impl Running {
    /// Whether there was room for it.
    fn order(&self, order: LinkOrder) -> bool {
        let send = |order| self.send.try_send(order).is_ok();
        let receive = |order| self.receive.try_send(order).is_ok();
        match order {
            LinkOrder::Open { .. } | LinkOrder::Close => true,
            LinkOrder::Answer { ticket, data } => {
                self.server.answer(ticket, Some(data));
                true
            }
            LinkOrder::NoAnswer { ticket } => {
                self.server.answer(ticket, None);
                true
            }
            LinkOrder::Restart {
                direction: Direction::Send,
                ice_parameters,
            } => send(SendOrder::Restart(ice_parameters)),
            LinkOrder::Restart {
                direction: Direction::Receive,
                ice_parameters,
            } => receive(ReceiveOrder::Restart(ice_parameters)),
            LinkOrder::Send {
                source,
                turn,
                outgoing,
            } => send(SendOrder::Send(source, turn, outgoing)),
            LinkOrder::Tune {
                source,
                layers,
                largest,
                keep,
            } => send(SendOrder::Tune(source, layers, largest, keep)),
            LinkOrder::Stop { source } => send(SendOrder::Stop(source)),
            LinkOrder::Receive {
                track,
                user_id,
                source,
                id,
                rtp_parameters,
            } => receive(ReceiveOrder::Receive(Offered {
                track,
                remote: Remote { user_id, source },
                id,
                parameters: rtp_parameters,
            })),
            LinkOrder::Forget { track } => receive(ReceiveOrder::Forget(track)),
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
    rtc: Rtc,
    feeds: Feeds,
    audience: Arc<dyn Audience>,
    server: Server,
    is_inspected: Arc<AtomicBool>,
}

/// Closes a connection when nobody works on it any more, also if that ends early.
struct Closing(PeerConnection);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.close();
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
        let is_inspected = Arc::clone(&self.is_inspected);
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

    async fn prepare(self, ends: Ends) -> Result<(SendSide, ReceiveSide, [Closing; 2]), RtcError> {
        let theirs: Capabilities = serde_json::from_value(ends.capabilities)?;
        let send_options: TransportOptions = serde_json::from_value(ends.send)?;
        let receive_options: TransportOptions = serde_json::from_value(ends.receive)?;
        let own = self.rtc.abilities().await?;
        let receivable = negotiation::receivable(&own.plays, &theirs);
        let sends = negotiation::sendable(&own.sends, &theirs);

        let send = self.connect(Direction::Send)?;
        let receive = self.connect(Direction::Receive)?;
        self.server.tell(LinkNews::Opened {
            capabilities: serde_json::to_value(receivable)?,
            sends,
        });

        Ok((
            SendSide::new(
                send.0.clone(),
                Sending::new(send_options, theirs),
                self.feeds,
                self.server.clone(),
            ),
            ReceiveSide::new(
                receive.0.clone(),
                Receiving::new(receive_options),
                self.audience,
                self.server,
            ),
            [send, receive],
        ))
    }

    fn connect(&self, direction: Direction) -> Result<Closing, RtcError> {
        let connection = self.rtc.connect()?;
        let server = self.server.clone();
        connection.on_connection_state_change(Some(Box::new(move |state| {
            server.tell(LinkNews::State {
                direction,
                state: state_of(state),
            });
        })));
        Ok(Closing(connection))
    }
}

const fn state_of(state: PeerConnectionState) -> ConnectionState {
    match state {
        PeerConnectionState::New => ConnectionState::New,
        PeerConnectionState::Connecting => ConnectionState::Connecting,
        PeerConnectionState::Connected => ConnectionState::Connected,
        PeerConnectionState::Disconnected => ConnectionState::Disconnected,
        PeerConnectionState::Failed => ConnectionState::Failed,
        PeerConnectionState::Closed => ConnectionState::Closed,
    }
}

async fn run_send(
    mut side: SendSide,
    mut orders: mpsc::Receiver<SendOrder>,
    names: Arc<Mutex<HashMap<String, Source>>>,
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
            SendOrder::Tune(source, layers, largest, keep) => {
                side.tune(source, &layers, largest, keep);
            }
            SendOrder::Stop(source) => side.stop(source).await,
        }
        *names.lock() = side.names();
    }
}

async fn run_receive(
    mut side: ReceiveSide,
    mut orders: mpsc::Receiver<ReceiveOrder>,
    names: Arc<Mutex<HashMap<String, Remote>>>,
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
            *names.lock() = side.names();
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
    sent: Arc<Mutex<HashMap<String, Source>>>,
    received: Arc<Mutex<HashMap<String, Remote>>>,
}

/// Measures the connections, and closes them when it ends.
struct Measuring {
    server: Server,
    /// For sending and for receiving.
    connections: [Closing; 2],
    names: Names,
    is_inspected: Arc<AtomicBool>,
}

impl Measuring {
    async fn run(self) {
        let [sender, receiver] = &self.connections;
        let mut tick = interval(COUNT_EVERY);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let given = sender.0.get_stats().await.unwrap_or_default();
            let taken = receiver.0.get_stats().await.unwrap_or_default();
            let names = self.names.sent.lock().clone();

            let mut counters = Counters::default();
            stats::sent(&mut counters, &given, &names);
            stats::received(&mut counters, &taken);
            let Asking { link, teller, .. } = &*self.server.0;
            teller.count(*link, counters);

            if self.is_inspected.load(Ordering::Relaxed) {
                let mut report = stats::report_sent(&given, &names);
                let names = self.names.received.lock().clone();
                stats::add_received(&mut report, &taken, &names);
                teller.report(*link, report);
            }
        }
    }
}
