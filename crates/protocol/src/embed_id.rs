//! The id of a preview or a card under a message.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use veyvox_domain::ids::{ItemId, MessageId};

/// The id of an [`Embed`](crate::Embed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmbedId {
    /// Of the preview of a link, which has a row of its own.
    Preview(ItemId),
    /// Of a card that a webhook sent: its message and which one of it.
    Card(MessageId, u32),
}

impl From<ItemId> for EmbedId {
    fn from(id: ItemId) -> Self {
        Self::Preview(id)
    }
}

impl fmt::Display for EmbedId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preview(id) => id.fmt(formatter),
            Self::Card(message, index) => write!(formatter, "{message}-{index}"),
        }
    }
}

/// The text is no id of a preview or a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not the id of an embed")]
pub struct NoEmbedId;

impl FromStr for EmbedId {
    type Err = NoEmbedId;

    fn from_str(text: &str) -> Result<Self, NoEmbedId> {
        let id = match text.split_once('-') {
            Some((message, index)) => message
                .parse()
                .ok()
                .zip(index.parse().ok())
                .map(|(message, index)| Self::Card(message, index)),
            None => text.parse().ok().map(Self::Preview),
        };
        id.ok_or(NoEmbedId)
    }
}

impl Serialize for EmbedId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for EmbedId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_numbered_within_their_message() {
        for (text, id) in [
            ("\"7\"", EmbedId::Preview(ItemId::new(7))),
            ("\"7-2\"", EmbedId::Card(MessageId::new(7), 2)),
        ] {
            assert_eq!(serde_json::from_str::<EmbedId>(text).unwrap(), id);
            assert_eq!(serde_json::to_string(&id).unwrap(), text);
        }
        assert!("7-".parse::<EmbedId>().is_err() && "x".parse::<EmbedId>().is_err());
    }
}
