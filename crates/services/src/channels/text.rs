//! What a channel and a category may be called.

use veyvox_protocol::ErrorCode;

use crate::{Refusal, Result};

/// In UTF-16 units, which is how the fields of the clients count.
const NAME_MAX: usize = 100;
const TOPIC_MAX: usize = 1024;

/// The name of a channel as it is stored: small, with `-` between words.
pub(super) fn channel_name(name: &str) -> Result<String> {
    let name = name
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");

    check_length(&name, ErrorCode::ChannelNameLength)?;
    Ok(name)
}

/// The name of a category as it is stored.
pub(super) fn category_name(name: &str) -> Result<String> {
    let name = name.trim();

    check_length(name, ErrorCode::CategoryNameLength)?;
    Ok(name.to_owned())
}

/// A topic as it is stored, `None` if nothing is left of it. A long one is refused
/// and not cut, so that what is stored is what its author saw.
pub(super) fn topic(topic: &str) -> Result<Option<String>> {
    let topic = topic.replace("\r\n", "\n").replace('\r', "\n");
    let topic = topic.trim();

    if topic.encode_utf16().count() > TOPIC_MAX {
        return Err(Refusal::new(ErrorCode::ChannelTopicLength)
            .with("max", TOPIC_MAX)
            .into());
    }
    Ok((!topic.is_empty()).then(|| topic.to_owned()))
}

/// Where something stands in its list, which has no place before the first.
pub(super) fn position(position: i64) -> Result<i64> {
    if position < 0 {
        return Err(ErrorCode::PositionInvalid.into());
    }
    Ok(position)
}

fn check_length(name: &str, code: ErrorCode) -> Result<()> {
    if (1..=NAME_MAX).contains(&name.encode_utf16().count()) {
        return Ok(());
    }
    Err(Refusal::new(code)
        .with("min", 1)
        .with("max", NAME_MAX)
        .into())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::words("  General \t Chat ", "general-chat")]
    #[case::other_letters("ÁREA Um", "área-um")]
    fn a_channel_name_is_small_and_has_no_spaces(#[case] name: &str, #[case] stored: &str) {
        assert_eq!(channel_name(name).unwrap(), stored);
    }

    #[rstest]
    #[case::nothing("   ")]
    #[case::too_long(&"x".repeat(101))]
    #[case::too_long_in_utf16(&"\u{1F600}".repeat(51))]
    fn a_name_without_a_right_length_is_refused(#[case] name: &str) {
        assert!(channel_name(name).is_err());
        assert!(category_name(name).is_err());
    }

    #[test]
    fn a_topic_has_plain_line_ends_and_none_around_it() {
        assert_eq!(
            topic(" a\r\nb\rc \r\n").unwrap().as_deref(),
            Some("a\nb\nc")
        );
        assert_eq!(topic(" \r\n ").unwrap(), None);
    }

    #[test]
    fn a_topic_is_as_long_as_what_is_stored() {
        let longest = "\u{1F600}".repeat(TOPIC_MAX / 2);

        assert!(topic(&format!(" {longest} ")).is_ok());
        assert!(topic(&format!("{longest}x")).is_err());
    }
}
