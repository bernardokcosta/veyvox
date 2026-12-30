use std::collections::BTreeMap;

use rstest::rstest;

use super::{Kind, LONGEST, pieces};

/// What the web client before this one, which used Prism, made of the same texts.
const BEFORE: &str = include_str!("../../../tests/fixtures/code.json");

fn name_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Plain => "plain",
        Kind::Comment => "comment",
        Kind::Constant => "constant",
        Kind::Keyword => "keyword",
        Kind::Property => "property",
        Kind::Text => "text",
        Kind::Function => "function",
        Kind::Link => "link",
        Kind::Mark => "mark",
        Kind::Loud => "loud",
        Kind::Strong => "strong",
        Kind::Soft => "soft",
        Kind::SoftMark => "soft-mark",
    }
}

/// The parts of a text as somebody sees them.
fn seen(language: &str, text: &str) -> Vec<(String, &'static str)> {
    let mut start = 0;
    let pieces = pieces(language, text).unwrap();
    let parts = pieces.into_iter().map(|piece| {
        let part = text[start..piece.end].to_owned();
        start = piece.end;
        (part, name_of(piece.kind))
    });
    parts.collect()
}

/// How much of a text has the colour it had. Nobody has to see the rest: Prism takes the path of
/// a header for a calculation, for example.
fn floor(language: &str) -> f64 {
    match language {
        "objc" => 0.87,
        "reason" => 0.9,
        _ => 0.97,
    }
}

#[test]
fn the_colours_are_those_of_the_client_before() {
    let before: BTreeMap<String, Vec<(String, String)>> = serde_json::from_str(BEFORE).unwrap();
    for (language, parts) in before {
        let text: String = parts.iter().map(|(part, _)| part.as_str()).collect();
        let was = parts
            .iter()
            .flat_map(|(part, kind)| part.chars().map(move |it| (it, kind.as_str())));
        let now = seen(&language, &text);
        let is = now
            .iter()
            .flat_map(|(part, kind)| part.chars().map(move |_| *kind));
        let signs: Vec<_> = was
            .zip(is)
            .filter(|((sign, _), _)| !sign.is_whitespace())
            .collect();
        let other: String = signs
            .iter()
            .filter(|((_, was), is)| was != is)
            .map(|((sign, _), _)| *sign)
            .collect();
        #[expect(clippy::cast_precision_loss, reason = "short texts")]
        let share = 1.0 - other.chars().count() as f64 / signs.len() as f64;
        assert!(share >= floor(&language), "{language}, {share:.3}: {other}");
    }
}

#[test]
fn every_sign_is_there_once_whatever_somebody_writes() {
    let odd = [
        "",
        "\"",
        "'",
        "'a",
        "`${",
        "`${`${`${a}`}`}`",
        "/*",
        "r#\"",
        "<",
        "</",
        "<a",
        "<a b=",
        "<a b={",
        "#[",
        "#",
        "@",
        "- ",
        "key: |",
        "```rust\n",
        "**",
        "[a](",
        "é: ñ ✨ \u{1F600}'✨",
        "url(",
        ":",
        "\\",
        "0x",
        "1.",
        ".5",
        "1e",
        "a:\n\n  b: >\n    c\n d",
        "{\"a",
        "$",
        "\"\\",
    ];
    let languages = [
        "rust", "js", "ts", "tsx", "coffee", "python", "json", "c", "cpp", "objc", "go", "kotlin",
        "swift", "sql", "graphql", "reason", "html", "css", "yaml", "md",
    ];
    for language in languages {
        for one in odd {
            for other in odd {
                let text = format!("{one}{other}\n{one}");
                let parts = seen(language, &text);
                let again: String = parts.iter().map(|(part, _)| part.as_str()).collect();
                assert_eq!(again, text, "{language}");
            }
        }
    }
}

#[test]
fn texts_in_each_other_do_not_go_on_for_ever() {
    let text = "`${".repeat(5000);
    assert!(pieces("js", &text).is_some());
    let text = "\"${".repeat(5000) + &"}\"".repeat(5000);
    assert!(pieces("kotlin", &text).is_some());
}

#[rstest]
#[case::unknown("whitespace", "a b")]
#[case::empty("", "a b")]
fn others_have_no_colours(#[case] language: &str, #[case] text: &str) {
    assert_eq!(pieces(language, text), None);
}

#[test]
fn a_very_long_text_has_no_colours() {
    assert_eq!(pieces("rust", &"a ".repeat(LONGEST)), None);
}
