//! The types of this crate for the clients, which are written in TypeScript.

use std::{
    any::TypeId,
    collections::{BTreeMap, HashSet},
};

use ts_rs::{Config, TS, TypeVisitor};

use crate::{
    ClientEvent, EmbedId, ErrorBody, ErrorCode, OwnSettings, ServerEvent, media::MediaEvent,
};

/// Types that this crate only passes on, and that are written by hand on the other side.
const IMPORTS: &str = r"import type { Bookmark, BookmarkKind } from '../bookmarks.js';
import type { ErrorDetails } from '../errors.js';
import type { SoundboardSound } from '../soundboard.js';
import type { AvatarColor, BotInteraction, EmbedField, EmbedProvider, EmbedType, EphemeralReply, SpaceLayoutItem } from '../types.js';
";

/// What goes into a type besides its own members, where `ts-rs` cannot follow
/// `#[serde(flatten)]`.
const BESIDES: &[(&str, &str)] = &[
    ("User", "Partial<OwnSettings>"),
    (
        "Embed",
        "{ author?: string, footer?: string, thumbnail?: string, fields?: EmbedField[], }",
    ),
];

/// How long an object may be to stay in one line.
const LINE: usize = 100;

macro_rules! called {
    ($type:ty, $name:literal) => {
        impl TS for $type {
            type WithoutGenerics = Self;
            type OptionInnerType = Self;

            fn name(_: &Config) -> String {
                $name.to_owned()
            }

            fn inline(config: &Config) -> String {
                Self::name(config)
            }
        }
    };
}

called!(EmbedId, "string");
// Declared by [`declarations`], because clients also need the list of the codes.
called!(ErrorCode, "ErrorCode");

/// A TypeScript file with everything that is said over the WebSocket, and refusals.
#[must_use]
pub fn declarations() -> String {
    // Times and counts. What needs all 64 bits is an id and goes as text.
    let config = Config::new().with_large_int("number");
    let mut found = Found {
        config: &config,
        seen: HashSet::new(),
        declarations: BTreeMap::new(),
    };
    found.visit::<ClientEvent>();
    found.visit::<ServerEvent>();
    found.visit::<ErrorBody>();
    found.visit::<OwnSettings>();
    // Flattened into the event that carries it, and handled apart from it.
    found.visit::<MediaEvent>();

    let mut file = format!(
        "// Written from `crates/protocol` by `pnpm protocol`. Do not edit.\n\n{IMPORTS}\n{}",
        error_codes()
    );
    for declaration in found.declarations.values() {
        file.push('\n');
        file.push_str(declaration);
    }
    file
}

fn error_codes() -> String {
    let codes: Vec<_> = ErrorCode::ALL
        .iter()
        .map(|code| format!("  '{}',\n", code.as_str()))
        .collect();
    format!(
        "/** Why something was refused. */\nexport const ERROR_CODES = [\n{}] as const;\n\n\
         export type ErrorCode = (typeof ERROR_CODES)[number];\n",
        codes.concat()
    )
}

/// The types that were reached so far, by name.
struct Found<'a> {
    config: &'a Config,
    seen: HashSet<TypeId>,
    declarations: BTreeMap<String, String>,
}

impl TypeVisitor for Found<'_> {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        // Only what has a declaration of its own says where it would like to be written.
        if T::output_path().is_none() || !self.seen.insert(TypeId::of::<T>()) {
            return;
        }

        let name = T::ident(self.config);
        let mut declaration = T::decl(self.config);
        if let Some((_, besides)) = BESIDES.iter().find(|(extended, _)| *extended == name) {
            declaration = format!("{} & {besides};", declaration.trim_end_matches(';'));
        }

        let declaration = format!(
            "{}export {}\n",
            T::docs().unwrap_or_default(),
            in_lines(&declaration)
        );
        self.declarations.insert(name, declaration);
        T::visit_dependencies(self);
    }
}

/// Writes a declaration as people do: the kinds of an event and the members of a longer
/// type in lines of their own, so that a change shows as a change of lines.
fn in_lines(declaration: &str) -> String {
    let declaration = declaration
        .replace('"', "'")
        .replace("'type':", "type:")
        .replace("'event':", "event:");
    let (head, body) = declaration.split_once(" = ").unwrap_or_default();
    let kinds = split(body.trim_end_matches(';'), " | ");

    // Kinds of an event. A choice of words stays in one line.
    let (separator, indent) = if kinds.len() > 1 && body.contains('{') {
        ("\n  | ", 4)
    } else {
        (" | ", 0)
    };
    let kinds: Vec<_> = kinds
        .into_iter()
        .map(|kind| laid_out(kind, indent))
        .collect();
    let start = if indent > 0 { separator } else { " " };
    format!("{head} ={start}{};", kinds.join(separator))
}

