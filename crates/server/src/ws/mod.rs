//! The WebSocket: a client says who it is, gets everything it needs in one `ready`,
//! and from then on what changes.

mod dispatch;
mod voice;

use std::{collections::HashSet, sync::Arc, time::Duration};

use axum::{
    extract::{
        State, WebSocketUpgrade,
        ws::{CloseFrame, Message, Utf8Bytes, WebSocket},
    },
    response::Response,
};
use bytes::Bytes;
use futures_util::{
    SinkExt as _, StreamExt as _,
    stream::{SplitSink, SplitStream},
};
use tokio::time::{Instant, interval, timeout};
use veyvox_protocol::{ClientEvent, ErrorBody, ErrorCode, Refused, ServerEvent};
use veyvox_services::{
    Failure,
    accounts::tokens::Actor,
    hub::{End, Next, Session, encode},
};

use crate::Server;

/// The largest message of a client.
const MAX_MESSAGE: usize = 256 * 1024;
const HELLO_TIME: Duration = Duration::from_secs(10);
const PING_INTERVAL: Duration = Duration::from_secs(30);
/// A client that takes this long to take a message is gone.
const SEND_TIME: Duration = Duration::from_secs(30);

/// Close codes. From 4000 on they are ours.
mod close {
    pub const NORMAL: u16 = 1000;
    pub const RESTART: u16 = 1012;
    pub const TOKEN_IN_USE: u16 = 4409;
}

/// The bot credentials that are connected. Each only once: two programs with the same
/// one would both answer everything.
#[derive(Default)]
pub(crate) struct BotConnections(parking_lot::Mutex<HashSet<String>>);

/// Holds a credential until the connection ends.
struct BotSeat<'a> {
    seats: &'a BotConnections,
    credential: String,
}

impl BotConnections {
    fn claim(&self, credential: String) -> Option<BotSeat<'_>> {
        // A seat gives its credential back when it is dropped, so none may be made for
        // a credential that somebody else holds.
        let is_free = self.0.lock().insert(credential.clone());
        is_free.then(|| BotSeat {
            seats: self,
            credential,
        })
    }
}

impl Drop for BotSeat<'_> {
    fn drop(&mut self) {
        self.seats.0.lock().remove(&self.credential);
    }
}

pub async fn connect(State(server): State<Server>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_MESSAGE)
        .on_upgrade(move |socket| async move {
            serve(&server, socket).await;
        })
}

async fn serve(server: &Server, mut socket: WebSocket) {
    let hello = match timeout(HELLO_TIME, read_hello(&mut socket)).await {
        Ok(Some(hello)) => hello,
        Ok(None) => return,
        Err(_) => return refuse(socket, ErrorCode::Unauthorized.into(), close::NORMAL).await,
    };

    let actor = match server.app.authenticate(hello.token()).await {
        Ok(actor) => actor,
        Err(failure) => return refuse(socket, failure, close::NORMAL).await,
    };
    let _seat = match actor.bot_credential.clone() {
        Some(credential) => match server.bots.claim(credential) {
            seat @ Some(_) => seat,
            None => {
                return refuse(socket, ErrorCode::BotTokenInUse.into(), close::TOKEN_IN_USE).await;
            }
        },
        None => None,
    };

    let Some((session, connection)) = begin(server, &actor, hello, &mut socket).await else {
        return;
    };
    converse(server, socket, &session, connection).await;
    server.app.connection_lost(session, connection);
}

/// The first thing a client says.
enum Hello {
    New {
        token: String,
        resumable: bool,
    },
    Again {
        token: String,
        session: String,
        seen: u64,
    },
}

impl Hello {
    fn token(&self) -> &str {
        match self {
            Self::New { token, .. } | Self::Again { token, .. } => token,
        }
    }
}

async fn read_hello(socket: &mut WebSocket) -> Option<Hello> {
    loop {
        let text = match socket.recv().await?.ok()? {
            Message::Text(text) => text,
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Binary(_) | Message::Close(_) => return None,
        };
        let hello = match serde_json::from_str(&text) {
            Ok(ClientEvent::Auth { token, resumable }) => Hello::New { token, resumable },
            Ok(ClientEvent::Resume {
                token,
                session,
                seen,
            }) => Hello::Again {
                token,
                session,
                seen,
            },
            Ok(_) | Err(_) => {
                let refusal = error_event(ErrorCode::Unauthorized.into());
                send_now(socket, &refusal).await;
                return None;
            }
        };
        return Some(hello);
    }
}

/// Resumes a session or starts one, and says so.
async fn begin(
    server: &Server,
    actor: &Actor,
    hello: Hello,
    socket: &mut WebSocket,
) -> Option<(Arc<Session>, u64)> {
    let app = &server.app;
    let (token, resumable) = match hello {
        Hello::New { token, resumable } => (token, resumable),
        Hello::Again {
            token,
            session,
            seen,
        } => {
            if let Some((session, connection)) = app.hub.resume(actor.user_id, &session, seen) {
                send_now(socket, &ServerEvent::Resumed).await;
                app.came_back(actor.user_id);
                return Some((session, connection));
            }
            (token, true)
        }
    };

    // The session collects events while `ready` is put together, so that nothing
    // falls in between. What is in both is applied twice, which changes nothing.
    let (session, connection) = app.hub.start(actor.user_id, resumable);
    let ready = async {
        // Signing out ends the sessions there are. A token that was taken back before
        // this one began has to be noticed here.
        app.authenticate(&token).await?;
        app.appear(actor.user_id).await?;
        app.ready(&session).await
    };
    match ready.await {
        Ok(ready) => {
            send_now(socket, &ServerEvent::Ready(Box::new(ready))).await;
            Some((session, connection))
        }
        Err(failure) => {
            send_now(socket, &error_event(failure)).await;
            app.connection_lost(session, connection);
            None
        }
    }
}

