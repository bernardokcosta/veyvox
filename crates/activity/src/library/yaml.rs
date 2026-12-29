//! The little of YAML that Bottles and Lutris write and that matters here: names with a
//! text or more names under them. Lists and texts over several lines are left out.

use serde_json::{Map, Value};

/// As deep as names are nested at most. What a broken file has further in is left out.
const DEEPEST: usize = 32;

/// Reads a file. What is not understood is not there.
pub(super) fn read(text: &str) -> Value {
    let mut all = Map::new();
    let mut open = Vec::<Block>::new();
    for line in text.lines().filter_map(Line::read) {
        while open.last().is_some_and(|block| block.indent >= line.indent) {
            close(&mut open, &mut all);
        }
        match line.text {
            Some(text) => {
                innermost(&mut open, &mut all).insert(line.name, text);
            }
            None if open.len() < DEEPEST => open.push(Block {
                indent: line.indent,
                name: line.name,
                names: Map::new(),
            }),
            None => {}
        }
    }
    while !open.is_empty() {
        close(&mut open, &mut all);
    }

    Value::Object(all)
}

/// A name whose lines are being read.
struct Block {
    indent: usize,
    name: String,
    names: Map<String, Value>,
}

fn innermost<'a>(
    open: &'a mut [Block],
    all: &'a mut Map<String, Value>,
) -> &'a mut Map<String, Value> {
    open.last_mut().map_or(all, |block| &mut block.names)
}

fn close(open: &mut Vec<Block>, all: &mut Map<String, Value>) {
    if let Some(block) = open.pop() {
        innermost(open, all).insert(block.name, Value::Object(block.names));
    }
}

struct Line {
    indent: usize,
    name: String,
    /// Nothing if there are more names under it.
    text: Option<Value>,
}

impl Line {
    fn read(line: &str) -> Option<Self> {
        let content = line.trim_start();
        let indent = line.len() - content.len();
        let content = content.trim_end();
        if content.is_empty() || content.starts_with(['#', '-']) {
            return None;
        }

        let (name, rest) = split_name(content)?;
        let rest = rest.trim();
        Some(Self {
            indent,
            name,
            text: (!rest.is_empty() && !rest.starts_with('#')).then(|| scalar(rest)),
        })
    }
}

/// The name before the colon, and what is after it.
fn split_name(line: &str) -> Option<(String, &str)> {
    if line.starts_with(['"', '\'']) {
        let (name, rest) = quoted(line)?;
        return Some((name, rest.strip_prefix(':')?));
    }

    let end = line.match_indices(':').map(|(at, _)| at).find(|at| {
        let next = line[at + 1..].chars().next();
        *at > 0 && next.is_none_or(char::is_whitespace)
    })?;
    // A name has no colon in it: `C:\a: b` is none.
    (!line[..end].contains(':')).then(|| (line[..end].trim().to_owned(), &line[end + 1..]))
}

/// The text in quotes at the start, and what is after it.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut letters = text.char_indices().peekable();
    let (_, quote) = letters.next()?;
    let mut value = String::new();
    while let Some((at, letter)) = letters.next() {
        if letter == '\\' && quote == '"' {
            value.push(letters.next()?.1);
        } else if letter != quote {
            value.push(letter);
        } else if quote == '\'' && letters.next_if(|(_, next)| *next == quote).is_some() {
            // Two of them are one that is meant.
            value.push(quote);
        } else {
            return Some((value, &text[at + quote.len_utf8()..]));
        }
    }

    None
}

fn scalar(text: &str) -> Value {
    if text == "~" || text == "null" {
        return Value::Null;
    }
    if text.starts_with(['"', '\'']) {
        let text = quoted(text).map(|(text, _)| text);
        return text.map_or(Value::Null, Value::String);
    }

    let mut comments = text.match_indices('#').map(|(at, _)| at);
    let end = comments.find(|at| text[..*at].ends_with(char::is_whitespace));
    Value::String(text[..end.unwrap_or(text.len())].trim().to_owned())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[test]
    fn names_and_texts_are_read_with_what_is_under_them() {
        let text = r#"
---
Name: Farm
Runner: soda-9.0-1
External_Programs:
  'Stardew Valley':
    name: Stardew Valley
    executable: 'Alice''s Farm.exe'
    path: C:\GOG Games\Stardew Valley\Stardew Valley.exe
    args: ""
  Other:
    name: Other # a comment
    "quoted \"name\"": yes
Environment: {}
Empty:
Nothing: ~
List:
- a
- b
"#;

        let expected = json!({
            "Name": "Farm",
            "Runner": "soda-9.0-1",
            "External_Programs": {
                "Stardew Valley": {
                    "name": "Stardew Valley",
                    "executable": "Alice's Farm.exe",
                    "path": r"C:\GOG Games\Stardew Valley\Stardew Valley.exe",
                    "args": "",
                },
                "Other": {"name": "Other", "quoted \"name\"": "yes"},
            },
            "Environment": "{}",
            "Empty": {},
            "Nothing": null,
            "List": {},
        });
        assert_eq!(read(text), expected);
    }

    #[rstest]
    #[case::empty("", json!({}))]
    #[case::other("\0\u{1}: : :\n  - - -\n{{{", json!({"\0\u{1}": ": :"}))]
    #[case::open_quote("'name: a\n", json!({}))]
    #[case::further_out("  a: 1\nb: 2\n", json!({"a": "1", "b": "2"}))]
    fn broken_files_do_no_harm(#[case] text: &str, #[case] expected: Value) {
        assert_eq!(read(text), expected);
    }

    #[test]
    fn names_can_be_nested_without_end() {
        let lines = (0..10_000).map(|depth| " ".repeat(depth.min(5000)) + "a:");
        let text = lines.collect::<Vec<_>>().join("\n");

        assert!(read(&text).is_object());
    }
}
