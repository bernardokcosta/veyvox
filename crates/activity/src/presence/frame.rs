//! How programs and the server write to each other: frames of an operation, a length and
//! JSON. Some programs send JSON without the rest.

use serde_json::Value;

/// The most bytes of a message. What a game tells about itself takes some hundred.
const LONGEST: usize = 1024 * 1024;
/// The operation and the length, four bytes each.
const HEAD: usize = 8;

/// What a frame is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The first one, in which a program says who it is.
    Hello = 0,
    Command = 1,
    Close = 2,
    Ping = 3,
    Pong = 4,
}

impl Kind {
    const ALL: [Self; 5] = [
        Self::Hello,
        Self::Command,
        Self::Close,
        Self::Ping,
        Self::Pong,
    ];

    fn of(number: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as i32 == number)
    }
}

/// A message of a program. Without a kind it came without a frame. What is no JSON is
/// `null`.
#[derive(Debug, PartialEq)]
pub(super) struct Message {
    pub(super) kind: Option<Kind>,
    pub(super) content: Value,
}

/// What came is not a message and nothing after it can be one.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Malformed;

/// A message with its frame.
pub(super) fn written(kind: Kind, content: &Value) -> Vec<u8> {
    let content = content.to_string();
    let length = i32::try_from(content.len()).unwrap_or(i32::MAX);

    let mut frame = Vec::with_capacity(HEAD + content.len());
    frame.extend((kind as i32).to_le_bytes());
    frame.extend(length.to_le_bytes());
    frame.extend(content.as_bytes());
    frame
}

/// What came and is not read yet. It never holds much more than one message.
#[derive(Debug, Default)]
pub(super) struct Inbox {
    bytes: Vec<u8>,
    /// How far JSON without a frame was looked through.
    scan: Scan,
}

impl Inbox {
    pub(super) fn add(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// The next message, or nothing until more has come.
    ///
    /// # Errors
    ///
    /// If what came is no message.
    pub(super) fn next(&mut self) -> Result<Option<Message>, Malformed> {
        if self.bytes.first() == Some(&b'{') {
            self.next_bare()
        } else {
            self.next_framed()
        }
    }

    fn next_bare(&mut self) -> Result<Option<Message>, Malformed> {
        let Some(end) = self.scan.end_of_object(&self.bytes) else {
            return if self.bytes.len() > LONGEST {
                Err(Malformed)
            } else {
                Ok(None)
            };
        };

        self.scan = Scan::default();
        let object: Vec<_> = self.bytes.drain(..end).collect();
        let content = serde_json::from_slice(&object).map_err(|_| Malformed)?;
        Ok(Some(Message {
            kind: None,
            content,
        }))
    }

    fn next_framed(&mut self) -> Result<Option<Message>, Malformed> {
        let Some((kind, rest)) = self.bytes.split_first_chunk::<4>() else {
            return Ok(None);
        };
        let Some((length, content)) = rest.split_first_chunk::<4>() else {
            return Ok(None);
        };
        let kind = Kind::of(i32::from_le_bytes(*kind)).ok_or(Malformed)?;
        let length = usize::try_from(i32::from_le_bytes(*length)).map_err(|_| Malformed)?;
        if length > LONGEST {
            return Err(Malformed);
        }
        let Some(content) = content.get(..length) else {
            return Ok(None);
        };

        let content = serde_json::from_slice(content).unwrap_or_default();
        self.bytes.drain(..HEAD + length);
        Ok(Some(Message {
            kind: Some(kind),
            content,
        }))
    }
}

/// Looks for the end of an object. It goes on where it stopped, so that a program that
/// sends byte by byte does not have everything looked through again for each.
#[derive(Debug, Default)]
struct Scan {
    at: usize,
    depth: usize,
    in_text: bool,
    is_escaped: bool,
}

impl Scan {
    /// The end of the object these bytes begin with.
    fn end_of_object(&mut self, bytes: &[u8]) -> Option<usize> {
        while let Some(byte) = bytes.get(self.at) {
            self.at += 1;
            if self.in_text {
                self.follow_text(*byte);
                continue;
            }
            match byte {
                b'"' => self.in_text = true,
                b'{' | b'[' => self.depth += 1,
                b'}' | b']' => self.depth = self.depth.saturating_sub(1),
                _ => {}
            }
            if self.depth == 0 {
                return Some(self.at);
            }
        }

        None
    }

