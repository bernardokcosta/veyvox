//! The permission bits, and how they are written on the wire and in the database.

use std::fmt;

use bitflags::bitflags;
use serde_json::Value;

const DECIMAL: u64 = 10;

bitflags! {
    /// A set of permissions.
    ///
    /// Bits that no permission defines are kept, so an editor that changes one
    /// permission never drops what a newer version wrote. Values are 64 bits
    /// wide; the highest defined bit is 30.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct Permissions: u64 {
        /// Holds every permission.
        const ADMINISTRATOR = 1 << 0;
        /// See a channel.
        const VIEW_CHANNEL = 1 << 1;
        /// Create, edit and delete channels and categories.
        const MANAGE_CHANNELS = 1 << 2;
        /// Create, edit and assign the roles below one's own.
        const MANAGE_ROLES = 1 << 3;
        /// Change the settings of the space.
        const MANAGE_SPACE = 1 << 4;
        /// Create invites.
        const CREATE_INVITE = 1 << 5;
        /// Remove members, who can come back.
        const KICK_MEMBERS = 1 << 6;
        /// Remove members for good.
        const BAN_MEMBERS = 1 << 7;
        /// Send messages.
        const SEND_MESSAGES = 1 << 10;
        /// Delete and pin messages of others.
        const MANAGE_MESSAGES = 1 << 11;
        /// Attach files to messages.
        const ATTACH_FILES = 1 << 12;
        /// Read messages sent before joining.
        const READ_MESSAGE_HISTORY = 1 << 13;
        /// React to messages.
        const ADD_REACTIONS = 1 << 14;
        /// Mention everyone, everyone online, and any role.
        const MENTION_EVERYONE = 1 << 15;
        /// Create, edit and delete webhooks.
        const MANAGE_WEBHOOKS = 1 << 16;
        /// Join voice channels.
        const CONNECT = 1 << 20;
        /// Speak in voice channels.
        const SPEAK = 1 << 21;
        /// Mute others for the whole space.
        const MUTE_MEMBERS = 1 << 22;
        /// Deafen others for the whole space.
        const DEAFEN_MEMBERS = 1 << 23;
        /// Move others between voice channels.
        const MOVE_MEMBERS = 1 << 24;
        /// Share a camera or a screen.
        const STREAM = 1 << 25;
        /// Disconnect others from voice.
        const DISCONNECT_MEMBERS = 1 << 26;
        /// Add stickers to the space.
        const CREATE_STICKERS = 1 << 29;
        /// Edit and delete the stickers of others.
        const MANAGE_STICKERS = 1 << 30;
    }
}

/// A value in a request that is not a canonical permissions string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("permissions must be a non-negative decimal integer of at most 64 bits")]
pub struct InvalidPermissions;

impl Permissions {
    /// What everybody in a new space may do.
    ///
    /// [`MENTION_EVERYONE`](Self::MENTION_EVERYONE) is left out on purpose:
    /// mass mentions are granted per role.
    pub const DEFAULT_EVERYONE: Self = Self::VIEW_CHANNEL
        .union(Self::SEND_MESSAGES)
        .union(Self::CREATE_INVITE)
        .union(Self::CONNECT)
        .union(Self::SPEAK)
        .union(Self::ATTACH_FILES)
        .union(Self::READ_MESSAGE_HISTORY)
        .union(Self::ADD_REACTIONS)
        .union(Self::STREAM);

    /// Whether these permissions allow `required`, which an administrator always has.
    ///
    /// Use [`contains`](Self::contains) to look at the bits alone.
    ///
    /// ```
    /// use veyvox_domain::permissions::Permissions;
    ///
    /// assert!(Permissions::ADMINISTRATOR.allows(Permissions::BAN_MEMBERS));
    /// assert!(!Permissions::ADMINISTRATOR.contains(Permissions::BAN_MEMBERS));
    /// ```
    #[must_use]
    pub const fn allows(self, required: Self) -> bool {
        self.contains(Self::ADMINISTRATOR) || self.contains(required)
    }

    /// Reads a value from a request, which has to be exactly what [`Display`](fmt::Display) writes.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidPermissions`] for a sign, spaces, leading zeros, another
    /// base, or a value over 64 bits.
    pub fn parse_wire(value: &str) -> Result<Self, InvalidPermissions> {
        let is_canonical = value == "0"
            || (!value.starts_with('0') && value.bytes().all(|byte| byte.is_ascii_digit()));
        if !is_canonical {
            return Err(InvalidPermissions);
        }

        value
            .parse()
            .map(Self::from_bits_retain)
            .map_err(|_| InvalidPermissions)
    }

