//! A text with places for values, `{{name}}`, and parts of its own, `<link>…</link>`.

use std::fmt::Write;

use crate::Value;

/// A part of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Plain words.
    Text(String),
    /// Words in a tag, such as `strong`, with its name.
    Tagged(String, String),
    /// The start of a new line.
    Break,
}

pub(crate) struct Template<'a>(&'a str);

impl<'a> Template<'a> {
    pub(crate) const fn new(text: &'a str) -> Self {
        Self(text)
    }

    pub(crate) fn fill(&self, values: &[Value<'_>]) -> String {
        let mut filled = String::with_capacity(self.0.len());
        let mut rest = self.0;
        while let Some((before, after)) = rest.split_once("{{") {
            let Some((name, after)) = after.split_once("}}") else {
                break;
            };
            filled.push_str(before);
            let value = values.iter().find(|(key, _)| *key == name.trim());
            // Without its value a placeholder stays: a mistake that is seen gets fixed.
            let _ = match value {
                Some((_, value)) => write!(filled, "{value}"),
                None => write!(filled, "{{{{{name}}}}}"),
            };
            rest = after;
        }
        filled + rest
    }

    pub(crate) fn pieces(&self, values: &[Value<'_>]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let text = |words: &str, pieces: &mut Vec<Piece>| {
            if !words.is_empty() {
                pieces.push(Piece::Text(Template(words).fill(values)));
            }
        };
        let mut rest = self.0;
        let mut plain = 0;
        while let Some(start) = rest.get(plain..).and_then(|rest| rest.find('<')) {
            let start = plain + start;
            let Some((piece, length)) = tag(rest.get(start..).unwrap_or_default(), values) else {
                plain = start + 1;
                continue;
            };
            text(rest.get(..start).unwrap_or_default(), &mut pieces);
            pieces.push(piece);
            rest = rest.get(start + length..).unwrap_or_default();
            plain = 0;
        }
        text(rest, &mut pieces);
        pieces
    }
}

/// The tag a text starts with, and how long it is in the text.
fn tag(text: &str, values: &[Value<'_>]) -> Option<(Piece, usize)> {
    let (name, after) = text.strip_prefix('<')?.split_once('>')?;
    if name.trim_end_matches([' ', '/']) == "br" {
        return Some((Piece::Break, name.len() + 2));
    }
    let end = format!("</{name}>");
    let (inside, _) = after.split_once(&end)?;
    let length = name.len() + 2 + inside.len() + end.len();
    let words = Template(inside).fill(values);
    Some((Piece::Tagged(name.to_owned(), words), length))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("Hi {{name}}!", "Hi alice!")]
    #[case("{{name}}{{ name }}", "alicealice")]
    #[case("{{who}} left", "{{who}} left")]
    #[case("a {{ b", "a {{ b")]
    #[case("", "")]
    fn a_placeholder_gets_its_value(#[case] text: &str, #[case] expected: &str) {
        assert_eq!(Template::new(text).fill(&[("name", &"alice")]), expected);
    }

    #[test]
    fn tags_part_a_text() {
        let text = Template::new("New? <link>Join {{name}}</link><br/>1 < 2");
        assert_eq!(
            text.pieces(&[("name", &"us")]),
            [
                Piece::Text("New? ".to_owned()),
                Piece::Tagged("link".to_owned(), "Join us".to_owned()),
                Piece::Break,
                Piece::Text("1 < 2".to_owned()),
            ]
        );
    }

    #[test]
    fn a_value_cannot_bring_a_tag() {
        let text = Template::new("<b>{{name}}</b> {{name}}");
        let name = "<b>x</b>";
        assert_eq!(
            text.pieces(&[("name", &name)]),
            [
                Piece::Tagged("b".to_owned(), name.to_owned()),
                Piece::Text(format!(" {name}")),
            ]
        );
    }
}
