//! What stickers and packs can be called.

use veyvox_protocol::ErrorCode;

use crate::Refusal;

/// The longest name, in UTF-16 units, which is how input fields count.
const MAX: usize = 100;

/// A name as it is stored.
///
/// # Errors
///
/// Refuses with `sticker_name_invalid` what is empty, too long or more than one line,
/// what turns the direction of the text around it, and what cannot be seen.
pub(super) fn check(name: &str) -> Result<String, Refusal> {
    let name = name.trim();
    let is_allowed = name.encode_utf16().count() <= MAX
        && !name.contains(breaks_the_line)
        && !name.chars().all(is_invisible);

    if is_allowed {
        Ok(name.to_owned())
    } else {
        Err(Refusal::new(ErrorCode::StickerNameInvalid).with("max", MAX))
    }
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

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::trimmed("  A cat ", "A cat")]
    #[case::joined("👩\u{200D}💻", "👩\u{200D}💻")]
    fn a_name_is_kept_without_the_space_around_it(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(check(name).unwrap(), expected);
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
        assert_eq!(check(name).unwrap_err().code, ErrorCode::StickerNameInvalid);
    }
}