/// `text` with its objects laid out.
fn laid_out(text: &str, indent: usize) -> String {
    let Some((before, inside, after)) = first_object(text) else {
        return text.to_owned();
    };
    let after = laid_out(after, indent);
    let members: Vec<_> = split(inside, ",")
        .into_iter()
        .map(str::trim)
        .filter(|member| !member.is_empty())
        .collect();

    if let [member] = members.as_slice()
        && let Some(value) = member.strip_prefix("[key in string]: ")
    {
        return format!("{before}Record<string, {}>{after}", laid_out(value, indent));
    }
    if inside.len() <= LINE && !inside.contains("/**") {
        return format!("{before}{{ {} }}{after}", members.join("; "));
    }

    let margin = " ".repeat(indent);
    let members: Vec<_> = members
        .into_iter()
        .map(|member| {
            let (comment, member) = split_comment(member);
            let comment = comment.map(|text| format!("{margin}  /** {text} */\n"));
            format!(
                "{}{margin}  {};\n",
                comment.unwrap_or_default(),
                laid_out(member, indent + 2)
            )
        })
        .collect();
    format!("{before}{{\n{}{margin}}}{after}", members.concat())
}

/// What is before, in and after the first pair of braces.
fn first_object(text: &str) -> Option<(&str, &str, &str)> {
    let start = text.find('{')?;
    let inside = &text[start + 1..];
    let end = positions(inside)
        .find(|(_, depth, character)| *character == '}' && *depth == 0)?
        .0;
    Some((&text[..start], &inside[..end], &inside[end + 1..]))
}

/// The characters outside of comments, with how many brackets are open before each.
fn positions(text: &str) -> impl Iterator<Item = (usize, usize, char)> {
    let mut depth = 0_usize;
    let mut comment_ends = 0;
    text.char_indices()
        .filter_map(move |(position, character)| {
            if position < comment_ends {
                return None;
            }
            if text[position..].starts_with("/**") {
                comment_ends = text[position..]
                    .find("*/")
                    .map_or(text.len(), |end| position + end + "*/".len());
                return None;
            }
            let before = depth;
            match character {
                '{' | '<' | '[' | '(' => depth += 1,
                '}' | '>' | ']' | ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            Some((position, before, character))
        })
}

/// Splits where no bracket is open.
fn split<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let ends: Vec<_> = positions(text)
        .filter(|(position, depth, _)| *depth == 0 && text[*position..].starts_with(separator))
        .map(|(position, ..)| position)
        .collect();
    let starts = std::iter::once(0).chain(ends.iter().map(|end| end + separator.len()));
    starts
        .zip(ends.iter().copied().chain(std::iter::once(text.len())))
        .map(|(start, end)| &text[start..end])
        .collect()
}

/// The comment before a member, in one line, and the member.
fn split_comment(member: &str) -> (Option<String>, &str) {
    let Some((comment, member)) = member
        .strip_prefix("/**")
        .and_then(|rest| rest.split_once("*/"))
    else {
        return (None, member);
    };
    let words: Vec<_> = comment
        .lines()
        .map(|line| line.trim().trim_start_matches('*').trim())
        .filter(|line| !line.is_empty())
        .collect();
    (Some(words.join(" ")), member.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_have_a_line_each_and_long_types_a_line_for_each_member() {
        let event = "type E = { \"type\": \"a\", } | { \"type\": \"b\", \n/**\n * What\n * it is.\n */\nof: { [key in string]: number }, };";

        assert_eq!(
            in_lines(event),
            "type E =\n  | { type: 'a' }\n  | {\n      type: 'b';\n      /** What it is. */\n      of: Record<string, number>;\n    };"
        );
    }

    #[test]
    fn a_choice_of_words_stays_in_one_line() {
        assert_eq!(
            in_lines("type S = \"on\" | \"off\";"),
            "type S = 'on' | 'off';"
        );
    }

    #[test]
    fn everything_the_events_need_is_declared() {
        let file = declarations();

        for name in [
            "ClientEvent",
            "ServerEvent",
            "Ready",
            "Message",
            "MediaRequest",
            "ErrorBody",
        ] {
            assert!(file.contains(&format!("export type {name} =")), "{name}");
        }
        assert!(file.contains("  'validation_failed',"));
    }
}
