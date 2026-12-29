//! Cutting texts to what the server takes.

/// The start of a text that has at most this many units of UTF-16, as the server counts.
pub(crate) fn cut(text: &str, longest: usize) -> String {
    let mut length = 0;
    let fits = text.chars().take_while(|letter| {
        length += letter.len_utf16();
        length <= longest
    });

    fits.collect::<String>().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("abcdef", 3, "abc")]
    #[case("abc", 3, "abc")]
    #[case("🎮🎮🎮", 5, "🎮🎮")]
    #[case("ab cd", 3, "ab")]
    #[case(" ", 3, "")]
    fn letters_stay_whole(#[case] text: &str, #[case] longest: usize, #[case] expected: &str) {
        assert_eq!(cut(text, longest), expected);
    }
}
