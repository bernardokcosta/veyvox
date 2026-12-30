//! What somebody is told about a name that a sticker or a pack cannot have.

use veyvox_domain::stickers::{STICKER_NAME_MAX, sticker_name};
use veyvox_protocol::ErrorCode;

use crate::Refusal;

/// A name as it is stored.
///
/// # Errors
///
/// Refuses with `sticker_name_invalid` what is no [`sticker_name`].
pub(super) fn check(name: &str) -> Result<String, Refusal> {
    sticker_name(name)
        .map(str::to_owned)
        .ok_or_else(|| Refusal::new(ErrorCode::StickerNameInvalid).with("max", STICKER_NAME_MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_how_long_a_name_can_be() {
        assert_eq!(check(" A cat ").unwrap(), "A cat");

        let refusal = check("  ").unwrap_err();
        assert_eq!(refusal.code, ErrorCode::StickerNameInvalid);
        assert_eq!(refusal.details["max"], 100);
    }
}
