//! Markdown as it is written, not as it is shown.

use super::{Ink, Kind, Reader, languages::Language};

pub(super) fn read(reader: &mut Reader<'_>, ink: &mut Ink) {
    while !reader.rest().is_empty() {
        if !read_fence(reader, ink) {
            let mut line = reader.within(reader.end_of_line());
            read_line(&mut line, ink);
            reader.at = line.text.len();
        }
        reader.eat("\n");
        ink.until(reader.at, Kind::Plain);
    }
}

/// Code in another language.
fn read_fence(reader: &mut Reader<'_>, ink: &mut Ink) -> bool {
    let fence = reader.rest().starts_with("```");
    let start = reader.end_of_line();
    let Some(end) = fence
        .then(|| reader.text.get(start..)?.find("\n```"))
        .flatten()
    else {
        return false;
    };
    let end = start + end;
    reader.at += 3;
    ink.until(reader.at, Kind::Mark);
    let name = reader.text.get(reader.at..start).unwrap_or_default().trim();
    ink.until(start, Kind::Plain);
    reader.at = start;
    // One of these cannot have another, so this ends.
    let inside = Language::of(name).filter(|it| !matches!(it, Language::Prose));
    if let Some(language) = inside {
        language.read(&mut reader.within(end), ink);
    }
    ink.until(end, Kind::Plain);
    reader.at = end + 4;
    ink.until(reader.at, Kind::Mark);
    true
}

fn read_line(line: &mut Reader<'_>, ink: &mut Ink) {
    line.take(|it| it == ' ');
    ink.until(line.at, Kind::Plain);
    if line.rest().starts_with('#') {
        ink.until(line.text.len(), Kind::Loud);
        return;
    }
    while line.eat(">") {
        ink.until(line.at, Kind::Mark);
        line.take(|it| it == ' ');
        ink.until(line.at, Kind::Plain);
    }
    let mut item = line.clone();
    let is_item = item.take(|it| it.is_ascii_digit()).is_empty() || item.rest().starts_with('.');
    if is_item && (item.eat("-") || item.eat("*") || item.eat("+") || item.eat(".")) {
        let is_item = item.rest().starts_with(' ');
        if is_item {
            line.at = item.at;
            ink.until(line.at, Kind::Mark);
        }
    }
    while let Some(sign) = line.next() {
        let is_read = match sign {
            '*' | '_' => {
                let double = if sign == '*' { "**" } else { "__" };
                let single = if sign == '*' { "*" } else { "_" };
                read_between(line, ink, double, (Kind::Loud, Kind::Strong))
                    || read_between(line, ink, single, (Kind::SoftMark, Kind::Soft))
            }
            '`' => read_between(line, ink, "`", (Kind::Keyword, Kind::Keyword)),
            '[' => read_link(line, ink),
            _ => false,
        };
        if !is_read {
            line.skip();
            ink.until(line.at, Kind::Plain);
        }
    }
}

fn read_between(
    line: &mut Reader<'_>,
    ink: &mut Ink,
    mark: &str,
    (around, inside): (Kind, Kind),
) -> bool {
    let mut it = line.clone();
    if !it.eat(mark) || it.next().is_none_or(char::is_whitespace) {
        return false;
    }
    let Some(end) = it.after(mark).filter(|end| *end > it.at + mark.len()) else {
        return false;
    };
    ink.until(it.at, around);
    ink.until(end - mark.len(), inside);
    ink.until(end, around);
    line.at = end;
    true
}

fn read_link(line: &mut Reader<'_>, ink: &mut Ink) -> bool {
    let end = line.after("](").and_then(|at| {
        Reader {
            text: line.text,
            at,
        }
        .after(")")
    });
    let Some(end) = end else {
        return false;
    };
    line.at = end;
    ink.until(end, Kind::Link);
    true
}
