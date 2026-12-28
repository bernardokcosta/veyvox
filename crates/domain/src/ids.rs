//! The ids of the things in an instance, one type for each kind.
//!
//! An id is a 64-bit snowflake: when it was made, by which worker, and a
//! sequence number, so ids sort by age. JSON carries them as strings, because a
//! JavaScript number cannot hold all 64 bits.

use std::{fmt, num::ParseIntError, str::FromStr};

macro_rules! define_ids {
    ($($(#[$documentation:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$documentation])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u64);

        impl $name {
            /// The id with this number.
            #[must_use]
            pub const fn new(value: u64) -> Self {
                Self(value)
            }

            /// The number.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, formatter)
            }
        }

        impl FromStr for $name {
            type Err = ParseIntError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                value.parse().map(Self)
            }
        }

        #[cfg(feature = "serde")]
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        #[cfg(feature = "serde")]
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = std::borrow::Cow::<'de, str>::deserialize(deserializer)?;
                text.parse().map_err(serde::de::Error::custom)
            }
        }

        #[cfg(feature = "typescript")]
        crate::typescript::written_as_text!($name);

        // SQLite has signed numbers only. A snowflake uses 63 bits, so both
        // sides agree on every id that exists.
        #[cfg(feature = "sqlite")]
        impl rusqlite::ToSql for $name {
            fn to_sql(&self, target: rusqlite::types::Assign<'_>) -> rusqlite::Result<()> {
                target.assign_int(self.0.cast_signed())
            }
        }

        #[cfg(feature = "sqlite")]
        impl rusqlite::types::FromSql for $name {
            fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
                value.as_i64().map(|id| Self(id.cast_unsigned()))
            }
        }
    )+};
}

define_ids! {
    /// An account.
    UserId,
    /// A space.
    SpaceId,
    /// A role of a space.
    RoleId,
    /// A category of channels.
    CategoryId,
    /// Whatever has messages: a channel of a space or a direct message.
    ConversationId,
    /// A message.
    MessageId,
    /// Anything else with an id: a file, a reaction, a request, a pin.
    ItemId,
}

impl SpaceId {
    /// The role everybody in the space has, which carries the id of the space.
    ///
    /// ```
    /// use veyvox_domain::ids::{RoleId, SpaceId};
    ///
    /// assert_eq!(SpaceId::new(7).everyone_role(), RoleId::new(7));
    /// ```
    #[must_use]
    pub const fn everyone_role(self) -> RoleId {
        RoleId(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_reads_back_as_it_was_written() {
        let id = UserId::new(u64::MAX);

        assert_eq!(id.to_string().parse(), Ok(id));
    }

    #[test]
    fn a_text_that_is_not_a_number_is_no_id() {
        assert!("general".parse::<UserId>().is_err());
    }
}
