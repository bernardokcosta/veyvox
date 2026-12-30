//! What a text field was before, so that somebody can go back to it.

use std::ops::Range;

/// How many steps are kept.
const MOST: usize = 100;

/// A text field at one time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Moment {
    pub(crate) text: String,
    /// In bytes of the text.
    pub(crate) selection: Range<usize>,
}

/// What was done with a text. The same thing over and over at the same place is one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Typed,
    Erased,
    Other,
}

impl Step {
    fn of(before: &Moment, now: &Moment) -> Self {
        if !before.selection.is_empty() {
            return Self::Other;
        }
        let (long, short, step) = if now.text.len() > before.text.len() {
            (now, before, Self::Typed)
        } else {
            (before, now, Self::Erased)
        };
        let changed = long.text.len() - short.text.len();
        let start = short.selection.start;
        let one = long.text.get(start..start + changed);
        match one.map(|one| one.chars().count()) {
            Some(1) => step,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct History {
    before: Vec<Moment>,
    after: Vec<Moment>,
    /// What was done last, and what that led to.
    last: Option<(Step, Moment)>,
}

impl History {
    /// Whoever wrote something else into the field in between began anew.
    fn follow(&mut self, now: &Moment) {
        let is_known = self
            .last
            .as_ref()
            .is_some_and(|(_, last)| last.text == now.text);
        if !is_known {
            *self = Self::default();
        }
    }

    /// Somebody changed the text.
    pub(crate) fn add(&mut self, before: Moment, now: Moment) {
        if before.text == now.text {
            return;
        }
        self.follow(&before);
        let step = Step::of(&before, &now);
        let goes_on = step != Step::Other
            && self
                .last
                .as_ref()
                .is_some_and(|(last, moment)| *last == step && moment.selection == before.selection);
        if !goes_on {
            if self.before.len() == MOST {
                self.before.remove(0);
            }
            self.before.push(before);
        }
        self.after.clear();
        self.last = Some((step, now));
    }

    /// What it goes back to from here.
    pub(crate) fn undo(&mut self, now: Moment) -> Option<Moment> {
        self.follow(&now);
        let moment = self.before.pop()?;
        self.after.push(now);
        self.last = Some((Step::Other, moment.clone()));
        Some(moment)
    }

    /// What it was before it went back.
    pub(crate) fn redo(&mut self, now: Moment) -> Option<Moment> {
        self.follow(&now);
        let moment = self.after.pop()?;
        self.before.push(now);
        self.last = Some((Step::Other, moment.clone()));
        Some(moment)
    }

    /// Whether there is something to go back to from here, and something to return to.
    pub(crate) fn has(&self, now: &str) -> (bool, bool) {
        let is_known = matches!(&self.last, Some((_, last)) if last.text == now);
        (
            is_known && !self.before.is_empty(),
            is_known && !self.after.is_empty(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, caret: usize) -> Moment {
        Moment {
            text: text.to_owned(),
            selection: caret..caret,
        }
    }

    /// Writes a text letter by letter behind another one.
    fn typed(history: &mut History, start: &str, text: &str) -> Moment {
        let mut now = at(start, start.len());
        for letter in text.chars() {
            let next = format!("{}{letter}", now.text);
            let next = at(&next, next.len());
            history.add(now, next.clone());
            now = next;
        }
        now
    }

    #[test]
    fn what_was_typed_in_one_go_is_one_step() {
        let mut history = History::default();
        let now = typed(&mut history, "", "héllo");
        assert_eq!(history.undo(now), Some(at("", 0)));
        assert_eq!(history.undo(at("", 0)), None);
        assert_eq!(history.redo(at("", 0)), Some(at("héllo", 6)));
    }

    #[test]
    fn typing_at_another_place_erasing_and_pasting_are_steps_of_their_own() {
        let mut history = History::default();
        let now = typed(&mut history, "", "ab");
        history.add(at("ab", 0), at("xab", 1));
        history.add(at("xab", 3), at("xa", 2));
        history.add(at("xa", 2), at("x", 1));
        history.add(at("x", 1), at("x and more", 10));
        let steps = ["x", "xab", "ab", ""];
        let mut here = at("x and more", 10);
        for step in steps {
            here = history.undo(here).unwrap();
            assert_eq!(here.text, step);
        }
        assert_eq!(history.has(""), (false, true));
        assert_eq!(now.text, "ab");
    }

    #[test]
    fn whoever_goes_on_from_an_earlier_text_cannot_return_to_the_later_one() {
        let mut history = History::default();
        let now = typed(&mut history, "", "ab");
        history.undo(now);
        typed(&mut history, "", "c");
        assert_eq!(history.redo(at("c", 1)), None);
    }

    #[test]
    fn a_text_that_the_page_wrote_begins_anew() {
        let mut history = History::default();
        typed(&mut history, "", "sent");
        assert_eq!(history.has("sent"), (true, false));
        assert_eq!(history.has(""), (false, false));
        assert_eq!(history.undo(at("", 0)), None);
    }

    #[test]
    fn only_so_many_steps_are_kept() {
        let mut history = History::default();
        for step in 0..MOST + 10 {
            history.add(at(&"ab".repeat(step), 0), at(&"ab".repeat(step + 1), 0));
        }
        let mut here = at(&"ab".repeat(MOST + 10), 0);
        let mut steps = 0;
        while let Some(before) = history.undo(here.clone()) {
            (here, steps) = (before, steps + 1);
        }
        assert_eq!(steps, MOST);
    }
}
