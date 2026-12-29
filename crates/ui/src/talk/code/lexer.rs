//! Reads the languages that are written with words, signs and brackets, by a table of each.

use super::{Ink, Kind, Reader};

/// How deep texts with code inside are followed.
const DEEPEST: usize = 8;

/// What a language has. The lists have a space between their words.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rules {
    pub(super) line_comments: &'static [&'static str],
    pub(super) block_comment: Option<(&'static str, &'static str)>,
    pub(super) quotes: &'static [Quote],
    pub(super) keywords: &'static str,
    /// Words that are only keywords in front of another word.
    pub(super) soft_keywords: &'static str,
    pub(super) constants: &'static str,
    /// Types and functions that come with the language.
    pub(super) builtins: &'static str,
    /// Words that do what a sign does elsewhere.
    pub(super) word_signs: &'static str,
    /// Signs that would be taken for marks.
    pub(super) signs: &'static str,
    /// Signs that only separate. Any other calculates.
    pub(super) marks: &'static str,
    /// After these comes the name of a type.
    pub(super) types_after: &'static str,
    /// After these comes the name of a function.
    pub(super) functions_after: &'static str,
    pub(super) capitals: Capitals,
    pub(super) is_calling: bool,
    pub(super) ignores_case: bool,
    /// Reads what only this language has. Says whether it did.
    pub(super) own: fn(&mut Reader<'_>, &mut Ink, &State<'_>) -> bool,
    /// What a word is that only this language sees.
    pub(super) word: fn(&str, &Reader<'_>, &State<'_>) -> Option<Kind>,
}

/// What words with capital letters are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Capitals {
    Nothing,
    /// `LIKE_THIS`.
    Constants,
    /// `Like` this too.
    Types,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Quote {
    pub(super) open: &'static str,
    pub(super) close: &'static str,
    pub(super) has_escapes: bool,
    pub(super) has_lines: bool,
    /// Between these is code.
    pub(super) hole: Option<(&'static str, char, char)>,
}

impl Quote {
    pub(super) const fn plain(sign: &'static str) -> Self {
        Self {
            open: sign,
            close: sign,
            has_escapes: true,
            has_lines: false,
            hole: None,
        }
    }

    pub(super) const fn raw(sign: &'static str) -> Self {
        Self {
            has_escapes: false,
            has_lines: true,
            ..Self::plain(sign)
        }
    }

    pub(super) const fn long(sign: &'static str) -> Self {
        Self {
            has_lines: true,
            ..Self::plain(sign)
        }
    }

    pub(super) const fn with_hole(self, open: &'static str, inner: char, close: char) -> Self {
        Self {
            hole: Some((open, inner, close)),
            ..self
        }
    }

    /// Where it ends, for a reader behind its beginning.
    fn end(self, reader: &Reader<'_>) -> Option<usize> {
        let mut it = reader.clone();
        while let Some(sign) = it.next() {
            if it.rest().starts_with(self.close) {
                return Some(it.at);
            }
            if let Some((open, inner, close)) = self.hole
                && it.eat(open)
            {
                it.at = it.closing(inner, close)?;
                continue;
            }
            if sign == '\\' && self.has_escapes {
                it.skip();
            } else if sign == '\n' && !self.has_lines {
                return None;
            }
            it.skip();
        }
        None
    }

    /// Reads one that begins here. Says whether there is one.
    pub(super) fn read(self, rules: &Rules, reader: &mut Reader<'_>, ink: &mut Ink) -> bool {
        let mut it = reader.clone();
        if !it.eat(self.open) {
            return false;
        }
        let Some(end) = self.end(&it) else {
            return false;
        };
        if let Some((open, inner, close)) = self.hole
            && ink.depth < DEEPEST
        {
            while let Some(hole) = it.within(end).after(open) {
                it.at = hole;
                let Some(closed) = it.closing(inner, close) else {
                    break;
                };
                ink.until(hole - open.len(), Kind::Text);
                ink.until(hole, Kind::Mark);
                ink.depth += 1;
                rules.read(&mut it.within(closed), ink);
                ink.depth -= 1;
                it.at = closed + close.len_utf8();
                ink.until(it.at, Kind::Mark);
            }
        }
        reader.at = end + self.close.len();
        ink.until(reader.at, Kind::Text);
        true
    }
}

/// What came before.
#[derive(Debug, Default)]
pub(super) struct State<'a> {
    /// The last word or sign.
    pub(super) last: &'a str,
    /// Tags that are open.
    pub(super) tags: std::cell::Cell<usize>,
}

pub(super) fn has(list: &str, word: &str) -> bool {
    !word.is_empty() && list.split(' ').any(|it| it == word)
}

pub(super) fn is_word(sign: char) -> bool {
    sign.is_alphanumeric() || sign == '_' || sign == '$'
}

/// The sign that comes after spaces.
pub(super) fn upcoming(reader: &Reader<'_>) -> Option<char> {
    reader.rest().chars().find(|it| !it.is_whitespace())
}

