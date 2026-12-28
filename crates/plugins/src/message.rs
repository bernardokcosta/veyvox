//! What goes in and out of a game.

use std::{borrow::Cow, iter};

use serde::{Deserialize, Serialize, Serializer, ser::Error as _};
use serde_json::{Value, value::RawValue};

/// The longest message in both directions, in bytes.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;
/// How many bytes say how long a message is.
pub(crate) const HEADER: usize = 4;

/// An error on its way through the sandbox.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Thrown {
    /// The kind, such as `TypeError`.
    pub name: Cow<'static, str>,
    /// What went wrong.
    pub message: String,
}

impl Thrown {
    /// An ordinary error.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            name: Cow::Borrowed("Error"),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Call,
    Return,
    Throw,
}

/// What a game writes. One type for all kinds, because the value of an answer is
/// passed on as it is, which a tagged enum cannot do.
#[derive(Debug, Deserialize)]
pub(crate) struct FromGame {
    #[serde(rename = "type")]
    pub(crate) kind: Kind,
    #[serde(default)]
    pub(crate) method: String,
    #[serde(default)]
    pub(crate) args: Vec<Value>,
    pub(crate) value: Option<Box<RawValue>>,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) message: String,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum ToGame<'a, Arguments: Serialize> {
    Call {
        method: &'a str,
        #[serde(serialize_with = "as_list")]
        args: Arguments,
    },
    Return {
        value: Value,
    },
    Throw {
        name: &'a str,
        message: &'a str,
    },
}

/// Writes the arguments of a call. None are `()` here, but an empty list for the game.
fn as_list<S: Serializer>(arguments: &impl Serialize, serializer: S) -> Result<S::Ok, S::Error> {
    let written = serde_json::value::to_raw_value(arguments).map_err(S::Error::custom)?;
    if written.get() == "null" {
        serializer.collect_seq(iter::empty::<()>())
    } else {
        written.serialize(serializer)
    }
}

/// A message is longer than [`MAX_FRAME`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a message is too long")]
pub(crate) struct TooLong;

/// Puts the length in front of a message.
pub(crate) fn frame(message: &[u8]) -> Result<Vec<u8>, TooLong> {
    if message.len() > MAX_FRAME {
        return Err(TooLong);
    }
    let length = u32::try_from(message.len()).map_err(|_| TooLong)?;
    Ok([&length.to_le_bytes(), message].concat())
}

/// The length that stands in front of a message, if enough of it is there.
pub(crate) fn length_of(bytes: &[u8]) -> Result<Option<usize>, TooLong> {
    let Some(header) = bytes.first_chunk::<HEADER>() else {
        return Ok(None);
    };
    usize::try_from(u32::from_le_bytes(*header))
        .ok()
        .filter(|length| *length <= MAX_FRAME)
        .map(Some)
        .ok_or(TooLong)
}
