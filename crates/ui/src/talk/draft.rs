//! A draft as the field shows it.
//!
//! What is written down has `<@1>` for a mention, as it is sent. The field shows `@name`.
//! Places in either text are bytes from its start.

use std::ops::Range;

use veyvox_domain::{
    ids::UserId,
    mentions::{Part, RoleMention, parts},
};

/// One piece of a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Piece {
    written: String,
    pub(super) shown: String,
    /// A mention that is shown by name. It is changed as a whole.
    is_whole: bool,
    /// Whether it has the colour of a mention.
    pub(super) is_painted: bool,
}

/// A draft in both forms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Shown {
    pub(super) pieces: Vec<Piece>,
    pub(super) text: String,
}

/// Which side of a mention a place inside it goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Start,
    End,
}

impl Shown {
    /// Shows a draft. Mentions of whom `person` and `role` do not know stay as written.
    pub(super) fn new(
        draft: &str,
        person: impl Fn(UserId) -> Option<String>,
        role: impl Fn(RoleMention) -> Option<String>,
    ) -> Self {
        let mut shown = Self::default();
        for part in parts(draft) {
            let (written, name) = match part {
                Part::Text(text) => {
                    shown.add(text, None, false);
                    continue;
                }
                Part::Everyone(word) => {
                    shown.add(word, None, true);
                    continue;
                }
                Part::User(id, written) => (written, person(id)),
                Part::Role(id, written) => (written, role(id)),
            };
            let is_known = name.is_some();
            shown.add(written, name, is_known);
        }
        shown
    }

    fn add(&mut self, written: &str, name: Option<String>, is_painted: bool) {
        let is_whole = name.is_some();
        let shown = name.map_or_else(|| written.to_owned(), |name| format!("@{name}"));
        self.text.push_str(&shown);
        match self.pieces.last_mut() {
            Some(last) if !is_painted && !last.is_painted => {
                last.written.push_str(written);
                last.shown.push_str(&shown);
            }
            _ => self.pieces.push(Piece {
                written: written.to_owned(),
                shown,
                is_whole,
                is_painted,
            }),
        }
    }

    /// Where the mentions are in the text.
    pub(super) fn units(&self) -> Vec<Range<usize>> {
        let mut start = 0;
        let mut units = Vec::new();
        for piece in &self.pieces {
            let end = start + piece.shown.len();
            if piece.is_painted {
                units.push(start..end);
            }
            start = end;
        }
        units
    }

    /// Whether there is a mention at a place in the text.
    pub(super) fn is_mention(&self, place: usize) -> bool {
        self.units().iter().any(|unit| unit.contains(&place))
    }

    /// The draft as it is written down.
    fn written(&self) -> String {
        self.pieces.iter().map(|it| it.written.as_str()).collect()
    }

    /// Where a place in the field is in the draft.
    fn to_written(&self, place: usize, edge: Edge) -> usize {
        let (mut shown, mut written) = (0, 0);
        for piece in &self.pieces {
            let end = shown + piece.shown.len();
            if place < end {
                let into = place - shown;
                return written
                    + match (piece.is_whole && into > 0, edge) {
                        (false, _) => into,
                        (true, Edge::Start) => 0,
                        (true, Edge::End) => piece.written.len(),
                    };
            }
            shown = end;
            written += piece.written.len();
        }
        written
    }

    /// Where the caret is in the draft.
    pub(super) fn to_draft(&self, place: usize) -> usize {
        self.to_written(place, Edge::Start)
    }

    /// Where a place in the draft is in the field. Inside a mention, its start.
    pub(super) fn to_shown(&self, place: usize) -> usize {
        let (mut shown, mut written) = (0, 0);
        for piece in &self.pieces {
            let end = written + piece.written.len();
            if place < end {
                return shown + if piece.is_whole { 0 } else { place - written };
            }
            written = end;
            shown += piece.shown.len();
        }
        shown
    }

    /// Puts `text` in the place of what is selected in the field. Returns the draft, and
    /// where the text ends in it.
    pub(super) fn replace(&self, selected: Range<usize>, text: &str) -> (String, usize) {
        let mut draft = self.written();
        let start = self.to_written(selected.start, Edge::Start);
        let end = self.to_written(selected.end, Edge::End).max(start);
        draft.replace_range(start..end, text);
        (draft, start + text.len())
    }

