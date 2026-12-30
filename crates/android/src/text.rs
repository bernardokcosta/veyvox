//! What the keyboard of the screen and the page know of the text that somebody writes.
//!
//! The keyboard has a copy of the text and changes that at once: it cannot wait for the page.
//! What it made of it comes here a moment later, and is the truth unless the page changed the
//! text itself meanwhile. Then a new round begins, and what the keyboard still says about the
//! one before counts no more.

use std::ops::Range;

/// A text with what is selected in it, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    pub(crate) text: String,
    pub(crate) selection: Range<usize>,
}

impl Written {
    /// `selection` is as Java counts.
    fn from_java(text: String, selection: (usize, usize)) -> Self {
        let start = bytes(&text, selection.0.min(selection.1));
        let end = bytes(&text, selection.0.max(selection.1));
        Self {
            text,
            selection: start..end,
        }
    }

    /// What is selected, as Java counts.
    pub(crate) fn for_java(&self) -> (usize, usize) {
        (
            units(&self.text, self.selection.start),
            units(&self.text, self.selection.end),
        )
    }
}

/// How many bytes this many units of UTF-16 are. A place inside of a letter is before it.
fn bytes(text: &str, units: usize) -> usize {
    let mut left = units;
    for (at, letter) in text.char_indices() {
        if left < letter.len_utf16() {
            return at;
        }
        left -= letter.len_utf16();
    }
    text.len()
}

/// How many units of UTF-16 this many bytes are.
fn units(text: &str, bytes: usize) -> usize {
    let before = text.char_indices().take_while(|(at, _)| *at < bytes);
    before.map(|(_, letter)| letter.len_utf16()).sum()
}

/// The text of one field after the other. `Field` is whatever makes one another one.
#[derive(Debug)]
pub(crate) struct Exchange<Field> {
    round: i32,
    /// What both know.
    now: Option<(Field, Written)>,
}

impl<Field> Default for Exchange<Field> {
    fn default() -> Self {
        Self {
            round: 0,
            now: None,
        }
    }
}

impl<Field: PartialEq> Exchange<Field> {
    /// The page has this at the moment. Answers with the number of a new round if the keyboard
    /// has to learn of it.
    pub(crate) fn page_has(&mut self, now: Option<(Field, Written)>) -> Option<i32> {
        if self.now == now {
            return None;
        }
        self.now = now;
        self.round = self.round.wrapping_add(1);
        Some(self.round)
    }

    /// The keyboard made this of it. `None` if it does not count any more.
    pub(crate) fn keyboard_has(
        &mut self,
        round: i32,
        text: String,
        selection: (usize, usize),
    ) -> Option<Written> {
        let (_, now) = self.now.as_mut().filter(|_| round == self.round)?;
        *now = Written::from_java(text, selection);
        Some(now.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &str, selection: Range<usize>) -> Written {
        Written {
            text: text.to_owned(),
            selection,
        }
    }

    #[test]
    fn places_are_counted_as_java_does_it_and_back() {
        // One unit, two bytes; two units, four bytes.
        let said = Written::from_java("é😀a".to_owned(), (1, 3));

        assert_eq!(said, written("é😀a", 2..6));
        assert_eq!(said.for_java(), (1, 3));
    }

    #[test]
    fn a_place_inside_of_a_letter_or_after_the_text_is_moved() {
        assert_eq!(Written::from_java("😀".to_owned(), (1, 9)).selection, 0..4);
        assert_eq!(Written::from_java("ab".to_owned(), (2, 1)).selection, 1..2);
    }

    #[test]
    fn what_the_keyboard_wrote_is_not_told_to_it() {
        let mut exchange = Exchange::default();
        let round = exchange.page_has(Some((1, written("", 0..0)))).unwrap();

        let said = exchange.keyboard_has(round, "a".to_owned(), (1, 1));
        assert_eq!(said, Some(written("a", 1..1)));
        assert_eq!(exchange.page_has(Some((1, written("a", 1..1)))), None);
    }

    #[test]
    fn what_the_keyboard_says_after_the_page_changed_the_text_does_not_count() {
        let mut exchange = Exchange::default();
        let first = exchange.page_has(Some((1, written("hi", 2..2)))).unwrap();
        // It was sent.
        let next = exchange.page_has(Some((1, written("", 0..0)))).unwrap();

        assert_ne!(first, next);
        assert_eq!(exchange.keyboard_has(first, "hi!".to_owned(), (3, 3)), None);
        assert!(
            exchange
                .keyboard_has(next, "x".to_owned(), (1, 1))
                .is_some()
        );
    }

    #[test]
    fn another_field_with_the_same_text_begins_anew() {
        let mut exchange = Exchange::default();
        exchange.page_has(Some((1, written("", 0..0))));

        assert!(exchange.page_has(Some((2, written("", 0..0)))).is_some());
        assert!(exchange.page_has(None).is_some());
        assert_eq!(exchange.page_has(None), None);
    }
}
