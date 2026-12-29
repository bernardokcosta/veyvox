//! Texts people give to a space, its roles and its members.

use veyvox_domain::accounts::AVATAR_COLORS;
use veyvox_protocol::{ErrorCode, Patch};

use crate::{Failure, Refusal, Result};

const SPACE_NAME_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 200;
const ROLE_NAME_MAX: usize = 100;
const ROLE_COLOR_MAX: usize = 32;
const NICKNAME_MAX: usize = 32;
const OWNER_TITLE_MAX: usize = 32;

/// The name of a space as it is stored.
pub(super) fn space_name(name: &str) -> Result<String> {
    let name = name.trim();
    if (1..=SPACE_NAME_MAX).contains(&length(name)) {
        return Ok(name.to_owned());
    }
    Err(Refusal::new(ErrorCode::SpaceNameLength)
        .with("min", 1)
        .with("max", SPACE_NAME_MAX)
        .into())
}

/// What a space is about, cut where it is too long.
pub(super) fn description(text: &str) -> Option<String> {
    shortened(text, DESCRIPTION_MAX)
}

/// The start of a text that need not be complete, or none if there is nothing in it.
pub(super) fn shortened(text: &str, max: usize) -> Option<String> {
    let text: String = text.trim().chars().take(max).collect();
    (!text.is_empty()).then_some(text)
}

/// One of the colours a space can have instead of a picture.
pub(super) fn avatar_color(color: Patch<String>) -> Result<Patch<String>> {
    match color {
        Patch::Set(color) if color.is_empty() => Ok(Patch::Clear),
        Patch::Set(color) if !AVATAR_COLORS.contains(&color.as_str()) => {
            Err(ErrorCode::AvatarColorInvalid.into())
        }
        color => Ok(color),
    }
}

/// The name of a role as it is stored.
pub(super) fn role_name(name: &str) -> Result<String> {
    let name = name.trim();
    if length(name) > ROLE_NAME_MAX {
        return Err(invalid("name"));
    }
    Ok(name.to_owned())
}

/// The colour of a role. Any notation, because clients of 1.x could send what they
/// liked; only not a whole story, because every member row carries it.
pub(super) fn role_color(color: String) -> Result<String> {
    if length(&color) > ROLE_COLOR_MAX {
        return Err(invalid("color"));
    }
    Ok(color)
}

/// What somebody is called in a space. Nothing in it: as everywhere else.
pub(super) fn nickname(name: Option<&str>) -> Result<Option<String>> {
    let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    if length(name) <= NICKNAME_MAX && is_visible_line(name) {
        return Ok(Some(name.to_owned()));
    }
    Err(Refusal::new(ErrorCode::MemberNicknameInvalid)
        .with("max", NICKNAME_MAX)
        .into())
}

/// What stands above the owner in the list of members.
pub(super) fn owner_title(title: Option<&str>) -> Result<Option<String>> {
    let Some(title) = title.map(str::trim) else {
        return Ok(None);
    };
    if (1..=OWNER_TITLE_MAX).contains(&length(title)) && is_visible_line(title) {
        return Ok(Some(title.to_owned()));
    }
    Err(Refusal::new(ErrorCode::SpaceOwnerTitleInvalid)
        .with("max", OWNER_TITLE_MAX)
        .into())
}

/// `validation_failed` about one field.
pub(super) fn invalid(field: &str) -> Failure {
    Refusal::new(ErrorCode::ValidationFailed)
        .with("field", field)
        .into()
}

/// The length as clients count it.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Whether a text is one line that can be seen, and does not turn the direction of
/// what is written around it.
pub(crate) fn is_visible_line(text: &str) -> bool {
    let is_forbidden = |character: char| {
        character.is_control()
            || matches!(character, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    !text.contains(is_forbidden) && text.contains(|character| !is_invisible(character))
}

/// Whether a character draws nothing: spaces, the format characters of Unicode (`Cf`)
/// and the Hangul fillers.
const fn is_invisible(character: char) -> bool {
    character.is_whitespace()
        || matches!(character,
            '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{890}'..='\u{891}' | '\u{8e2}'
            | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' | '\u{110cd}'
            | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}'
            | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::trimmed(Some("  Al  "), Some("Al"))]
    #[case::none(None, None)]
    #[case::blank(Some("   "), None)]
    #[case::the_longest(
        Some("12345678901234567890123456789012"),
        Some("12345678901234567890123456789012")
    )]
    #[case::joined_emoji(Some("👩\u{200d}🚀"), Some("👩\u{200d}🚀"))]
    #[case::a_script_with_joiners(Some("می\u{200c}خواهم"), Some("می\u{200c}خواهم"))]
    fn a_nickname_is_stored_trimmed(#[case] sent: Option<&str>, #[case] expected: Option<&str>) {
        assert_eq!(nickname(sent).unwrap().as_deref(), expected);
    }

    #[rstest]
    #[case::long("123456789012345678901234567890123")]
    #[case::two_lines("a\nb")]
    #[case::a_paragraph("a\u{2029}b")]
    #[case::backwards("a\u{202e}b")]
    #[case::isolated("a\u{2066}b")]
    #[case::invisible("\u{200b}\u{200d}")]
    #[case::a_filler("\u{3164}")]
    fn a_nickname_that_hides_something_is_refused(#[case] sent: &str) {
        assert!(nickname(Some(sent)).is_err());
        assert!(owner_title(Some(sent)).is_err());
    }

    #[test]
    fn a_blank_owner_title_is_no_title_and_no_reset() {
        assert!(owner_title(Some("  ")).is_err());
        assert_eq!(owner_title(None).unwrap(), None);
    }

    #[test]
    fn a_length_is_counted_as_clients_do() {
        assert!(nickname(Some(&"🚀".repeat(16))).is_ok());
        assert!(nickname(Some(&"🚀".repeat(17))).is_err());
    }
}