    /// The field has another text now, and the caret is at `caret`. Returns the draft, and
    /// where the caret is in it.
    pub(super) fn update(&self, next: &str, caret: usize) -> (String, usize) {
        // What is new ends at the caret, so what is before it is the same as it was.
        let new = next.len().saturating_sub(self.text.len());
        let before = caret.saturating_sub(new);
        let same_start = self
            .text
            .char_indices()
            .zip(next.char_indices())
            .take_while(|((_, one), (at, other))| one == other && *at < before)
            .map(|((at, one), _)| at + one.len_utf8())
            .last()
            .unwrap_or(0);
        let same_end: usize = self.text[same_start..]
            .chars()
            .rev()
            .zip(next[same_start..].chars().rev())
            .take_while(|(one, other)| one == other)
            .map(|(one, _)| one.len_utf8())
            .sum();
        let changed = same_start..self.text.len() - same_end;
        self.replace(changed, &next[same_start..next.len() - same_end])
    }
}

/// What is typed after an `@` that starts a word, and where that `@` is. For the list of
/// whom it can mean.
pub(super) fn typed_name(draft: &str, caret: usize) -> Option<(usize, &str)> {
    let before = draft.get(..caret)?;
    let at = before.rfind('@')?;
    let name = &before[at + 1..];
    let is_name = !name.contains(|letter: char| letter.is_whitespace() || letter == '<');
    let starts_word = matches!(before[..at].chars().next_back(), None | Some(' ' | '\n'));
    (is_name && starts_word).then_some((at, name))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn shown(draft: &str) -> Shown {
        let person = |id: UserId| (id.get() == 1).then(|| "Ana Lú".to_owned());
        let role = |_| None;
        Shown::new(draft, person, role)
    }

    #[test]
    fn mentions_are_found_by_their_place() {
        let shown = shown("oi <@1>, <@2>");
        let end = "oi @Ana Lú".len();
        assert_eq!(shown.units(), std::iter::once(3..end).collect::<Vec<_>>());
        assert!(shown.is_mention(3) && !shown.is_mention(end));
    }

    #[test]
    fn a_mention_is_shown_by_name() {
        assert_eq!(shown("oi <@1>, <@2>").text, "oi @Ana Lú, <@2>");
        assert_eq!(shown("`<@1>`").text, "`<@1>`");
        let painted = shown("a @everyone <@1>");
        let painted = painted.pieces.iter().filter(|it| it.is_painted);
        assert_eq!(painted.count(), 2);
    }

    #[rstest]
    #[case::typed("oi <@1>", "oi @Ana Lú!", 11, "oi <@1>!", 8)]
    #[case::before_it("<@1>", "x@Ana Lú", 1, "x<@1>", 1)]
    #[case::deleted_from_it("oi <@1> z", "oi @Ana L z", 9, "oi  z", 3)]
    #[case::same_letters("aa", "aaa", 1, "aaa", 1)]
    #[case::all_gone("oi <@1>", "", 0, "", 0)]
    #[case::wide("ação", "açãos", 7, "açãos", 7)]
    fn what_is_typed_changes_the_draft(
        #[case] draft: &str,
        #[case] next: &str,
        #[case] caret: usize,
        #[case] expected: &str,
        #[case] expected_caret: usize,
    ) {
        let (draft, caret) = shown(draft).update(next, caret);
        assert_eq!((draft.as_str(), caret), (expected, expected_caret));
    }

    #[test]
    fn places_go_from_one_text_to_the_other() {
        let shown = shown("oi <@1> z");
        assert_eq!(shown.to_shown(7), "oi @Ana Lú".len());
        assert_eq!(shown.to_shown(5), 3);
        assert_eq!(shown.replace(3..3, "😀").0, "oi 😀<@1> z");
    }

    #[rstest]
    #[case("@", 1, Some((0, "")))]
    #[case("oi @an", 6, Some((3, "an")))]
    #[case("oi @an", 5, Some((3, "a")))]
    #[case("mail@an", 7, None)]
    #[case("@an a", 5, None)]
    #[case("<@1>", 4, None)]
    fn a_name_is_being_typed(
        #[case] draft: &str,
        #[case] caret: usize,
        #[case] expected: Option<(usize, &str)>,
    ) {
        assert_eq!(typed_name(draft, caret), expected);
    }
}
