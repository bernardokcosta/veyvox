//! Source text in the colours of its language.
//!
//! It knows words, texts, numbers and signs, not what a program means. That is enough to read
//! a message, and it is done anew for each one, so it has to be small and quick.

mod languages;
mod lexer;
mod markup;
mod prose;
mod sheets;
mod yaml;

use dioxus::prelude::*;

use languages::Language;

/// Longer texts are shown as they are.
const LONGEST: usize = 32 * 1024;

/// What a part of a program is. Several things have the same colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Plain,
    Comment,
    /// Also numbers, types and attributes.
    Constant,
    Keyword,
    /// Also tags and macros.
    Property,
    /// Also selectors.
    Text,
    /// What is called. Also operators.
    Function,
    Link,
    Mark,
    /// A mark that matters.
    Loud,
    Strong,
    Soft,
    SoftMark,
}

impl Kind {
    const fn class(self) -> Option<&'static str> {
        Some(match self {
            Self::Plain => return None,
            Self::Comment => "code-comment",
            Self::Constant => "code-constant",
            Self::Keyword => "code-keyword",
            Self::Property => "code-property",
            Self::Text => "code-text",
            Self::Function => "code-function",
            Self::Link => "code-link",
            Self::Mark => "code-mark",
            Self::Loud => "code-loud",
            Self::Strong => "font-bold",
            Self::Soft => "italic",
            Self::SoftMark => "code-mark italic",
        })
    }
}

/// A part of a text, by where it ends. It begins where the one before ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Piece {
    end: usize,
    kind: Kind,
}

/// The parts of a text. `None` for a language that has no colours.
fn pieces(language: &str, text: &str) -> Option<Vec<Piece>> {
    if text.len() > LONGEST {
        return None;
    }
    let mut ink = Ink::default();
    Language::of(language)?.read(&mut Reader::new(text), &mut ink);
    Some(ink.pieces)
}

/// What was read so far.
#[derive(Debug, Default)]
struct Ink {
    pieces: Vec<Piece>,
    /// What plain text is here, such as in a tag.
    base: Option<Kind>,
    /// How many texts it is in, one in the other.
    depth: usize,
}

impl Ink {
    /// Everything up to `end` that has no colour yet gets this one.
    fn until(&mut self, end: usize, kind: Kind) {
        let kind = match (kind, self.base) {
            (Kind::Plain, Some(base)) => base,
            _ => kind,
        };
        let start = self.pieces.last().map_or(0, |last| last.end);
        if end <= start {
            return;
        }
        match self.pieces.last_mut() {
            Some(last) if last.kind == kind => last.end = end,
            _ => self.pieces.push(Piece { end, kind }),
        }
    }

    /// What `read` leaves plain gets another colour.
    fn on(&mut self, base: Kind, read: impl FnOnce(&mut Self)) {
        let before = self.base.replace(base);
        read(self);
        self.base = before;
    }
}

/// A text, and how far it was read.
#[derive(Debug, Clone)]
struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    const fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    /// The same text from here to `end`.
    fn within(&self, end: usize) -> Self {
        Self {
            text: self.text.get(..end).unwrap_or(self.text),
            at: self.at,
        }
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn next(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn before(&self) -> Option<char> {
        self.text.get(..self.at)?.chars().next_back()
    }

    fn begins_line(&self) -> bool {
        let line = self.text.get(..self.at).unwrap_or_default();
        line.chars()
            .rev()
            .take_while(|it| *it != '\n')
            .all(char::is_whitespace)
    }

    /// Goes on by one sign.
    fn skip(&mut self) {
        self.at += self.next().map_or(0, char::len_utf8);
    }

    /// Goes on over everything that `is_part`, and says what it was.
    fn take(&mut self, mut is_part: impl FnMut(char) -> bool) -> &'a str {
        let rest = self.rest();
        let length = rest.find(|it| !is_part(it)).unwrap_or(rest.len());
        self.at += length;
        rest.get(..length).unwrap_or_default()
    }

    /// Goes on if this is what comes.
    fn eat(&mut self, what: &str) -> bool {
        let is_there = self.rest().starts_with(what);
        if is_there {
            self.at += what.len();
        }
        is_there
    }

    /// Where the first `what` ends from here.
    fn after(&self, what: &str) -> Option<usize> {
        Some(self.at + self.rest().find(what)? + what.len())
    }

    /// Where the line ends.
    fn end_of_line(&self) -> usize {
        self.at + self.rest().find('\n').unwrap_or(self.rest().len())
    }

    /// Where the bracket that is open here is closed.
    fn closing(&self, open: char, close: char) -> Option<usize> {
        let mut depth = 0_usize;
        for (at, sign) in self.rest().char_indices() {
            if sign == open {
                depth += 1;
            } else if sign == close {
                if depth == 0 {
                    return Some(self.at + at);
                }
                depth -= 1;
            }
        }
        None
    }
}

/// A block of code in a message.
#[component]
pub(super) fn Code(language: ReadSignal<Option<String>>, text: ReadSignal<String>) -> Element {
    let pieces = use_memo(move || {
        let language = language.read();
        pieces(language.as_deref()?, &text.read())
    });
    if language.read().is_none() {
        return rsx! {
            pre { class: "mt-1 p-3 bg-surface-card border border-tint/[0.06] rounded text-[0.875rem] leading-[1.125rem] font-mono overflow-x-auto whitespace-pre",
                code { {text} }
            }
        };
    }
    let text = text.read();
    let parts = pieces.read().as_deref().map(|pieces| {
        let mut start = 0;
        let parts = pieces.iter().map(|piece| {
            let part = text.get(start..piece.end).unwrap_or_default().to_owned();
            start = piece.end;
            (part, piece.kind.class())
        });
        parts.collect::<Vec<_>>()
    });
    rsx! {
        pre { class: "code-block rounded border border-tint/[0.06] bg-surface-card text-txt-message text-[0.875rem] leading-[1.125rem] font-mono overflow-x-auto whitespace-pre",
            match parts {
                Some(parts) => rsx! {
                    for (part , class) in parts {
                        span { class, {part} }
                    }
                },
                None => rsx! { {text.clone()} },
            }
        }
    }
}

#[cfg(test)]
mod tests;
