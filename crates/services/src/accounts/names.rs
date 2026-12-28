//! Which names can be signed up with.

use veyvox_protocol::ErrorCode;

use crate::Refusal;

const MIN: usize = 3;
const MAX: usize = 32;

/// What is wrong with a wanted name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    /// Too short or too long.
    Length,
    /// Something else than `a-z`, `0-9` and `_`.
    Characters,
}

impl From<NameProblem> for Refusal {
    fn from(problem: NameProblem) -> Self {
        match problem {
            NameProblem::Length => Self::new(ErrorCode::UsernameLengthInvalid)
                .with("min", MIN)
                .with("max", MAX),
            NameProblem::Characters => Self::new(ErrorCode::UsernameCharactersInvalid),
        }
    }
}

/// The name as it is stored. Also what somebody signs in with, where older names
/// of other forms still work.
#[must_use]
pub(crate) fn normalize(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The stored form of a name for a new account.
pub(crate) fn check(name: &str) -> Result<String, NameProblem> {
    let name = normalize(name);

    if !(MIN..=MAX).contains(&name.encode_utf16().count()) {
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
    fn check_accepts_only_plain_names(
        #[case] name: &str,
        #[case] expected: Result<&str, NameProblem>,
    ) {
        assert_eq!(check(name), expected.map(str::to_owned));
    }
}
