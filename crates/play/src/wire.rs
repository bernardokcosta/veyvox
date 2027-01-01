//! What goes between a client and a room.
//!
//! A message is one byte that says what it is, one byte that says to or from whom, and
//! whatever the game wants. It goes one of two ways: *fast*, which may get lost or
//! overtaken, as a datagram; and *reliable*, on a stream, with its length in four bytes
//! before it, lowest first.

use bytes::{BufMut as _, Bytes, BytesMut};

/// What a fast message can carry, in bytes. That much fits every network.
pub const MAX_FAST: usize = 1100;
/// What a reliable message can carry, in bytes.
pub const MAX_RELIABLE: usize = 16 * 1024;
/// The bytes before what a message carries.
pub const HEADER: usize = 2;
/// The seats of a room.
pub const MAX_SEATS: u8 = 64;

/// The longest frame on a stream: the way, for those that come through the server, and
/// a message.
pub(crate) const MAX_FRAME: usize = 1 + HEADER + MAX_RELIABLE;

const PING: u8 = 0;
const BYTES: u8 = 1;
const ROSTER: u8 = 2;
const TEXT: u8 = 3;
const PONG: u8 = 4;

const EVERYBODY: u8 = 255;
const GAME: u8 = 254;

/// A time. Only the side that asked reads its own.
const TIME: usize = 8;

/// Which way a message goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Fast,
    Reliable,
}

/// Whom a message is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum To {
    /// Every other player.
    Everybody,
    /// The rules that run here.
    Game,
    Seat(u8),
}

/// What a message carries. The clients tell these apart; rooms only pass them on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    /// What the game made.
    Bytes,
    /// The same, and it was text.
    Text,
}

impl Content {
    const fn read(kind: u8) -> Option<Self> {
        match kind {
            BYTES => Some(Self::Bytes),
            TEXT => Some(Self::Text),
            _ => None,
        }
    }

    const fn kind(self) -> u8 {
        match self {
            Self::Bytes => BYTES,
            Self::Text => TEXT,
        }
    }
}

/// What a client says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Message {
    /// Wants to know how far away the room is, and what time it has there.
    Ping(Bytes),
    /// The answer to the same question of this side.
    Pong(u64),
    Data {
        to: To,
        content: Content,
        payload: Bytes,
    },
}

impl Message {
    /// Reads one. `None` if it makes no sense or is too long for the way it came.
    pub(crate) fn read(mut bytes: Bytes, way: Way) -> Option<Self> {
        let longest = match way {
            Way::Fast => MAX_FAST,
            Way::Reliable => MAX_RELIABLE,
        };
        if bytes.len() > HEADER + longest {
            return None;
        }

        match *bytes.first()? {
            PING => {
                let time = bytes.split_off(1);
                (time.len() == TIME).then_some(Self::Ping(time))
            }
            PONG => {
                let time = bytes[1..].try_into().ok()?;
                Some(Self::Pong(u64::from_le_bytes(time)))
            }
            kind => {
                let content = Content::read(kind)?;
                let to = match *bytes.get(1)? {
                    EVERYBODY => To::Everybody,
                    GAME => To::Game,
                    seat if seat < MAX_SEATS => To::Seat(seat),
                    _ => return None,
                };
                let payload = bytes.split_off(HEADER);
                Some(Self::Data {
                    to,
                    content,
                    payload,
                })
            }
        }
    }
}

/// Who says something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum From {
    Game,
    Seat(u8),
}

/// A message to a client.
pub(crate) fn data(from: From, content: Content, payload: &[u8]) -> Bytes {
    let from = match from {
        From::Game => GAME,
        From::Seat(seat) => seat,
    };
    joined(&[content.kind(), from], payload)
}

/// Asks a client to send this time back.
pub(crate) fn ping(now: u64) -> Bytes {
    joined(&[PING], &now.to_le_bytes())
}

/// The answer to a ping: what came, and the time of the room in microseconds.
pub(crate) fn pong(time: &[u8], now: u64) -> Bytes {
    let mut message = BytesMut::with_capacity(1 + 2 * TIME);
    message.put_u8(PONG);
    message.put_slice(time);
    message.put_u64_le(now);
    message.freeze()
}

/// Who is there, as JSON.
pub(crate) fn roster(json: &[u8]) -> Bytes {
    joined(&[ROSTER], json)
}

fn joined(header: &[u8], payload: &[u8]) -> Bytes {
    let mut message = BytesMut::with_capacity(header.len() + payload.len());
    message.put_slice(header);
    message.put_slice(payload);
    message.freeze()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::everybody(255, To::Everybody)]
    #[case::the_game(254, To::Game)]
    #[case::somebody(63, To::Seat(63))]
    fn a_message_says_whom_it_is_for(#[case] byte: u8, #[case] to: To) {
        let bytes = Bytes::from(vec![1, byte, 7, 8]);

        let message = Message::read(bytes, Way::Fast).unwrap();

        let payload = Bytes::from_static(&[7, 8]);
        let content = Content::Bytes;
        assert_eq!(
            message,
            Message::Data {
                to,
                content,
                payload
            }
        );
    }

    #[rstest]
    #[case::bytes(Content::Bytes)]
    #[case::text(Content::Text)]
    fn what_a_message_carries_stays_what_it_is(#[case] content: Content) {
        let written = data(From::Seat(3), content, b"x");

        let read = Message::read(written, Way::Reliable).unwrap();

        assert!(matches!(read, Message::Data { content: read, .. } if read == content));
    }

    #[rstest]
    #[case::nothing(&[])]
    #[case::no_such_kind(&[9, 0, 0])]
    #[case::nobody(&[1])]
    #[case::no_such_seat(&[1, 64, 0])]
    #[case::a_short_ping(&[0, 1, 2])]
    #[case::a_short_answer(&[4, 1, 2])]
    #[case::the_roster_is_not_theirs_to_say(&[2, b'{', b'}'])]
    fn what_makes_no_sense_is_dropped(#[case] bytes: &'static [u8]) {
        assert_eq!(Message::read(Bytes::from_static(bytes), Way::Fast), None);
    }

    #[test]
    fn a_time_comes_back_as_it_went() {
        let mut answer = ping(1234).to_vec();
        answer[0] = PONG;

        let read = Message::read(answer.into(), Way::Fast);

        assert_eq!(read, Some(Message::Pong(1234)));
    }

    #[test]
    fn each_way_has_its_longest_message() {
        let message = |length: usize| {
            let mut bytes = vec![0; HEADER + length];
            bytes[0] = 1;
            Bytes::from(bytes)
        };

        assert!(Message::read(message(MAX_FAST), Way::Fast).is_some());
        assert!(Message::read(message(MAX_FAST + 1), Way::Fast).is_none());
        assert!(Message::read(message(MAX_RELIABLE), Way::Reliable).is_some());
        assert!(Message::read(message(MAX_RELIABLE + 1), Way::Reliable).is_none());
    }
}
