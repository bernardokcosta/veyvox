//! Which parts of a text somebody looked for.

/// `text` in parts, and whether each of them is `wanted`. Upper and lower case are the same.
pub(crate) fn marked(text: &str, wanted: &str) -> Vec<(String, bool)> {
    let wanted: Vec<char> = wanted.trim().chars().map(lower).collect();
    if wanted.is_empty() {
        return vec![(text.to_owned(), false)];
    }
    let letters: Vec<(usize, char)> = text
        .char_indices()
        .map(|(at, letter)| (at, lower(letter)))
        .collect();
    let byte = |index: usize| letters.get(index).map_or(text.len(), |(at, _)| *at);

    let mut parts = Vec::new();
    let (mut index, mut copied) = (0, 0);
    while index + wanted.len() <= letters.len() {
        let here = letters[index..].iter().map(|(_, letter)| letter);
        if !here.zip(&wanted).all(|(one, other)| one == other) {
            index += 1;
            continue;
        }
        if copied < index {
            parts.push((text[byte(copied)..byte(index)].to_owned(), false));
        }
        copied = index + wanted.len();
        parts.push((text[byte(index)..byte(copied)].to_owned(), true));
        index = copied;
    }
    if copied < letters.len() {
        parts.push((text[byte(copied)..].to_owned(), false));
    }
    parts
}

/// A letter that has two in lower case stays as it is, so that places stay the same.
fn lower(letter: char) -> char {
    let mut lower = letter.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => letter,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::twice("Party and party", "party", "[Party] and [party]")]
    #[case::nothing("Party", "x", "Party")]
    #[case::no_question("Party", "  ", "Party")]
    #[case::other_letters("Ärger über Ä", "ä", "[Ä]rger über [Ä]")]
    #[case::an_emoji("go 🎉 on", "🎉", "go [🎉] on")]
    #[case::next_to_each_other("aaa", "a", "[a][a][a]")]
    #[case::longer_than_the_text("a", "aa", "a")]
    fn what_somebody_looked_for_is_marked(
        #[case] text: &str,
        #[case] wanted: &str,
        #[case] expected: &str,
    ) {
        let parts = marked(text, wanted).into_iter();
        let shown: String = parts
            .map(
                |(part, is_wanted)| {
                    if is_wanted { format!("[{part}]") } else { part }
                },
            )
            .collect();
        assert_eq!(shown, expected);
    }
}
