//! The values of a command: `name:value`, where a value is one word or several in quotes. A
//! text without quotes goes on until the next name, so that a title can be written as it is.

use std::ops::Range;

use serde_json::{Number, Value};
use veyvox_protocol::commands::{ChoiceValue, Command, CommandOption, OptionKind};

use super::{Around, Values, blanks, find, spacing::THIN, values_in, word};

/// The largest whole number that every client can hold.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// Every `word:` that stands by itself: where it begins, and where its colon is.
pub(super) fn names(text: &str) -> impl DoubleEndedIterator<Item = (usize, usize)> {
    text.match_indices(':').filter_map(|(colon, _)| {
        let start = text[..colon].trim_end_matches(super::is_word).len();
        let is_alone = start == 0 || text[..start].ends_with(char::is_whitespace);
        (start < colon && is_alone).then_some((start, colon))
    })
}

/// Where the next value begins that is written by name.
fn next_name(text: &str, options: &[CommandOption]) -> usize {
    names(text)
        .find(|(start, colon)| *start > 0 && find(options, &text[*start..*colon]).is_some())
        .map_or(text.len(), |(start, _)| start)
}

/// The one id among them, if all are the same.
fn only<Id: Copy + PartialEq + ToString>(mut ids: impl Iterator<Item = Id>) -> Option<String> {
    let first = ids.next()?;
    ids.all(|id| id == first).then(|| first.to_string())
}

/// What is between the ends of a mention.
fn mentioned<'a>(raw: &'a str, start: &str) -> Option<&'a str> {
    let id = raw.strip_prefix(start)?.strip_suffix('>')?;
    (!id.is_empty() && word(id) == id).then_some(id)
}

fn without(name: &str, sign: char) -> &str {
    name.strip_prefix(sign).unwrap_or(name)
}

/// The id of whom or what a value names: a mention, or a name that only one of them has.
fn id_of(option: &CommandOption, raw: &str, around: &Around) -> Option<String> {
    let is_named = |sign: char| {
        let wanted = without(raw, sign).to_lowercase();
        move |name: &str| name.to_lowercase() == wanted
    };
    match option.kind {
        OptionKind::User => mentioned(raw, "<@").map(str::to_owned).or_else(|| {
            let is_one = is_named('@');
            let people = around.people.iter();
            let found = people.filter(|(_, names)| names.iter().any(|name| is_one(name)));
            only(found.map(|(id, _)| *id))
        }),
        OptionKind::Role => mentioned(raw, "<@&").map(str::to_owned).or_else(|| {
            let is_one = is_named('@');
            let roles = around.roles.iter();
            let found = roles.filter(|(_, name)| is_one(without(name, '@')));
            only(found.map(|(id, _)| *id))
        }),
        OptionKind::Channel => {
            let is_one = is_named('#');
            let found = around.channels_for(option);
            only(found.filter(|(_, name, _)| is_one(name)).map(|it| it.0))
        }
        _ => None,
    }
}

/// Whether a value of this option names somebody or something of the conversation.
pub(super) const fn names_something(option: &CommandOption) -> bool {
    matches!(
        option.kind,
        OptionKind::User | OptionKind::Role | OptionKind::Channel
    )
}

/// Every name that a value of `option` can be.
pub(super) fn names_for<'a>(option: &CommandOption, around: &'a Around) -> Vec<&'a str> {
    match option.kind {
        OptionKind::User => {
            let names = around.people.iter().flat_map(|(_, names)| names);
            names.map(String::as_str).collect()
        }
        OptionKind::Role => {
            let roles = around.roles.iter();
            roles.map(|(_, name)| without(name, '@')).collect()
        }
        OptionKind::Channel => {
            let channels = around.channels_for(option);
            channels.map(|(_, name, _)| name.as_str()).collect()
        }
        _ => Vec::new(),
    }
}