    fn follow_text(&mut self, byte: u8) {
        if self.is_escaped {
            self.is_escaped = false;
        } else if byte == b'\\' {
            self.is_escaped = true;
        } else if byte == b'"' {
            self.in_text = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn read(bytes: &[u8]) -> (Inbox, Result<Option<Message>, Malformed>) {
        let mut inbox = Inbox::default();
        inbox.add(bytes);
        let next = inbox.next();
        (inbox, next)
    }

    #[rstest]
    #[case::text(json!({"cmd": "SET_ACTIVITY", "text": "Привет 🎮"}))]
    #[case::empty(json!({}))]
    fn a_frame_is_read_as_it_was_written(#[case] content: Value) {
        let (mut inbox, message) = read(&written(Kind::Command, &content));

        let kind = Some(Kind::Command);
        assert_eq!(message, Ok(Some(Message { kind, content })));
        assert_eq!(inbox.next(), Ok(None));
    }

    #[test]
    fn a_frame_can_come_in_pieces() {
        let frame = written(Kind::Hello, &json!({"client_id": "1"}));
        let mut inbox = Inbox::default();
        let (last, start) = frame.split_last().expect("bytes");
        for byte in start {
            inbox.add(&[*byte]);
            assert_eq!(inbox.next(), Ok(None));
        }

        inbox.add(&[*last]);
        assert!(matches!(inbox.next(), Ok(Some(_))));
    }

    #[test]
    fn objects_without_a_frame_are_told_apart_from_what_follows() {
        let object = br#"{"a": "} \" {", "b": [{"c": 1}]}"#;
        let frame = written(Kind::Ping, &json!(2));
        let (mut inbox, first) = read(&[object, &object[..], &frame].concat());

        let expected = json!({"a": "} \" {", "b": [{"c": 1}]});
        let second = inbox.next();
        for message in [first, second] {
            let message = message.expect("no error").expect("a message");
            assert_eq!((message.kind, message.content), (None, expected.clone()));
        }
        let content = json!(2);
        let kind = Some(Kind::Ping);
        assert_eq!(inbox.next(), Ok(Some(Message { kind, content })));
    }

    #[test]
    fn a_frame_without_json_has_no_content() {
        let mut frame = written(Kind::Command, &json!(null));
        frame[8..].copy_from_slice(b"oops");

        let kind = Some(Kind::Command);
        let content = Value::Null;
        assert_eq!(read(&frame).1, Ok(Some(Message { kind, content })));
    }

    #[rstest]
    #[case::unknown_operation(&[9, 0, 0, 0, 1, 0, 0, 0])]
    #[case::negative_length(&[1, 0, 0, 0, 255, 255, 255, 255])]
    #[case::too_long(&[1, 0, 0, 0, 1, 0, 16, 0])]
    #[case::other_protocol(b"GET / HTTP/1.1")]
    #[case::broken_object(b"{oops}")]
    #[case::brackets_that_do_not_match(b"{]")]
    fn what_is_no_message_is_refused(#[case] bytes: &[u8]) {
        assert_eq!(read(bytes).1, Err(Malformed));
    }

    #[test]
    fn an_object_without_an_end_is_refused_at_some_point() {
        let start = [b"{\"a\": \"".to_vec(), vec![b'x'; LONGEST]].concat();

        assert_eq!(read(&start[..LONGEST]).1, Ok(None));
        assert_eq!(read(&start).1, Err(Malformed));
    }
}
