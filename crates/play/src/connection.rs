//! What both kinds of connection do: read what a player says, no faster than they may
//! say it, and write what is for them.

use std::{io, sync::Arc, time::Instant};

use bytes::{BufMut as _, Bytes, BytesMut};
use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _},
    sync::{Notify, mpsc},
    time::sleep,
};

use crate::{
    pace::Pace,
    room::{Fast, Link, Room},
    wire::{MAX_FRAME, Message, Way},
};

/// Reliable messages that wait for a player. At a normal rate that is a few seconds.
const RELIABLE_QUEUE: usize = 256;

/// A way to a new player, and what comes out at their end.
pub(crate) fn link(fast: Fast) -> (Link, mpsc::Receiver<Bytes>) {
    let (reliable, waiting) = mpsc::channel(RELIABLE_QUEUE);
    let link = Link {
        fast,
        reliable,
        end: Arc::new(Notify::new()),
    };
    (link, waiting)
}

/// A player who is in a room.
pub(crate) struct Voice<'a> {
    pub room: &'a Room,
    pub seat: u8,
    pub link: &'a Link,
}

impl Voice<'_> {
    /// Says a fast message in the room. One too many is dropped.
    pub(crate) fn say_fast(&self, bytes: Bytes, pace: &mut Pace) {
        if pace.take(bytes.len(), Instant::now()).is_ok()
            && let Some(message) = Message::read(bytes, Way::Fast)
        {
            self.room.hear(self.seat, self.link, message, Way::Fast);
        }
    }

    /// Says a reliable message in the room. One too many waits, and with it everything
    /// behind it.
    pub(crate) async fn say_reliable(&self, bytes: Bytes, pace: &mut Pace) -> io::Result<()> {
        while let Err(wait) = pace.take(bytes.len(), Instant::now()) {
            sleep(wait).await;
        }

        let message = Message::read(bytes, Way::Reliable)
            .ok_or_else(|| io::Error::other("a message that makes no sense"))?;
        self.room.hear(self.seat, self.link, message, Way::Reliable);
        Ok(())
    }
}

/// Reads a frame, `None` once the stream has ended.
pub(crate) async fn read_frame(source: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<Bytes>> {
    let length = match source.read_u32_le().await {
        Ok(length) => usize::try_from(length).map_err(io::Error::other)?,
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    };
    if length > MAX_FRAME {
        return Err(io::Error::other(format!("a frame of {length} bytes")));
    }

    let mut frame = BytesMut::zeroed(length);
    source.read_exact(&mut frame).await?;
    Ok(Some(frame.freeze()))
}

/// Writes a frame in one piece.
pub(crate) async fn write_frame(
    sink: &mut (impl AsyncWrite + Unpin),
    frame: &[u8],
) -> io::Result<()> {
    let length = u32::try_from(frame.len()).map_err(io::Error::other)?;
    let mut bytes = BytesMut::with_capacity(4 + frame.len());
    bytes.put_u32_le(length);
    bytes.put_slice(frame);
    sink.write_all(&bytes).await
}
