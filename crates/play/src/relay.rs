//! For players whose network lets no UDP through: the server takes their WebSocket and
//! hands it on to here, over a TCP connection within this computer. A lost packet
//! holds up everything behind it, so this is the way out, not the way.
//!
//! The first frame is the ticket. In every other one the first byte is the way of the
//! message, 0 for fast and 1 for reliable, in both directions.

use std::{net::Ipv4Addr, sync::Arc, time::Instant};

use bytes::{BufMut as _, Bytes, BytesMut};
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

use crate::{
    connection::{self, Voice, read_frame, write_frame},
    pace::Pace,
    room::Fast,
    rooms::Rooms,
};

const FAST: u8 = 0;
const RELIABLE: u8 = 1;

/// Fast messages that wait. More would only be older.
const FAST_QUEUE: usize = 8;

/// Opens the port, a free one that only this computer reaches.
pub(crate) async fn open() -> std::io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await
}

/// Takes connections for as long as the program runs.
pub(crate) async fn keep(listener: TcpListener, rooms: Arc<Rooms>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let rooms = rooms.clone();
                tokio::spawn(async move { attend(stream, &rooms).await });
            }
            Err(error) => {
                tracing::warn!(%error, "a relayed player cannot come in");
                // Out of file handles, for instance. It does not pass by itself at once.
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
    }
}

async fn attend(stream: TcpStream, rooms: &Rooms) -> Option<()> {
    stream.set_nodelay(true).ok()?;
    let (source, sink) = stream.into_split();
    let mut source = BufReader::new(source);

    let ticket = read_frame(&mut source).await.ok()??;
    let (room, player) = rooms.redeem(std::str::from_utf8(&ticket).ok()?)?;

    let (fast, fast_waiting) = mpsc::channel(FAST_QUEUE);
    let (link, waiting) = connection::link(Fast::Stream(fast));
    let seat = room.enter(player, link.clone())?;
    let voice = Voice {
        room: &room,
        seat,
        link: &link,
    };

    tokio::select! {
        () = link.end.notified() => {}
        _ = hear(source, &voice) => {}
        () = voice.measure() => {}
        _ = write(sink, fast_waiting, waiting) => {}
    }
    room.lose(player, &link);
    Some(())
}

async fn hear(mut source: impl AsyncRead + Unpin, voice: &Voice<'_>) -> std::io::Result<()> {
    let mut fast = Pace::new(Instant::now());
    let mut reliable = Pace::new(Instant::now());
    while let Some(mut frame) = read_frame(&mut source).await? {
        if frame.is_empty() {
            return Ok(());
        }
        let message = frame.split_off(1);
        match frame.first() {
            Some(&FAST) => voice.say_fast(message, &mut fast),
            Some(&RELIABLE) => voice.say_reliable(message, &mut reliable).await?,
            _ => return Ok(()),
        }
    }
    Ok(())
}

async fn write(
    mut sink: impl AsyncWrite + Unpin,
    mut fast: mpsc::Receiver<Bytes>,
    mut reliable: mpsc::Receiver<Bytes>,
) -> std::io::Result<()> {
    loop {
        let (way, message) = tokio::select! {
            Some(message) = fast.recv() => (FAST, message),
            Some(message) = reliable.recv() => (RELIABLE, message),
            else => return Ok(()),
        };
        let mut frame = BytesMut::with_capacity(1 + message.len());
        frame.put_u8(way);
        frame.put_slice(&message);
        write_frame(&mut sink, &frame).await?;
    }
}
