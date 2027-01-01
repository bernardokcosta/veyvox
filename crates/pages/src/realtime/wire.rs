//! What goes between a client and `veyvox-play`, see `crates/play/src/wire.rs`.
//!
//! A message is one byte that says what it is, one byte that says to or from whom, and what
//! the game wants. Fast ones go as datagrams, which may get lost; reliable ones on a stream,
//! with their length in four bytes before them, lowest first.

use serde::{Deserialize, Serialize, Serializer};

/// What a fast message may carry. That much fits every network.
pub const MAX_FAST: usize = 1100;
/// What a reliable message may carry.
pub const MAX_RELIABLE: usize = 16 * 1024;

/// The seat of everybody else.
pub(super) const EVERYBODY: u8 = 255;
/// The seat of the rules on the server.
pub(super) const GAME: u8 = 254;

const PING: u8 = 0;
const BYTES: u8 = 1;
const ROSTER: u8 = 2;
const TEXT: u8 = 3;
const PONG: u8 = 4;
/// A time in a ping. Only the side that asked reads its own.
const TIME: usize = 8;
/// How long a length is.
const LENGTH: usize = 4;
/// The way, the head, and what a message carries.
const MAX_FRAME: usize = 3 + MAX_RELIABLE;

/// Which way a message goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// It may get lost or be overtaken.
    Fast,
    /// It arrives, in order.
    Reliable,
}

/// What a game sends and gets.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Data {
    Text(String),
    Bytes(Vec<u8>),
}

impl Data {
    /// What it is made of.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes.as_slice(),
        }
    }

    pub(super) const fn is_bytes(&self) -> bool {
        matches!(self, Self::Bytes(_))
    }
}

/// Only text: bytes go beside what is written.
impl Serialize for Data {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Text(text) => serializer.serialize_str(text),
            Self::Bytes(_) => serializer.serialize_none(),
        }
    }
}

/// Who is in the room.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Roster {
    /// One's own.
    pub(super) seat: u8,
    #[serde(default)]
    pub(super) ticks_per_second: Option<u32>,
    pub(super) players: Vec<Seated>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Seated {
    pub(super) seat: u8,
    pub(super) user_id: String,
    #[serde(rename = "connected")]
    pub(super) is_connected: bool,
}

/// What the server says.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Message {
    /// It wants to know how far away this client is.
    Ping([u8; TIME]),
    /// The answer to a ping, with what was in it and the time of the room in microseconds.
    Pong(f64, u64),
    Roster(Roster),
    Data(u8, Data),
}

impl Message {
    /// Reads one, or nothing if it is newer than this client or makes no sense.
    pub(super) fn read(message: &[u8]) -> Option<Self> {
        let (kind, rest) = message.split_first()?;
        match *kind {
            PING => rest.try_into().ok().map(Self::Ping),
            PONG => {
                let (mark, time) = rest.split_first_chunk()?;
                let time = u64::from_le_bytes(time.try_into().ok()?);
                Some(Self::Pong(f64::from_le_bytes(*mark), time))
            }
            ROSTER => serde_json::from_slice(rest).ok().map(Self::Roster),
            BYTES | TEXT => {
                let (from, payload) = rest.split_first()?;
                let data = if *kind == BYTES {
                    Data::Bytes(payload.to_vec())
                } else {
                    Data::Text(String::from_utf8_lossy(payload).into_owned())
                };
                Some(Self::Data(*from, data))
            }
            _ => None,
        }
    }
}

fn with_head(kind: u8, to: u8, payload: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(2 + payload.len());
    message.extend([kind, to]);
    message.extend(payload);
    message
}

pub(super) fn data(to: u8, data: &Data) -> Vec<u8> {
    let kind = if data.is_bytes() { BYTES } else { TEXT };
    with_head(kind, to, data.as_bytes())
}

/// Asks how far away the room is, and what time it has there. `mark` comes back with the answer.
pub(super) fn ping(mark: f64) -> Vec<u8> {
    [&[PING], mark.to_le_bytes().as_slice()].concat()
}

/// The answer to the same question of the server.
pub(super) fn pong(time: [u8; TIME]) -> Vec<u8> {
    [&[PONG], time.as_slice()].concat()
}