/// How long a name of several words is that a text begins with, as in `who:Bob Smith`.
/// `None` if several words together name nothing.
fn long_name(option: &CommandOption, text: &str, around: &Around) -> Option<usize> {
    if !names_something(option) || text.starts_with(['"', '<']) {
        return None;
    }
    let line = text.split('\n').next().unwrap_or_default();
    let ends = line.match_indices(char::is_whitespace).map(|(at, _)| at);
    let ends = ends.chain([line.len()]).rev();
    ends.map(|end| line[..end].trim_end())
        .take_while(|name| name.contains(char::is_whitespace))
        .find(|name| id_of(option, name, around).is_some())
        .map(str::len)
}

/// The value a text begins with, and what comes after it.
fn split<'a>(
    option: &CommandOption,
    options: &[CommandOption],
    text: &'a str,
    around: &Around,
) -> (&'a str, &'a str) {
    let name = word(text);
    if text[name.len()..].starts_with(':') && find(options, name).is_some() {
        // `a: b:value`: `a` was left empty.
        return ("", text);
    }
    if let Some((raw, rest)) = text
        .strip_prefix('"')
        .and_then(|inner| inner.split_once('"'))
    {
        return (raw, rest);
    }

    let next = next_name(text, options);
    if option.kind == OptionKind::String {
        return (text[..next].trim(), &text[next..]);
    }
    let end = long_name(option, &text[..next], around)
        .or_else(|| text.find(char::is_whitespace))
        .unwrap_or(text.len());
    text.split_at(end)
}

/// What a written value is to the bot. What does not fit stays as it is, for the server to
/// refuse.
fn value(option: &CommandOption, raw: &str, around: &Around) -> Value {
    let choices = option.choices.as_deref().unwrap_or_default();
    let wanted = raw.to_lowercase();
    let is_wanted = |text: &str| text.to_lowercase() == wanted;
    let by_name = choices.iter().find(|choice| is_wanted(&choice.name));
    let choice = by_name.or_else(|| choices.iter().find(|it| is_wanted(&it.value.to_string())));
    if let Some(choice) = choice {
        return match &choice.value {
            ChoiceValue::Number(number) => Value::Number(number.clone()),
            ChoiceValue::Text(text) => Value::String(text.clone()),
        };
    }

    let as_written = || Value::String(raw.to_owned());
    match option.kind {
        OptionKind::Integer | OptionKind::Number => {
            number(raw).map_or_else(as_written, Value::Number)
        }
        OptionKind::Boolean => Value::Bool(matches!(raw, "true" | "1" | "yes")),
        _ => id_of(option, raw, around).map_or_else(as_written, Value::String),
    }
}

/// A number, and a whole one as one.
fn number(raw: &str) -> Option<Number> {
    let number: f64 = raw.parse().ok()?;
    if number.fract() == 0.0 && number.abs() <= MAX_SAFE {
        #[expect(clippy::cast_possible_truncation, reason = "it is a safe integer")]
        let whole = number as i64;
        return Some(whole.into());
    }
    Number::from_f64(number)
}

/// Reads the values that a text begins with, and says what is left.
pub(super) fn read<'a>(
    options: &[CommandOption],
    text: &'a str,
    around: &Around,
) -> (Values, &'a str) {
    let mut values = Values::new();
    let mut rest = text.trim();
    loop {
        let name = word(rest);
        let after = rest[name.len()..].strip_prefix(':');
        let Some((option, after)) = find(options, name).zip(after) else {
            return (values, rest);
        };
        let (raw, after) = split(option, options, after.trim_start(), around);
        if !raw.is_empty() {
            values.insert(option.name.clone(), value(option, raw, around));
        }
        rest = after.trim();
    }
}