/// Carries events in both directions until one side ends it.
async fn converse(server: &Server, socket: WebSocket, session: &Arc<Session>, connection: u64) {
    let (sender, receiver) = socket.split();
    let (pings, wanted) = tokio::sync::watch::channel(());
    let heard = parking_lot::Mutex::new(Instant::now());

    tokio::select! {
        () = write_events(sender, session, connection, wanted, &heard) => {}
        () = read_events(server, receiver, session, &pings, &heard) => {}
    }
}

async fn write_events(
    mut sender: SplitSink<WebSocket, Message>,
    session: &Session,
    connection: u64,
    mut pongs: tokio::sync::watch::Receiver<()>,
    heard: &parking_lot::Mutex<Instant>,
) {
    let pong = encode(&ServerEvent::Pong).unwrap_or_default();
    let mut ticks = interval(PING_INTERVAL);
    ticks.tick().await;

    loop {
        let (first, last) = tokio::select! {
            next = session.next(connection) => match next {
                Next::Event(event) => (Some(text(event)), None),
                Next::Replaced => return,
                Next::Ended(end) => {
                    let code = if end == End::Restarting { close::RESTART } else { close::NORMAL };
                    return close(&mut sender, code, end).await;
                }
            },
            changed = pongs.changed() => match changed {
                Ok(()) => (None, Some(text(pong.clone()))),
                Err(_) => return,
            },
            _ = ticks.tick() => {
                if heard.lock().elapsed() > 2 * PING_INTERVAL {
                    return;
                }
                (None, Some(Message::Ping(Bytes::new())))
            }
        };

        // Whatever is ready goes out in one packet, and before a pong: that tells the
        // client that it has everything from before its ping.
        let sent = timeout(SEND_TIME, async {
            if let Some(message) = first {
                sender.feed(message).await?;
            }
            while let Some(event) = session.next_now(connection) {
                sender.feed(text(event)).await?;
            }
            if let Some(message) = last {
                sender.feed(message).await?;
            }
            sender.flush().await
        });
        if !matches!(sent.await, Ok(Ok(()))) {
            return;
        }
    }
}

async fn read_events(
    server: &Server,
    mut receiver: SplitStream<WebSocket>,
    session: &Arc<Session>,
    pings: &tokio::sync::watch::Sender<()>,
    heard: &parking_lot::Mutex<Instant>,
) {
    while let Some(Ok(message)) = receiver.next().await {
        *heard.lock() = Instant::now();
        let text = match message {
            Message::Text(text) => text,
            Message::Close(_) => return,
            Message::Binary(_) | Message::Ping(_) | Message::Pong(_) => continue,
        };

        match serde_json::from_str(&text) {
            Ok(ClientEvent::Ping { seen }) => {
                server.metrics.count_event(&text);
                if let Some(seen) = seen {
                    session.acknowledge(seen);
                }
                pings.send_replace(());
            }
            Ok(event) => {
                server.metrics.count_event(&text);
                let call = dispatch::call_of(&event);
                if let Err(failure) = dispatch::handle(server, session, event).await {
                    let error = Refused {
                        dm_channel_id: call,
                        ..ErrorBody::from(failure).into()
                    };
                    session.send(&ServerEvent::Error { error });
                }
            }
            Err(error) => {
                tracing::debug!(%error, "an event of a client cannot be read");
                session.send(&error_event(ErrorCode::ValidationFailed.into()));
            }
        }
    }
}

fn error_event(failure: Failure) -> ServerEvent {
    ServerEvent::Error {
        error: ErrorBody::from(failure).into(),
    }
}

/// Our own JSON, which is always UTF-8.
fn text(event: Bytes) -> Message {
    Utf8Bytes::try_from(event).map_or_else(|_| Message::Text(Utf8Bytes::default()), Message::Text)
}

async fn send_now(socket: &mut WebSocket, event: &ServerEvent) {
    if let Some(event) = encode(event) {
        // If it does not arrive, the next read says that the client is gone.
        drop(timeout(SEND_TIME, socket.send(text(event))).await);
    }
}

async fn refuse(mut socket: WebSocket, failure: Failure, code: u16) {
    send_now(&mut socket, &error_event(failure)).await;
    let frame = CloseFrame {
        code,
        reason: Utf8Bytes::default(),
    };
    drop(socket.send(Message::Close(Some(frame))).await);
}

async fn close(sender: &mut SplitSink<WebSocket, Message>, code: u16, end: End) {
    let reason = match end {
        End::TooSlow => "too slow",
        End::SignedOut => "signed out",
        End::Abandoned => "abandoned",
        End::Restarting => "restarting",
    };
    let frame = CloseFrame {
        code,
        reason: Utf8Bytes::from_static(reason),
    };
    drop(timeout(SEND_TIME, sender.send(Message::Close(Some(frame)))).await);
}
