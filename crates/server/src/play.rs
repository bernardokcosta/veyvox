//! Runs `veyvox-play`, which carries what players of real-time games send each other,
//! and lets in those whose network has no UDP.

use std::net::Ipv4Addr;

use axum::{
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    response::Response,
};
use bytes::{BufMut as _, BytesMut};
use futures_util::{
    SinkExt as _, StreamExt as _,
    stream::{SplitSink, SplitStream},
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{
        TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::mpsc,
};
use veyvox_link::process::{self, News, keep_running};
use veyvox_protocol::{
    ErrorCode,
    play::{FromPlay, ToPlay},
};
use veyvox_services::{App, play::Program};

use crate::{Server, http::answer::Failed};

/// What the program is called, next to this one.
pub(crate) const NAME: &str = "veyvox-play";
/// The settings that are for it.
pub(crate) const VARIABLES: [&str; 3] = ["GAME_PORT", "GAME_STUN_PORT", "GAME_LISTEN"];

/// What it said and is not handed on yet.
const NEWS: usize = 256;
/// The largest message of a game and what goes in front of it, see `veyvox-play`.
const MAX_FRAME: usize = 16 * 1024 + 3;

/// Starts it, and again whenever it ends. Without it games in turns still work.
pub fn start(app: &App, program: Option<process::Program>) {
    let Some(program) = program else {
        tracing::warn!("{NAME} is not here, so there are no real-time games");
        return;
    };

    let app = app.clone();
    let (news, mut heard) = mpsc::channel::<News<ToPlay, FromPlay>>(NEWS);
    tokio::spawn(keep_running(program, news, |news| news));
    tokio::spawn(async move {
        let mut link = None;
        while let Some(news) = heard.recv().await {
            match news {
                News::Started(orders) => link = Some(orders),
                // Only now its ports are open.
                News::Said(FromPlay::Started {
                    port,
                    relay_port,
                    stun_port,
                    certificate,
                }) => {
                    if let Some(orders) = link.take() {
                        app.play_started(Program {
                            orders,
                            port,
                            relay_port,
                            stun_port,
                            certificate,
                        });
                    }
                }
                News::Said(message) => app.heard_from_play(message),
                News::Ended => app.play_stopped(),
            }
        }
    });
}

/// `GET /api/play`, a WebSocket for players whose network lets no UDP through. What
/// they send goes to the program as it is, beginning with their ticket.
pub(crate) async fn relay(
    State(server): State<Server>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, Failed> {
    let Some(port) = server.app.play_relay_port() else {
        return Err(ErrorCode::GameChannelUnavailable.into());
    };

    Ok(upgrade
        .max_message_size(MAX_FRAME)
        .on_upgrade(move |socket| async move {
            if let Err(error) = hand_on(socket, port).await {
                tracing::debug!(%error, "a relayed player is gone");
            }
        }))
}

/// Both directions, until either side ends.
async fn hand_on(socket: WebSocket, port: u16) -> std::io::Result<()> {
    let program = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    program.set_nodelay(true)?;
    let (from_program, to_program) = program.into_split();
    let (to_player, from_player) = socket.split();

    tokio::select! {
        ended = towards_program(from_player, to_program) => ended,
        ended = towards_player(from_program, to_player) => ended,
    }
}

async fn towards_program(
    mut player: SplitStream<WebSocket>,
    mut program: OwnedWriteHalf,
) -> std::io::Result<()> {
    while let Some(Ok(message)) = player.next().await {
        let payload = match message {
            Message::Binary(payload) => payload,
            Message::Text(text) => text.into(),
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => break,
        };

        let mut frame = BytesMut::with_capacity(4 + payload.len());
        frame.put_u32_le(u32::try_from(payload.len()).map_err(std::io::Error::other)?);
        frame.put_slice(&payload);
        program.write_all(&frame).await?;
    }
    Ok(())
}

async fn towards_player(
    program: OwnedReadHalf,
    mut player: SplitSink<WebSocket, Message>,
) -> std::io::Result<()> {
    let mut program = BufReader::new(program);
    loop {
        let length =
            usize::try_from(program.read_u32_le().await?).map_err(std::io::Error::other)?;
        if length > MAX_FRAME {
            return Err(std::io::Error::other(format!("a frame of {length} bytes")));
        }

        let mut frame = BytesMut::zeroed(length);
        program.read_exact(&mut frame).await?;
        player
            .send(Message::Binary(frame.freeze()))
            .await
            .map_err(std::io::Error::other)?;
    }
}