/// The values of a whole command. What is left after them is the last text that was not
/// written by name.
///
/// # Errors
///
/// Gives back what is left if no text can take it.
pub(super) fn parse(
    options: &[CommandOption],
    text: &str,
    around: &Around,
) -> Result<Values, String> {
    let (mut values, rest) = read(options, text, around);
    if rest.is_empty() {
        return Ok(values);
    }
    let mut texts = options.iter().rev();
    let last = texts.find(|it| it.kind == OptionKind::String && !values.contains_key(&it.name));
    let Some(last) = last else {
        return Err(rest.to_owned());
    };
    values.insert(last.name.clone(), Value::String(rest.to_owned()));
    Ok(values)
}

/// Where a value is in a draft, with its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Where its name begins.
    pub name: usize,
    /// Where the colon is.
    pub colon: usize,
    /// Where the value begins: after the colon, and after the thin space that belongs to it.
    pub value: usize,
    /// Where the value ends. Where it begins, if there is none.
    pub end: usize,
}

/// Where the values of a draft are.
///
/// `units` are parts that count as one word, such as a mention that is shown by a name.
/// Only with `around` can names have several words.
#[must_use]
pub fn frames(
    text: &str,
    command: &Command,
    units: &[Range<usize>],
    around: Option<&Around>,
) -> Vec<Frame> {
    let Some((from, options)) = values_in(text, command) else {
        return Vec::new();
    };
    let mut quoted_until = 0;
    let mut starts = Vec::new();
    for (start, colon) in names(text) {
        let Some(option) = find(options, &text[start..colon]) else {
            continue;
        };
        let is_in_unit = units
            .iter()
            .any(|unit| unit.start < start && start < unit.end);
        if start < from.max(quoted_until) || is_in_unit {
            continue;
        }
        starts.push((start, colon, option));
        // Whatever a value in quotes holds is no name.
        let value = colon + 1 + blanks(&text[colon + 1..]);
        if let Some(inner) = text[value..].strip_prefix('"') {
            quoted_until = inner
                .find('"')
                .map_or(text.len(), |close| value + close + 2);
        }
    }

    let ends = starts.iter().skip(1).map(|(start, ..)| *start);
    let ends: Vec<_> = ends.chain([text.len()]).collect();
    let frames = starts.iter().zip(ends);
    frames
        .map(|(&(name, colon, option), next)| {
            let after = colon + 1;
            let is_thin = text[after..next].starts_with(THIN);
            let value = after + if is_thin { THIN.len_utf8() } else { 0 };
            let from = value + blanks(&text[value..next]);
            let length = length(option, &text[from..next], from, units, around);
            let end = if length > 0 { from + length } else { value };
            Frame {
                name,
                colon,
                value,
                end,
            }
        })
        .collect()
}

/// How long the value is that a text begins with.
fn length(
    option: &CommandOption,
    text: &str,
    from: usize,
    units: &[Range<usize>],
    around: Option<&Around>,
) -> usize {
    if let Some(inner) = text.strip_prefix('"') {
        return inner.find('"').map_or(text.len(), |close| close + 2);
    }
    if option.kind == OptionKind::String {
        return text.trim_end().len();
    }
    if let Some(unit) = units.iter().find(|unit| unit.start == from) {
        return unit.len();
    }
    around
        .and_then(|around| long_name(option, text, around))
        .or_else(|| text.find(char::is_whitespace))
        .unwrap_or(text.len())
}

/// The values that are not written yet, those first that cannot be left out.
#[must_use]
pub fn remaining<'a>(draft: &str, command: &'a Command) -> Vec<&'a CommandOption> {
    let Some((_, options)) = values_in(draft, command) else {
        return Vec::new();
    };
    let written = frames(draft, command, &[], None);
    let is_written = |option: &&CommandOption| {
        written
            .iter()
            .any(|it| draft[it.name..it.colon].eq_ignore_ascii_case(&option.name))
    };
    let mut missing: Vec<_> = options.iter().filter(|it| !is_written(it)).collect();
    missing.sort_by_key(|option| !option.required);
    missing
}
