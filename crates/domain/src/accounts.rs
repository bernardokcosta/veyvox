//! What accounts can be called and look like.

/// The shortest name.
pub const NAME_MIN: usize = 3;
/// The longest name.
pub const NAME_MAX: usize = 32;

/// The longest name an account shows, in UTF-16 units like every length here.
pub const DISPLAY_NAME_MAX: usize = 32;
/// The most an account says about itself.
pub const BIO_MAX: usize = 190;
/// The most somebody writes next to their status.
pub const CUSTOM_STATUS_MAX: usize = 128;
/// The longest name of something somebody is doing.
pub const ACTIVITY_NAME_MAX: usize = 128;

/// Bots somebody can have at once.
pub const BOTS_MAX: usize = 10;
/// Tokens a bot can have at once.
pub const BOT_TOKENS_MAX: usize = 5;
/// The longest name of a token.
pub const BOT_TOKEN_NAME_MAX: usize = 32;

/// The shortest password somebody can choose.
pub const PASSWORD_MIN: usize = 8;

/// Colours an account or a space can have instead of a picture.
pub const AVATAR_COLORS: &[&str] = &["mint", "sky", "lavender", "coral", "rose", "teal", "amber"];

/// Whether this is a colour like `#7c6cf6`.
#[must_use]
pub fn is_color(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|digits| {
        digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
    })
}

/// What is wrong with a wanted name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    /// Too short or too long.
    Length,
    /// Something else than `a-z`, `0-9` and `_`.
    Characters,
}

/// The name as it is stored. Also what somebody signs in with, where older names
/// of other forms still work.
#[must_use]
pub fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The stored form of a name for a new account.
///
/// # Errors
///
/// Fails for a name that nobody can sign up with.
pub fn check_name(name: &str) -> Result<String, NameProblem> {
    let name = normalize_name(name);

    if !(NAME_MIN..=NAME_MAX).contains(&name.encode_utf16().count()) {
        return Err(NameProblem::Length);
    }
    if !name
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(NameProblem::Characters);
    }
    Ok(name)
}

/// Whether a password is long enough for a new account.
#[must_use]
pub fn is_long_enough(password: &str) -> bool {
    password.encode_utf16().count() >= PASSWORD_MIN
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::trimmed_and_lowercased("  Alice_1 ", Ok("alice_1"))]
    #[case::shortest("abc", Ok("abc"))]
    #[case::too_short("ab", Err(NameProblem::Length))]
    #[case::too_long("a23456789012345678901234567890123", Err(NameProblem::Length))]
    #[case::another_server("alice@example.com", Err(NameProblem::Characters))]
    #[case::letters_of_other_alphabets("аlice", Err(NameProblem::Characters))]
    fn only_plain_names_can_be_signed_up_with(
        #[case] name: &str,
        #[case] expected: Result<&str, NameProblem>,
    ) {
        assert_eq!(check_name(name), expected.map(str::to_owned));
    }

    #[rstest]
    #[case("#7c6CF6", true)]
    #[case("7c6cf6", false)]
    #[case("#7c6cf", false)]
    #[case("#7c6cfg", false)]
    #[case("#7c6cé", false)]
    fn a_color_has_six_hexadecimal_digits(#[case] text: &str, #[case] expected: bool) {
        assert_eq!(is_color(text), expected);
    }

    #[test]
    fn a_password_has_eight_characters() {
        assert!(is_long_enough(&"é".repeat(PASSWORD_MIN)));
        assert!(!is_long_enough(&"é".repeat(PASSWORD_MIN - 1)));
    }
}
