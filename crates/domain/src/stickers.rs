//! Stickers, and the packs they come in.

use std::{convert::Infallible, fmt, str::FromStr};

/// A SHA-256 in hexadecimal.
const ASSET_LENGTH: usize = 64;

/// How many stickers somebody can keep.
pub const MAX_OWN_STICKERS: usize = 200;
/// How many pictures are uploaded at once.
pub const MAX_STICKER_BATCH: usize = 20;
/// The longest name of a sticker or a pack, in UTF-16 units, which is how input fields
/// count.
pub const STICKER_NAME_MAX: usize = 100;
/// The longest description of a pack, in the same units.
pub const PACK_DESCRIPTION_MAX: usize = 500;

/// The name of a sticker or a pack as it is stored. None for what is empty, too long or
/// more than one line, what turns the direction of the text around it, and what cannot be
/// seen.
#[must_use]
pub fn sticker_name(name: &str) -> Option<&str> {
    let name = name.trim();
    let is_allowed = name.encode_utf16().count() <= STICKER_NAME_MAX
        && !name.contains(breaks_the_line)
        && !name.chars().all(is_invisible);
    is_allowed.then_some(name)
}

fn breaks_the_line(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

/// Spaces, fillers and what only changes how others look: the category `Cf`.
fn is_invisible(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}'
                | '\u{AD}'
                | '\u{600}'..='\u{605}'
                | '\u{61C}'
                | '\u{6DD}'
                | '\u{70F}'
                | '\u{890}'..='\u{891}'
                | '\u{8E2}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2060}'..='\u{2064}'
                | '\u{206A}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{110BD}' | '\u{110CD}'
                | '\u{13430}'..='\u{1343F}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0001}'
                | '\u{E0020}'..='\u{E007F}'
        )
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";

    let halves = bytes.iter().flat_map(|byte| [byte >> 4, byte & 0xf]);
    halves
        .map(|half| char::from(DIGITS[usize::from(half)]))
        .collect()
}

/// Which picture. Safe as a part of a file name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct AssetId(String);

impl AssetId {
    /// The id of a picture with this SHA-256.
    #[must_use]
    pub fn new(hash: [u8; ASSET_LENGTH / 2]) -> Self {
        Self(hex(&hash))
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The text is no id of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not the id of a picture")]
pub struct NoAssetId;

impl FromStr for AssetId {
    type Err = NoAssetId;

    fn from_str(text: &str) -> Result<Self, NoAssetId> {
        let is_id = text.len() == ASSET_LENGTH
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        is_id.then(|| Self(text.to_owned())).ok_or(NoAssetId)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for AssetId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "sqlite")]
impl rusqlite::ToSql for AssetId {
    fn to_sql(&self, target: rusqlite::types::Assign<'_>) -> rusqlite::Result<()> {
        self.0.to_sql(target)
    }
}

#[cfg(feature = "sqlite")]
impl rusqlite::types::FromSql for AssetId {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        let id = value.as_str()?.parse();
        id.map_err(rusqlite::types::FromSqlError::other)
    }
}

macro_rules! text_ids {
    ($($(#[$documentation:meta])* $name:ident,)+) => {$(
        $(#[$documentation])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        #[cfg_attr(feature = "serde", serde(transparent))]
        pub struct $name(String);

        impl $name {
            /// A new id, from random bytes.
            #[must_use]
            pub fn new(random: [u8; 16]) -> Self {
                Self(hex(&random))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = Infallible;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Ok(Self(text.to_owned()))
            }
        }

        #[cfg(feature = "sqlite")]
        impl rusqlite::ToSql for $name {
            fn to_sql(&self, target: rusqlite::types::Assign<'_>) -> rusqlite::Result<()> {
                self.0.to_sql(target)
            }
        }

        #[cfg(feature = "sqlite")]
        impl rusqlite::types::FromSql for $name {
            fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
                String::column_result(value).map(Self)
            }
        }
    )+};
}

text_ids! {
    /// A pack.
    PackId,
    /// One version of a pack.
    VersionId,
    /// A sticker in a pack.
    PackItemId,
}

/// The value in the database has no meaning here.
#[cfg(feature = "sqlite")]
#[derive(Debug, thiserror::Error)]
#[error("{0} means nothing")]
struct Meaningless(String);

macro_rules! stored_as_text {
    ($name:ident { $($variant:ident => $text:literal,)+ }) => {
        #[cfg(feature = "sqlite")]
        impl rusqlite::ToSql for $name {
            fn to_sql(&self, target: rusqlite::types::Assign<'_>) -> rusqlite::Result<()> {
                let text = match self {
                    $(Self::$variant => $text,)+
                };
                text.to_sql(target)
            }
        }

        #[cfg(feature = "sqlite")]
        impl rusqlite::types::FromSql for $name {
            fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
                match value.as_str()? {
                    $($text => Ok(Self::$variant),)+
                    other => Err(rusqlite::types::FromSqlError::other(Meaningless(other.to_owned()))),
                }
            }
        }
    };
}

/// Who a pack is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum Scope {
    /// Whoever made it.
    User,
    /// The members of a space.
    Space,
    /// Everybody.
    Store,
}