/// A message with its length before it, for a stream.
#[must_use]
pub fn framed(message: &[u8]) -> Vec<u8> {
    let length = u32::try_from(message.len()).unwrap_or(u32::MAX);
    let mut bytes = Vec::with_capacity(LENGTH + message.len());
    bytes.extend(length.to_le_bytes());
    bytes.extend(message);
    bytes
}

/// What came is longer than anything that is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLong;

/// Takes a stream apart, however the network cut it.
#[derive(Debug, Default)]
pub struct Frames {
    waiting: Vec<u8>,
}

impl Frames {
    /// Something more came.
    pub fn push(&mut self, bytes: &[u8]) {
        self.waiting.extend(bytes);
    }

    /// The next message that is whole.
    ///
    /// # Errors
    ///
    /// If it says that it is longer than it can be. Nothing after that makes sense.
    pub fn take(&mut self) -> Result<Option<Vec<u8>>, TooLong> {
        let Some((length, rest)) = self.waiting.split_first_chunk::<LENGTH>() else {
            return Ok(None);
        };
        let length = usize::try_from(u32::from_le_bytes(*length)).unwrap_or(usize::MAX);
        if length > MAX_FRAME {
            return Err(TooLong);
        }
        let Some(message) = rest.get(..length).map(<[u8]>::to_vec) else {
            return Ok(None);
        };
        self.waiting.drain(..LENGTH + length);
        Ok(Some(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_server_says_is_read() {
        let roster = br#"{"seat":1,"ticksPerSecond":128,"players":[{"seat":1,"userId":"7","connected":true}]}"#;
        let read = Message::read(&[&[ROSTER], roster.as_slice()].concat());
        let Some(Message::Roster(roster)) = read else {
            panic!("no roster");
        };
        assert_eq!((roster.seat, roster.ticks_per_second), (1, Some(128)));
        assert_eq!(roster.players[0].user_id, "7");

        let bytes = Message::read(&[BYTES, 3, 9, 8]);
        assert_eq!(bytes, Some(Message::Data(3, Data::Bytes(vec![9, 8]))));
        let text = Message::read(&[TEXT, GAME, b'a']);
        assert_eq!(text, Some(Message::Data(GAME, Data::Text("a".to_owned()))));
        let time = 7_u64.to_le_bytes();
        let answer = [&[PONG], 12.5_f64.to_le_bytes().as_slice(), &time].concat();
        assert_eq!(Message::read(&answer), Some(Message::Pong(12.5, 7)));
        let question = [&[PING], time.as_slice()].concat();
        assert_eq!(Message::read(&question), Some(Message::Ping(time)));
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        for message in [
            [].as_slice(),
            &[PING, 1],
            &[ROSTER, b'{'],
            &[BYTES],
            &[PONG, 1, 2, 3, 4, 5, 6, 7, 8],
            &[9, 1],
        ] {
            assert_eq!(Message::read(message), None, "{message:?}");
        }
    }

    #[test]
    fn a_message_says_what_it_is_and_whom_it_is_for() {
        assert_eq!(data(2, &Data::Bytes(vec![7])), [BYTES, 2, 7]);
        assert_eq!(data(GAME, &Data::Text("a".to_owned())), [TEXT, GAME, b'a']);
        assert_eq!(pong([7; 8]), [PONG, 7, 7, 7, 7, 7, 7, 7, 7]);
    }

    #[test]
    fn a_stream_is_taken_apart_however_it_was_cut() {
        let bytes = [framed(b"one"), framed(b""), framed(b"three")].concat();
        for size in 1..=bytes.len() {
            let mut frames = Frames::default();
            let mut read = Vec::new();
            for part in bytes.chunks(size) {
                frames.push(part);
                while let Some(message) = frames.take().unwrap() {
                    read.push(message);
                }
            }
            assert_eq!(read, [b"one".to_vec(), Vec::new(), b"three".to_vec()]);
        }
    }

    #[test]
    fn a_message_that_is_too_long_is_refused_before_it_is_there() {
        let mut frames = Frames::default();
        frames.push(&[0xff; 4]);
        assert_eq!(frames.take(), Err(TooLong));
    }
}
