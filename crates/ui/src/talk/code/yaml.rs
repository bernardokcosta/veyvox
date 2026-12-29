//! YAML, line by line.

use super::{Ink, Kind, Reader, lexer::has};

/// What is no text even without quotes.
const WORDS: &str = "true false yes no on off null ~ True False TRUE FALSE Null NULL";

pub(super) fn read(reader: &mut Reader<'_>, ink: &mut Ink) {
    while !reader.rest().is_empty() {
        let mut line = reader.within(reader.end_of_line());
        let indent = line.take(|it| it == ' ').len();
        ink.until(line.at, Kind::Plain);
        let has_block = read_line(&mut line, ink);
        reader.at = line.text.len();
        if has_block {
            reader.at = end_of_block(reader, indent);
            ink.until(reader.at, Kind::Text);
        }
        reader.eat("\n");
        ink.until(reader.at, Kind::Plain);
    }
}

/// Everything below that begins further right.
fn end_of_block(reader: &Reader<'_>, indent: usize) -> usize {
    let mut end = reader.at;
    let mut lines = reader.rest().split('\n');
    lines.next();
    let mut at = reader.at;
    for line in lines {
        at += 1 + line.len();
        let begins = line.len() - line.trim_start_matches(' ').len();
        if line.trim().is_empty() {
            continue;
        }
        if begins <= indent {
            break;
        }
        end = at;
    }
    end.min(reader.text.len())
}

/// Says whether a text of several lines follows.
fn read_line(line: &mut Reader<'_>, ink: &mut Ink) -> bool {
    if has("--- ...", line.rest().trim_end()) {
        line.at = line.text.len();
        ink.until(line.at, Kind::Mark);
        return false;
    }
    while line.rest().starts_with("- ") || line.rest() == "-" {
        line.skip();
        ink.until(line.at, Kind::Mark);
        line.take(|it| it == ' ');
        ink.until(line.at, Kind::Plain);
    }
    read_key(line, ink);
    let mut has_block = false;
    while let Some(sign) = line.next() {
        let is_free = line
            .before()
            .is_none_or(|it| it.is_whitespace() || "[{,".contains(it));
        match sign {
            '#' if is_free => {
                line.at = line.text.len();
                ink.until(line.at, Kind::Comment);
            }
            '"' | '\'' if is_free => {
                line.skip();
                line.take(|it| it != sign);
                line.skip();
                let kind = if line.rest().starts_with(':') {
                    Kind::Constant
                } else {
                    Kind::Text
                };
                ink.until(line.at, kind);
            }
            '|' | '>' if is_free => {
                line.at = line.text.len();
                ink.until(line.at, Kind::Mark);
                has_block = true;
            }
            '[' | ']' | '{' | '}' | ',' => {
                line.skip();
                ink.until(line.at, Kind::Mark);
                line.take(|it| it == ' ');
                ink.until(line.at, Kind::Plain);
                if sign == '{' || sign == ',' {
                    read_key(line, ink);
                }
            }
            '&' | '*' if is_free => {
                line.take(|it| !it.is_whitespace() && !",]}".contains(it));
                ink.until(line.at, Kind::Loud);
            }
            '!' if is_free => {
                line.take(|it| !it.is_whitespace());
                ink.until(line.at, Kind::Property);
            }
            _ if sign.is_whitespace() => {
                line.skip();
                ink.until(line.at, Kind::Plain);
            }
            _ => {
                let value = line.take(|it| !"#[]{},".contains(it));
                let end = line.at;
                line.at -= value.len() - value.trim_end().len();
                ink.until(line.at, kind_of(value.trim_end()));
                ink.until(end, Kind::Plain);
                line.at = end;
                if line.rest().starts_with('#') && !value.ends_with(' ') {
                    line.skip();
                    ink.until(line.at, Kind::Plain);
                }
            }
        }
    }
    has_block
}

fn read_key(line: &mut Reader<'_>, ink: &mut Ink) {
    let rest = line.rest();
    let end = rest
        .match_indices(':')
        .map(|(at, _)| at)
        .find(|at| rest[at + 1..].is_empty() || rest[at + 1..].starts_with(' '));
    let Some(end) = end.filter(|end| !rest[..*end].contains(['#', '[', '{', ',', ']', '}'])) else {
        return;
    };
    line.at += end;
    ink.until(line.at, Kind::Constant);
    line.skip();
    ink.until(line.at, Kind::Mark);
}

fn kind_of(value: &str) -> Kind {
    let is_number = value.parse::<f64>().is_ok() || value.starts_with("0x");
    let is_date = value.len() >= 10
        && value.char_indices().take(10).all(|(at, sign)| match at {
            4 | 7 => sign == '-',
            _ => sign.is_ascii_digit(),
        });
    if has(WORDS, value) {
        Kind::Loud
    } else if is_date || (is_number && value.contains(|it: char| it.is_ascii_digit())) {
        Kind::Constant
    } else {
        Kind::Plain
    }
}