impl Rules {
    pub(super) fn read(&self, reader: &mut Reader<'_>, ink: &mut Ink) {
        let mut state = State::default();
        loop {
            reader.take(char::is_whitespace);
            ink.until(reader.at, Kind::Plain);
            let start = reader.at;
            let Some(sign) = reader.next() else {
                return;
            };
            if self.read_comment(reader, ink) {
                continue;
            }
            let is_done = (self.own)(reader, ink, &state)
                || self.quotes.iter().any(|it| it.read(self, reader, ink));
            if !is_done {
                let is_number = sign.is_ascii_digit()
                    || sign == '.'
                        && reader.rest()[1..].starts_with(|it: char| it.is_ascii_digit());
                let kind = if is_number {
                    take_number(reader);
                    Kind::Constant
                } else if is_word(sign) {
                    let word = reader.take(is_word);
                    self.kind_of(word, reader, &state)
                } else {
                    self.take_sign(reader)
                };
                ink.until(reader.at, kind);
            }
            state.last = reader.text.get(start..reader.at).unwrap_or_default();
        }
    }

    fn read_comment(&self, reader: &mut Reader<'_>, ink: &mut Ink) -> bool {
        let rest = reader.rest();
        let end = if self.line_comments.iter().any(|it| rest.starts_with(it)) {
            reader.end_of_line()
        } else if let Some((open, close)) = self.block_comment
            && rest.starts_with(open)
        {
            let mut inside = reader.clone();
            inside.at += open.len();
            inside.after(close).unwrap_or(reader.text.len())
        } else {
            return false;
        };
        reader.at = end;
        ink.until(end, Kind::Comment);
        true
    }

    fn kind_of(&self, word: &str, reader: &Reader<'_>, state: &State<'_>) -> Kind {
        let small;
        let known = if self.ignores_case {
            small = word.to_ascii_lowercase();
            &small
        } else {
            word
        };
        let is_call = || self.is_calling && upcoming(reader) == Some('(');
        if let Some(kind) = (self.word)(word, reader, state) {
            kind
        } else if has(self.keywords, known) || self.is_soft_keyword(known, reader) {
            Kind::Keyword
        } else if has(self.word_signs, known) || has(self.functions_after, state.last) {
            Kind::Function
        } else if has(self.constants, known) || has(self.types_after, state.last) {
            Kind::Constant
        } else if self.capitals == Capitals::Types && word.starts_with(char::is_uppercase) {
            Kind::Constant
        } else if is_call() {
            Kind::Function
        } else if has(self.builtins, known) {
            Kind::Text
        } else if self.capitals != Capitals::Nothing && is_shouted(word) {
            Kind::Constant
        } else {
            Kind::Plain
        }
    }

    fn is_soft_keyword(&self, word: &str, reader: &Reader<'_>) -> bool {
        let is_followed = |next: char| {
            is_word(next)
                || matches!(next, '"' | '\'' | '{' | '[' | '#' | '*')
                || (next == '(' && word == "async")
        };
        has(self.soft_keywords, word) && upcoming(reader).is_none_or(is_followed)
    }

    fn take_sign(&self, reader: &mut Reader<'_>) -> Kind {
        let rest = reader.rest();
        let of = |list: &'static str| {
            let mut found = list.split(' ').filter(|it| !it.is_empty());
            found.find(|it| rest.starts_with(it))
        };
        if let Some(sign) = of(self.signs) {
            reader.at += sign.len();
            return Kind::Function;
        }
        if let Some(mark) = of(self.marks) {
            reader.at += mark.len();
            return Kind::Mark;
        }
        let is_sign = reader.next().is_some_and(|it| it.is_ascii_punctuation());
        reader.skip();
        if is_sign && !rest.starts_with(['\\', '`', '"', '\'', '#', '@', '$']) {
            Kind::Function
        } else {
            Kind::Plain
        }
    }
}

/// Such as `LIMIT` and `T`.
pub(super) fn is_shouted(word: &str) -> bool {
    word.starts_with(|it: char| it.is_ascii_uppercase())
        && word
            .chars()
            .all(|it| it.is_ascii_uppercase() || it.is_ascii_digit() || it == '_')
}

/// Such as `1_000`, `0xFFUL` and `1.5e-3`.
pub(super) fn take_number(reader: &mut Reader<'_>) {
    let is_based = ["0x", "0X", "0b", "0B", "0o"]
        .iter()
        .any(|it| reader.rest().starts_with(it));
    if is_based {
        reader.take(|it| it.is_ascii_alphanumeric() || it == '_');
        return;
    }
    let digits = |reader: &mut Reader<'_>| {
        reader.take(|it| it.is_ascii_digit() || it == '_');
    };
    digits(reader);
    let mut fraction = reader.clone();
    if fraction.eat(".") && fraction.next().is_some_and(|it| it.is_ascii_digit()) {
        *reader = fraction;
        digits(reader);
    }
    let mut exponent = reader.clone();
    if exponent.eat("e") || exponent.eat("E") {
        let _ = exponent.eat("-") || exponent.eat("+");
        if exponent.next().is_some_and(|it| it.is_ascii_digit()) {
            *reader = exponent;
            digits(reader);
        }
    }
    reader.take(|it| it.is_ascii_alphanumeric() || it == '_');
}
