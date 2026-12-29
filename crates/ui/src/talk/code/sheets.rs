//! Style sheets.

use super::{Ink, Kind, Reader, lexer::is_word};

pub(super) fn read(reader: &mut Reader<'_>, ink: &mut Ink) {
    while let Some(sign) = reader.next() {
        if sign.is_whitespace() {
            reader.take(char::is_whitespace);
            ink.until(reader.at, Kind::Plain);
        } else if read_comment(reader, ink) {
        } else if matches!(sign, '{' | '}' | ';') {
            reader.skip();
            ink.until(reader.at, Kind::Mark);
        } else {
            let rest = reader.rest();
            let length = rest.find(['{', '}', ';']).unwrap_or(rest.len());
            let end = reader.at + length;
            let is_selector = rest.get(length..).is_some_and(|it| it.starts_with('{'));
            let mut part = reader.within(end);
            if sign == '@' {
                part.skip();
                part.take(|it| is_word(it) || it == '-');
                ink.until(part.at, Kind::Constant);
                ink.on(Kind::Constant, |ink| read_condition(&mut part, ink));
            } else if is_selector {
                read_selector(&mut part, ink);
            } else {
                read_declaration(&mut part, ink);
            }
            reader.at = end;
            ink.until(end, Kind::Plain);
        }
    }
}

fn read_comment(reader: &mut Reader<'_>, ink: &mut Ink) -> bool {
    let is_one = reader.rest().starts_with("/*");
    if is_one {
        reader.at = reader.after("*/").unwrap_or(reader.text.len());
        ink.until(reader.at, Kind::Comment);
    }
    is_one
}

fn is_name(sign: char) -> bool {
    is_word(sign) || sign == '-'
}

fn read_selector(reader: &mut Reader<'_>, ink: &mut Ink) {
    while let Some(sign) = reader.next() {
        match sign {
            ',' | '(' | ')' => {
                reader.skip();
                ink.until(reader.at, Kind::Mark);
            }
            '[' => {
                reader.skip();
                ink.until(reader.at, Kind::Mark);
                reader.take(is_name);
                ink.until(reader.at, Kind::Constant);
                reader.take(|it| "~|^$*=".contains(it));
                ink.until(reader.at, Kind::Function);
                reader.take(|it| it != ']');
                ink.until(reader.at, Kind::Text);
                reader.eat("]");
                ink.until(reader.at, Kind::Mark);
            }
            _ => {
                reader.skip();
                ink.until(reader.at, Kind::Text);
            }
        }
    }
}

/// What an `@` rule asks for, such as `(max-width: 600px)`.
fn read_condition(reader: &mut Reader<'_>, ink: &mut Ink) {
    while let Some(sign) = reader.next() {
        if is_name(sign) && !sign.is_ascii_digit() {
            let name = reader.take(is_name);
            let kind = if reader.rest().starts_with(':') {
                Kind::Property
            } else if reader.rest().starts_with('(') {
                Kind::Function
            } else {
                Kind::Plain
            };
            ink.until(reader.at, kind);
            read_address(name, reader, ink);
        } else {
            read_value(reader, ink);
        }
    }
}

fn read_declaration(reader: &mut Reader<'_>, ink: &mut Ink) {
    let mut name = reader.clone();
    let is_variable = name.take(is_name).starts_with("--");
    let end = name.at;
    name.take(char::is_whitespace);
    if name.rest().starts_with(':') {
        ink.until(
            end,
            if is_variable {
                Kind::Function
            } else {
                Kind::Property
            },
        );
        name.skip();
        ink.until(name.at, Kind::Mark);
        *reader = name;
    }
    while !reader.rest().is_empty() {
        read_value(reader, ink);
    }
}

/// `url(…)`, in which nothing else is.
fn read_address(name: &str, reader: &mut Reader<'_>, ink: &mut Ink) {
    if name != "url" || !reader.eat("(") {
        return;
    }
    ink.until(reader.at, Kind::Mark);
    reader.take(|it| it != ')');
    ink.until(reader.at, Kind::Link);
}

fn read_value(reader: &mut Reader<'_>, ink: &mut Ink) {
    let Some(sign) = reader.next() else {
        return;
    };
    let starts = reader.at;
    let mut kind = Kind::Plain;
    match sign {
        '"' | '\'' => {
            reader.skip();
            reader.take(|it| it != sign);
            reader.skip();
            kind = Kind::Text;
        }
        '(' | ')' | ',' | ':' => {
            reader.skip();
            kind = Kind::Mark;
        }
        '#' => {
            reader.skip();
            reader.take(is_name);
        }
        '!' => {
            reader.skip();
            if reader.take(is_name) == "important" {
                kind = Kind::Loud;
            }
        }
        '0'..='9' | '.' => {
            reader.take(|it| it.is_ascii_digit() || it == '.');
            ink.until(reader.at, Kind::Constant);
            reader.take(|it| is_word(it) || it == '%');
        }
        '+' | '-' | '*' | '/' if is_between_spaces(reader) => {
            reader.skip();
            kind = Kind::Function;
        }
        '-' if reader.rest()[1..].starts_with(|it: char| it.is_ascii_digit() || it == '.') => {
            reader.skip();
            reader.take(|it| it.is_ascii_digit() || it == '.');
            kind = Kind::Constant;
        }
        _ if is_name(sign) => {
            let name = reader.take(is_name);
            if name.starts_with("--") || reader.rest().starts_with('(') {
                kind = Kind::Function;
            }
            ink.until(reader.at, kind);
            read_address(name, reader, ink);
        }
        _ => {}
    }
    if reader.at == starts {
        reader.skip();
    }
    ink.until(reader.at, kind);
}

fn is_between_spaces(reader: &Reader<'_>) -> bool {
    reader.before() == Some(' ') && reader.rest()[1..].starts_with(' ')
}