stored_as_text!(Scope {
    User => "user",
    Space => "space",
    Store => "store",
});

impl Scope {
    /// How many stickers such a pack can hold.
    #[must_use]
    pub const fn max_items(self) -> i64 {
        match self {
            Self::User => 30,
            Self::Space => 50,
            Self::Store => 100,
        }
    }
}

/// What can be done with a pack, or a version of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum PackStatus {
    /// Being made.
    Draft,
    /// Waiting for an admin.
    PendingReview,
    /// Everybody can have it.
    Approved,
    /// An admin said no. It can be changed and sent again.
    Rejected,
    /// Gone.
    Deleted,
    /// Everybody it is for can have it.
    Active,
    /// Taken out of the store.
    Disabled,
    /// Taken out of the store because of what it shows.
    Blocked,
}

stored_as_text!(PackStatus {
    Draft => "draft",
    PendingReview => "pending_review",
    Approved => "approved",
    Rejected => "rejected",
    Deleted => "deleted",
    Active => "active",
    Disabled => "disabled",
    Blocked => "blocked",
});

impl PackStatus {
    /// Whether people can find it.
    #[must_use]
    pub const fn is_public(self) -> bool {
        matches!(self, Self::Approved | Self::Active)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::trimmed("  A cat ", "A cat")]
    #[case::joined("👩\u{200D}💻", "👩\u{200D}💻")]
    fn a_name_is_kept_without_the_space_around_it(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(sticker_name(name), Some(expected));
    }

    #[rstest]
    #[case::empty("")]
    #[case::blank("  ")]
    #[case::invisible("\u{200B}\u{3164}")]
    #[case::two_lines("a\nb")]
    #[case::turned("a\u{202E}b")]
    #[case::too_long(&"x".repeat(101))]
    #[case::too_long_in_units(&"👍".repeat(51))]
    fn what_cannot_be_read_on_one_line_is_no_name(#[case] name: &str) {
        assert_eq!(sticker_name(name), None);
    }

    #[test]
    fn the_id_of_a_picture_is_its_hash() {
        let id = AssetId::new([0xab; 32]);

        assert_eq!(id.as_str(), "ab".repeat(32));
        assert_eq!(id.as_str().parse(), Ok(id));
    }

    #[test]
    fn nothing_else_is_the_id_of_a_picture() {
        for text in [
            "",
            "ab",
            &"AB".repeat(32),
            &"../".repeat(21),
            &"a".repeat(65),
        ] {
            assert_eq!(text.parse::<AssetId>(), Err(NoAssetId), "{text}");
        }
    }
}
