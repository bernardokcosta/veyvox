//! Pages, and elements in the middle of a script.

use super::{
    Ink, Kind, Reader,
    languages::Language,
    lexer::{Rules, State, has, upcoming},
};

fn is_name(sign: char) -> bool {
    sign.is_alphanumeric() || matches!(sign, '-' | '_' | ':' | '.')
}

pub(super) fn read(reader: &mut Reader<'_>, ink: &mut Ink) {
    while !reader.rest().is_empty() {
        reader.take(|it| it != '<' && it != '&');
        ink.until(reader.at, Kind::Plain);
        if reader.rest().is_empty() {
            return;
        }
        if read_aside(reader, ink) || read_sign(reader, ink) {
            continue;
        }
        let Some(tag) = read_tag(None, reader, ink) else {
            reader.skip();
            ink.until(reader.at, Kind::Plain);
            continue;
        };
        // What is in these is another language.
        let inside = match (tag.name, tag.is_open) {
            ("style", true) => Language::of("css"),
            ("script", true) => Language::of("js"),
            _ => None,
        };
        let end = reader.rest().find(&format!("</{}", tag.name));
        if let (Some(inside), Some(end)) = (inside, end) {
            let end = reader.at + end;
            inside.read(&mut reader.within(end), ink);
            reader.at = end;
        }
    }
}

/// Comments, and what a page says about itself.
fn read_aside(reader: &mut Reader<'_>, ink: &mut Ink) -> bool {
    let kinds = [
        ("<!--", "-->", Kind::Comment),
        ("<![CDATA[", "]]>", Kind::Comment),
        ("<?", "?>", Kind::Comment),
        ("<!", ">", Kind::Mark),
    ];
    let rest = reader.rest();
    let Some((_, close, kind)) = kinds.into_iter().find(|(open, ..)| rest.starts_with(open)) else {
        return false;
    };
    let Some(end) = reader.after(close) else {
        return false;
    };
    reader.at = end;
    ink.until(end, kind);
    true
}

/// A sign that is written with letters, such as `&amp;`.
fn read_sign(reader: &mut Reader<'_>, ink: &mut Ink) -> bool {
    let mut it = reader.clone();
    if !it.eat("&") {
        return false;
    }
    let name = it.take(|sign| sign.is_ascii_alphanumeric() || sign == '#');
    let is_one = !name.is_empty() && it.eat(";");
    if is_one {
        reader.at = it.at;
        ink.until(it.at, Kind::Mark);
    }
    is_one
}

struct Tag<'a> {
    name: &'a str,
    /// Something of it follows.
    is_open: bool,
    is_end: bool,
}

/// A tag from `<` to `>`. In a script `rules` read what is in its brackets.
fn read_tag<'a>(rules: Option<&Rules>, reader: &mut Reader<'a>, ink: &mut Ink) -> Option<Tag<'a>> {
    let mut it = reader.clone();
    if !it.eat("<") {
        return None;
    }
    let is_end = it.eat("/");
    let named = it.at;
    let name = it.take(is_name);
    // Only a script has tags without a name.
    let is_nameless = rules.is_some() && name.is_empty() && it.rest().starts_with('>');
    if !is_nameless && !name.starts_with(char::is_alphabetic) {
        return None;
    }
    ink.until(named, Kind::Mark);
    let is_component =
        rules.is_some() && (name.starts_with(char::is_uppercase) || name.contains('.'));
    let kind = if is_component {
        Kind::Constant
    } else {
        Kind::Property
    };
    ink.until(it.at, kind);
    let mut is_empty = false;
    ink.on(Kind::Property, |ink| {
        while let Some(sign) = it.next() {
            match sign {
                '>' => {
                    it.skip();
                    ink.until(it.at, Kind::Mark);
                    break;
                }
                '/' | '=' => {
                    is_empty = sign == '/';
                    it.skip();
                    ink.until(it.at, Kind::Mark);
                    if sign == '=' && rules.is_none() {
                        it.take(char::is_whitespace);
                        it.take(|sign| !sign.is_whitespace() && !matches!(sign, '"' | '\'' | '>'));
                        ink.until(it.at, Kind::Text);
                    }
                }
                '"' | '\'' => {
                    it.skip();
                    ink.until(it.at, Kind::Mark);
                    it.take(|other| other != sign);
                    ink.until(it.at, Kind::Text);
                    it.skip();
                    ink.until(it.at, Kind::Mark);
                }
                '{' if rules.is_some() => {
                    it.skip();
                    ink.until(it.at, Kind::Mark);
                    let end = it.closing('{', '}').unwrap_or(it.text.len());
                    if let Some(rules) = rules {
                        rules.read(&mut it.within(end), ink);
                    }
                    it.at = end;
                    it.skip();
                    ink.until(it.at, Kind::Mark);
                }
                sign if is_name(sign) => {
                    it.take(is_name);
                    ink.until(it.at, Kind::Constant);
                }
                _ => {
                    it.skip();
                    ink.until(it.at, Kind::Plain);
                }
            }
        }
    });
    reader.at = it.at;
    Some(Tag {
        name,
        is_open: !is_empty && !is_end,
        is_end,
    })
}

/// An element where a script can have a value.
pub(super) fn read_element(
    rules: &Rules,
    reader: &mut Reader<'_>,
    ink: &mut Ink,
    state: &State<'_>,
) -> bool {
    let mut inside = reader.clone();
    if !inside.eat("<") {
        return false;
    }
    let is_end = inside.rest().starts_with('/');
    let can_be = state.last.is_empty()
        || has("return default", state.last)
        || state
            .last
            .ends_with(['(', ',', '=', '?', ':', '&', '|', '>', '{', '}', ';']);
    let is_tag = if is_end {
        state.tags.get() > 0
    } else {
        // `a <b` compares.
        !upcoming(&inside).is_some_and(char::is_whitespace) && (state.tags.get() > 0 || can_be)
    };
    if !is_tag {
        return false;
    }
    let Some(tag) = read_tag(Some(rules), reader, ink) else {
        return false;
    };
    if tag.is_end {
        state.tags.set(state.tags.get().saturating_sub(1));
    } else if tag.is_open {
        state.tags.set(state.tags.get() + 1);
    }
    true
}
