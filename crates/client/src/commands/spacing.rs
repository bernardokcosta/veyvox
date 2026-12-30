//! The spaces around the values of a command.
//!
//! Every value is drawn in a box, but over the text of the field, which cannot be moved to
//! make room for it. So the room is written into the draft, as wider spaces. To whoever reads
//! a command they are spaces like any other.

use veyvox_protocol::commands::{Command, CommandOption};

use super::{blanks, frames, head, is_blank};

/// Between the command and its first value.
pub(super) const HEAD_GAP: &str = "\u{2003}";
/// Between two values.
pub(super) const SEPARATOR: &str = "\u{2003}\u{2002}";
/// The part of [`VALUE_GAP`] that belongs to the name.
pub(super) const THIN: char = '\u{2009}';
/// Between a colon and the value.
pub(super) const VALUE_GAP: &str = "\u{2009}\u{2002}";

/// Spaces that are replaced.
struct Edit {
    start: usize,
    end: usize,
    insert: String,
    /// Where the caret goes in `insert` if it was in there. `None` leaves the spaces alone
    /// then, because somebody is writing there.
    caret: Option<usize>,
}

/// Writes the right spaces around every value of a draft of `command`, and moves the caret
/// with them. The spaces inside a value stay, and so do line breaks.
#[must_use]
pub fn space(draft: &str, command: &Command, caret: usize) -> (String, usize) {
    let frames = frames(draft, command, &[], None);
    let Some(head) = head(draft, command, false) else {
        return (draft.to_owned(), caret);
    };
    let mut edits = Vec::new();
    let mut done_until = 0;
    for (index, frame) in frames.iter().enumerate() {
        let start = draft[..frame.name].trim_end_matches(is_blank).len();
        let is_first_of_line = draft[..start].ends_with('\n');
        if frame.name > done_until && !is_first_of_line {
            let is_first = start == head.end;
            edits.push(Edit {
                start,
                end: frame.name,
                insert: if is_first { HEAD_GAP } else { SEPARATOR }.to_owned(),
                caret: None,
            });
        }

        let start = frame.colon + 1;
        let end = start + blanks(&draft[start..]);
        if draft[end..].starts_with('\n') {
            continue;
        }
        let is_empty = frames.get(index + 1).is_some_and(|next| next.name == end);
        let separator = if is_empty { SEPARATOR } else { "" };
        edits.push(Edit {
            start,
            end,
            insert: format!("{VALUE_GAP}{separator}"),
            caret: Some(VALUE_GAP.len()),
        });
        if is_empty {
            done_until = end;
        }
    }
    apply(draft, edits, caret)
}

fn apply(draft: &str, edits: Vec<Edit>, caret: usize) -> (String, usize) {
    let mut spaced = String::with_capacity(draft.len());
    let mut copied = 0;
    let mut moved = None;
    for edit in edits {
        let is_inside = match edit.caret {
            None => edit.start < caret && caret <= edit.end,
            Some(_) => edit.start <= caret && caret <= edit.end,
        };
        if is_inside && edit.caret.is_none() {
            continue;
        }
        if moved.is_none() && caret < edit.start {
            moved = Some(spaced.len() + caret - copied);
        }
        spaced.push_str(&draft[copied..edit.start]);
        if let Some(at) = edit.caret.filter(|_| is_inside) {
            moved = Some(spaced.len() + at);
        }
        spaced.push_str(&edit.insert);
        copied = edit.end;
    }
    let moved = moved.unwrap_or(spaced.len() + caret.saturating_sub(copied));
    spaced.push_str(&draft[copied..]);
    (spaced, moved)
}

/// The draft of a command that was picked from the list, with a place for every value it
/// needs, and where the caret goes: into the first of them.
#[must_use]
pub fn begun(command: &Command, path: &[String], options: &[CommandOption]) -> (String, usize) {
    let mut draft = format!("/{}", command.name);
    for step in path {
        draft.push(' ');
        draft.push_str(step);
    }
    for option in options.iter().filter(|option| option.required) {
        draft.push(' ');
        draft.push_str(&option.name);
        draft.push(':');
    }
    if !options.iter().any(|option| option.required) {
        draft.push(' ');
        let end = draft.len();
        return (draft, end);
    }

    let (draft, end) = space(&draft, command, draft.len());
    let first = frames(&draft, command, &[], None).first().copied();
    let caret = first.map_or(end, |frame| frame.colon + 1 + VALUE_GAP.len());
    (draft, caret)
}