    /// Reads a value from the database, where old versions left several forms.
    ///
    /// Decimal and prefixed integers are numbers, a JSON list holds permission
    /// names, and anything unreadable grants nothing. A negative number stood
    /// for every bit from some point up, so only its defined bits are kept.
    #[must_use]
    pub fn from_stored(value: &str) -> Self {
        let value = value.trim();

        if let Some(magnitude) = value.strip_prefix('-') {
            return low_bits(magnitude, DECIMAL).map_or(Self::empty(), |bits| {
                Self::from_bits_truncate(bits.wrapping_neg())
            });
        }

        parse_unsigned(value).map_or_else(|| from_names(value), Self::from_bits_retain)
    }
}

/// The wire and database form: a decimal integer.
impl fmt::Display for Permissions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.bits(), formatter)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Permissions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Permissions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<'de, str>::deserialize(deserializer)?;
        Self::parse_wire(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "sqlite")]
impl rusqlite::ToSql for Permissions {
    fn to_sql(&self, target: rusqlite::types::Assign<'_>) -> rusqlite::Result<()> {
        target.assign_int(self.bits().cast_signed())
    }
}

#[cfg(feature = "sqlite")]
impl rusqlite::types::FromSql for Permissions {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        value
            .as_i64()
            .map(|bits| Self::from_bits_retain(bits.cast_unsigned()))
    }
}

fn parse_unsigned(value: &str) -> Option<u64> {
    let prefixed = value.get(..2).and_then(|prefix| match prefix {
        "0x" | "0X" => Some(16),
        "0o" | "0O" => Some(8),
        "0b" | "0B" => Some(2),
        _ => None,
    });

    match prefixed {
        Some(radix) => low_bits(&value[2..], radix),
        None => low_bits(value.strip_prefix('+').unwrap_or(value), DECIMAL),
    }
}

/// The lowest 64 bits of a number of any length, or `None` when it is not one.
fn low_bits(digits: &str, radix: u64) -> Option<u64> {
    if digits.is_empty() {
        return None;
    }

    digits.chars().try_fold(0_u64, |bits, character| {
        let digit = character.to_digit(u32::try_from(radix).ok()?)?;
        Some(bits.wrapping_mul(radix).wrapping_add(u64::from(digit)))
    })
}

fn from_names(value: &str) -> Permissions {
    let Ok(names) = serde_json::from_str::<Vec<Value>>(value) else {
        return Permissions::empty();
    };

    names
        .iter()
        .filter_map(Value::as_str)
        .filter_map(Permissions::from_name)
        .collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn allows_everything_for_an_administrator() {
        assert!(Permissions::ADMINISTRATOR.allows(Permissions::MANAGE_SPACE));
    }

    #[test]
    fn allows_needs_every_required_bit() {
        let required = Permissions::VIEW_CHANNEL | Permissions::CONNECT;

        assert!(!Permissions::VIEW_CHANNEL.allows(required));
    }

    #[test]
    fn default_everyone_cannot_mention_everyone() {
        assert!(!Permissions::DEFAULT_EVERYONE.allows(Permissions::MENTION_EVERYONE));
    }

    #[rstest]
    #[case::zero("0", 0)]
    #[case::defined_bits("1026", 1026)]
    #[case::undefined_bits_are_kept("4294967296", 1 << 32)]
    #[case::widest("18446744073709551615", u64::MAX)]
    fn parse_wire_accepts_canonical_decimals(#[case] value: &str, #[case] bits: u64) {
        assert_eq!(
            Permissions::parse_wire(value),
            Ok(Permissions::from_bits_retain(bits))
        );
    }

    #[rstest]
    #[case::empty("")]
    #[case::negative("-1")]
    #[case::plus_sign("+1")]
    #[case::leading_zero("01")]
    #[case::hexadecimal("0x10")]
    #[case::surrounding_space(" 1")]
    #[case::fraction("1.0")]
    #[case::too_wide("18446744073709551616")]
    fn parse_wire_refuses_other_forms(#[case] value: &str) {
        assert_eq!(Permissions::parse_wire(value), Err(InvalidPermissions));
    }

    #[rstest]
    #[case::zero(Permissions::empty())]
    #[case::all(Permissions::all())]
    #[case::undefined(Permissions::from_bits_retain(1 << 63))]
    fn display_round_trips_through_parse_wire(#[case] permissions: Permissions) {
        assert_eq!(
            Permissions::parse_wire(&permissions.to_string()),
            Ok(permissions)
        );
    }

    #[test]
    fn from_stored_keeps_the_low_bits_of_a_number_over_64_bits() {
        // 2^64 + 2: every defined permission is in the low half.
        assert_eq!(
            Permissions::from_stored("18446744073709551618"),
            Permissions::VIEW_CHANNEL
        );
    }

    #[test]
    fn from_stored_does_not_split_a_multibyte_character() {
        assert_eq!(Permissions::from_stored("0é"), Permissions::empty());
    }
}
