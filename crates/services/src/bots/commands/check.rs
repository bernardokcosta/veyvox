//! Reads the commands a bot sends, and says exactly what is wrong with them.

use std::collections::HashSet;

use serde_json::{Map, Number, Value};
use veyvox_domain::permissions::Permissions;
use veyvox_protocol::{
    ChannelKind, ErrorCode,
    commands::{Choice, ChoiceValue, CommandOption, OptionKind},
};

use super::{
    TEXT_MAX,
    definition::{is_less, number},
};
use crate::{Failure, Refusal};

const NAME_MAX: usize = 32;
const DESCRIPTION_MAX: usize = 100;
const MAX_COMMANDS: usize = 100;
const MAX_VALUES: usize = 10;
const MAX_STEPS: usize = 25;
const MAX_CHOICES: usize = 25;

/// What only values have, in the order it is looked for.
const OF_VALUES: [&str; 7] = [
    "choices",
    "strictChoices",
    "minValue",
    "maxValue",
    "minLength",
    "maxLength",
    "channelTypes",
];

/// What is wrong with a request, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Problem {
    pub field: String,
    pub reason: String,
}

type Checked<T> = Result<T, Problem>;

impl Problem {
    pub(super) fn new(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
        }
    }
}

impl From<Problem> for Failure {
    fn from(problem: Problem) -> Self {
        Refusal::new(ErrorCode::ValidationFailed)
            .with("field", problem.field)
            .with("reason", problem.reason)
            .into()
    }
}

/// A command as a bot sent it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sent {
    pub name: String,
    pub description: String,
    pub options: Vec<CommandOption>,
    pub required_permissions: Option<Permissions>,
}

/// Where a list of options is. A path has at most two words: a group holds
/// subcommands, and a subcommand holds values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Command,
    Group,
    Subcommand,
}

/// Every command of a bot.
pub(super) fn commands(sent: &Value) -> Checked<Vec<Sent>> {
    let Value::Array(sent) = sent else {
        return Err(Problem::new("commands", "must be an array"));
    };
    if sent.len() > MAX_COMMANDS {
        let reason = format!("at most {MAX_COMMANDS} commands");
        return Err(Problem::new("commands", reason));
    }

    let mut names = HashSet::new();
    sent.iter()
        .enumerate()
        .map(|(index, sent)| {
            let here = format!("commands[{index}]");
            let sent = object(sent, &here)?;
            let (name, description) = named(sent, &here, &mut names, "command")?;
            Ok(Sent {
                name,
                description,
                options: options(
                    sent.get("options"),
                    &format!("{here}.options"),
                    Level::Command,
                )?,
                required_permissions: permissions(sent, &here)?,
            })
        })
        .collect()
}

fn object<'a>(sent: &'a Value, here: &str) -> Checked<&'a Map<String, Value>> {
    sent.as_object()
        .ok_or_else(|| Problem::new(here, "must be an object"))
}

/// The name and description of something, whose name no other in its list has.
fn named<'a>(
    sent: &'a Map<String, Value>,
    here: &str,
    names: &mut HashSet<&'a str>,
    what: &str,
) -> Checked<(String, String)> {
    let field = format!("{here}.name");
    let is_name = |name: &&str| {
        (1..=NAME_MAX).contains(&name.len())
            && name
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
    };
    let Some(name) = sent.get("name").and_then(Value::as_str).filter(is_name) else {
        let reason = "must be 1 to 32 characters of a-z, 0-9, _ and -";
        return Err(Problem::new(field, reason));
    };
    if !names.insert(name) {
        return Err(Problem::new(field, format!("duplicate {what} name")));
    }

    let description = short_text(sent.get("description"), &format!("{here}.description"))?;
    Ok((name.to_owned(), description))
}

fn short_text(sent: Option<&Value>, field: &str) -> Checked<String> {
    let text = sent.and_then(Value::as_str).unwrap_or_default().trim();
    if (1..=DESCRIPTION_MAX).contains(&length(text)) {
        Ok(text.to_owned())
    } else {
        let reason = format!("must be 1 to {DESCRIPTION_MAX} characters");
        Err(Problem::new(field, reason))
    }
}

/// As JavaScript counts, which is what the libraries of bots check with.
pub(super) fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// What is asked of the people who use something: a mask or the names of permissions.
fn permissions(sent: &Map<String, Value>, here: &str) -> Checked<Option<Permissions>> {
    let field = format!("{here}.requiredPermissions");
    let asked = match sent.get("requiredPermissions") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(names)) => {
            let mut asked = Permissions::empty();
            for (index, name) in names.iter().enumerate() {
                asked |= name
                    .as_str()
                    .and_then(Permissions::from_name)
                    .ok_or_else(|| {
                        Problem::new(format!("{field}[{index}]"), "must be a permission name")
                    })?;
            }
            asked
        }
        Some(mask) => mask
            .as_str()
            .and_then(|mask| Permissions::parse_wire(mask).ok())
            .ok_or_else(|| {
                let reason = "must be a decimal permission mask or a list of permission names";
                Problem::new(field.clone(), reason)
            })?,
    };

    if !Permissions::all().contains(asked) {
        return Err(Problem::new(
            field,
            "names a permission that does not exist",
        ));
    }
    Ok(Some(asked).filter(|asked| !asked.is_empty()))
}

fn options(sent: Option<&Value>, path: &str, level: Level) -> Checked<Vec<CommandOption>> {
    let of_a_group = || Problem::new(path, format!("must hold 1 to {MAX_STEPS} subcommands"));
    let Some(sent) = sent else {
        return if level == Level::Group {
            Err(of_a_group())
        } else {
            Ok(Vec::new())
        };
    };
    let Value::Array(sent) = sent else {
        return Err(Problem::new(path, "must be an array"));
    };

    let holds_steps =
        level == Level::Group || (level == Level::Command && sent.iter().any(is_step));
    if level == Level::Group && !(1..=MAX_STEPS).contains(&sent.len()) {
        return Err(of_a_group());
    }
    if holds_steps && sent.len() > MAX_STEPS {
        let reason = format!("at most {MAX_STEPS} subcommands and groups");
        return Err(Problem::new(path, reason));
    }
    if !holds_steps && sent.len() > MAX_VALUES {
        return Err(Problem::new(path, format!("at most {MAX_VALUES} options")));
    }

    let mut names = HashSet::new();
    let mut options: Vec<CommandOption> = Vec::with_capacity(sent.len());
    for (index, sent) in sent.iter().enumerate() {
        let here = format!("{path}[{index}]");
        let option = option(object(sent, &here)?, &here, &mut names, level, holds_steps)?;
        if option.required && options.last().is_some_and(|before| !before.required) {
            let reason = "required options must come before optional ones";
            return Err(Problem::new(format!("{here}.required"), reason));
        }
        options.push(option);
    }
    Ok(options)
}

fn is_step(sent: &Value) -> bool {
    kind_of(sent.get("type")).is_some_and(OptionKind::is_step)
}

fn kind_of(sent: Option<&Value>) -> Option<OptionKind> {
    OptionKind::named(sent?.as_str()?)
}

fn option<'a>(
    sent: &'a Map<String, Value>,
    here: &str,
    names: &mut HashSet<&'a str>,
    level: Level,
    among_steps: bool,
) -> Checked<CommandOption> {
    let (name, description) = named(sent, here, names, "option")?;
    let of_kind = |reason: String| Problem::new(format!("{here}.type"), reason);
    let kind = kind_of(sent.get("type")).ok_or_else(|| {
        let known = OptionKind::ALL.map(OptionKind::name).join(", ");
        of_kind(format!("must be one of {known}"))
    })?;
    if level == Level::Group && kind != OptionKind::Subcommand {
        return Err(of_kind("a group holds subcommands only".to_owned()));
    }
    if level == Level::Subcommand && kind.is_step() {
        return Err(of_kind("a subcommand holds value options only".to_owned()));
    }
    if among_steps != kind.is_step() {
        let reason = "subcommands and groups cannot sit beside value options";
        return Err(of_kind(reason.to_owned()));
    }

    let option = CommandOption {
        name,
        description,
        kind,
        required: flag(sent, here, "required")?,
        min_value: None,
        max_value: None,
        min_length: None,
        max_length: None,
        channel_types: None,
        strict_choices: false,
        choices: None,
        options: None,
        required_permissions: None,
    };
    if kind.is_step() {
        step(sent, here, option)
    } else {
        value(sent, here, option)
    }
}

fn flag(sent: &Map<String, Value>, here: &str, name: &str) -> Checked<bool> {
    match sent.get(name) {
        None => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(Problem::new(format!("{here}.{name}"), "must be a boolean")),
    }
}

/// A subcommand or a group.
fn step(sent: &Map<String, Value>, here: &str, option: CommandOption) -> Checked<CommandOption> {
    let not_allowed = |field: &str| {
        let reason = format!("not allowed for a {}", option.kind.name());
        Err(Problem::new(format!("{here}.{field}"), reason))
    };
    if option.required {
        return not_allowed("required");
    }
    let required_permissions = permissions(sent, here)?;
    if let Some(field) = OF_VALUES.iter().find(|field| sent.contains_key(**field)) {
        return not_allowed(field);
    }

    let level = if option.kind == OptionKind::Subcommand {
        Level::Subcommand
    } else {
        Level::Group
    };
    let held = options(sent.get("options"), &format!("{here}.options"), level)?;
    Ok(CommandOption {
        options: Some(held),
        required_permissions,
        ..option
    })
}

fn value(sent: &Map<String, Value>, here: &str, option: CommandOption) -> Checked<CommandOption> {
    for field in ["options", "requiredPermissions"] {
        if sent.contains_key(field) {
            return Err(not_for(&option, here, field));
        }
    }

    let option = with_text_limits(sent, here, with_number_limits(sent, here, option)?)?;
    let option = CommandOption {
        channel_types: channel_types(sent, here, &option)?,
        ..option
    };
    let strict_choices = flag(sent, here, "strictChoices")?;
    if sent.contains_key("strictChoices") && !sent.contains_key("choices") {
        return Err(Problem::new(
            format!("{here}.strictChoices"),
            "needs choices",
        ));
    }
    Ok(CommandOption {
        choices: choices(sent, here, &option)?,
        strict_choices,
        ..option
    })
}

/// The refusal of something that a value of this kind does not have.
fn not_for(option: &CommandOption, here: &str, field: &str) -> Problem {
    let reason = format!("not allowed for a {} option", option.kind.name());
    Problem::new(format!("{here}.{field}"), reason)
}

fn with_number_limits(
    sent: &Map<String, Value>,
    here: &str,
    option: CommandOption,
) -> Checked<CommandOption> {
    let limit = |field: &str| {
        let Some(sent) = sent.get(field) else {
            return Ok(None);
        };
        if !option.kind.is_number() {
            return Err(not_for(&option, here, field));
        }
        number(sent, option.kind)
            .map(Some)
            .ok_or_else(|| Problem::new(format!("{here}.{field}"), kind_of_number(option.kind)))
    };

    let (min_value, max_value) = (limit("minValue")?, limit("maxValue")?);
    if let (Some(min), Some(max)) = (&min_value, &max_value)
        && is_less(max, min)
    {
        let reason = "must not be greater than maxValue";
        return Err(Problem::new(format!("{here}.minValue"), reason));
    }
    Ok(CommandOption {
        min_value,
        max_value,
        ..option
    })
}

pub(super) const fn kind_of_number(kind: OptionKind) -> &'static str {
    if matches!(kind, OptionKind::Integer) {
        "must be a safe integer"
    } else {
        "must be a finite number"
    }
}

fn with_text_limits(
    sent: &Map<String, Value>,
    here: &str,
    option: CommandOption,
) -> Checked<CommandOption> {
    let limit = |field: &str, least: usize| {
        let Some(sent) = sent.get(field) else {
            return Ok(None);
        };
        if option.kind != OptionKind::String {
            return Err(not_for(&option, here, field));
        }
        number(sent, OptionKind::Integer)
            .and_then(|limit| usize::try_from(limit.as_u64()?).ok())
            .filter(|limit| (least..=TEXT_MAX).contains(limit))
            .map(Some)
            .ok_or_else(|| {
                let reason = format!("must be an integer from {least} to {TEXT_MAX}");
                Problem::new(format!("{here}.{field}"), reason)
            })
    };

    let (min_length, max_length) = (limit("minLength", 0)?, limit("maxLength", 1)?);
    if let (Some(min), Some(max)) = (min_length, max_length)
        && min > max
    {
        let reason = "must not be greater than maxLength";
        return Err(Problem::new(format!("{here}.minLength"), reason));
    }
    Ok(CommandOption {
        min_length,
        max_length,
        ..option
    })
}

fn channel_types(
    sent: &Map<String, Value>,
    here: &str,
    option: &CommandOption,
) -> Checked<Option<Vec<ChannelKind>>> {
    const FIELD: &str = "channelTypes";
    let Some(sent) = sent.get(FIELD) else {
        return Ok(None);
    };
    if option.kind != OptionKind::Channel {
        return Err(not_for(option, here, FIELD));
    }

    let kinds: Option<Vec<ChannelKind>> = serde_json::from_value(sent.clone()).ok();
    kinds
        .filter(|kinds| match kinds.as_slice() {
            [_] => true,
            [one, other] => one != other,
            _ => false,
        })
        .map(Some)
        .ok_or_else(|| {
            let reason = "must be a non-empty list of distinct text, voice";
            Problem::new(format!("{here}.{FIELD}"), reason)
        })
}

fn choices(
    sent: &Map<String, Value>,
    here: &str,
    option: &CommandOption,
) -> Checked<Option<Vec<Choice>>> {
    const FIELD: &str = "choices";
    let Some(sent) = sent.get(FIELD) else {
        return Ok(None);
    };
    if !option.kind.has_choices() {
        return Err(not_for(option, here, FIELD));
    }
    let field = format!("{here}.{FIELD}");
    let Value::Array(sent) = sent else {
        return Err(Problem::new(field, "must be an array"));
    };
    if !(1..=MAX_CHOICES).contains(&sent.len()) {
        let reason = format!("must hold 1 to {MAX_CHOICES} choices");
        return Err(Problem::new(field, reason));
    }

    let mut choices: Vec<Choice> = Vec::with_capacity(sent.len());
    for (index, sent) in sent.iter().enumerate() {
        let here = format!("{field}[{index}]");
        let choice = choice(sent, &here, option)?;
        if choices
            .iter()
            .any(|other| choice.value.is_same(&other.value))
        {
            let reason = "duplicate choice value";
            return Err(Problem::new(format!("{here}.value"), reason));
        }
        choices.push(choice);
    }
    Ok(Some(choices))
}

fn choice(sent: &Value, here: &str, option: &CommandOption) -> Checked<Choice> {
    let sent = object(sent, here)?;
    let name = short_text(sent.get("name"), &format!("{here}.name"))?;
    let of_value = |reason: String| Problem::new(format!("{here}.value"), reason);

    let value = sent.get("value").unwrap_or(&Value::Null);
    let value = if option.kind == OptionKind::String {
        value
            .as_str()
            .filter(|text| (1..=DESCRIPTION_MAX).contains(&length(text)))
            .map(|text| ChoiceValue::Text(text.to_owned()))
            .ok_or_else(|| {
                of_value(format!(
                    "must be a string of 1 to {DESCRIPTION_MAX} characters"
                ))
            })?
    } else {
        number(value, option.kind)
            .map(ChoiceValue::Number)
            .ok_or_else(|| of_value(kind_of_number(option.kind).to_owned()))?
    };
    outside_limits(option, &value)
        .map_or(Ok(Choice { name, value }), |reason| Err(of_value(reason)))
}

/// Why the option itself would not take one of its choices.
fn outside_limits(option: &CommandOption, value: &ChoiceValue) -> Option<String> {
    match value {
        ChoiceValue::Number(number) => outside_range(option, number),
        ChoiceValue::Text(text) => {
            let length = length(text);
            match (option.min_length, option.max_length) {
                (Some(min), _) if length < min => {
                    Some(format!("must be at least minLength ({min}) characters"))
                }
                (_, Some(max)) if length > max => {
                    Some(format!("must be at most maxLength ({max}) characters"))
                }
                _ => None,
            }
        }
    }
}

fn outside_range(option: &CommandOption, number: &Number) -> Option<String> {
    match (&option.min_value, &option.max_value) {
        (Some(min), _) if is_less(number, min) => {
            Some(format!("must be at least minValue ({min})"))
        }
        (_, Some(max)) if is_less(max, number) => Some(format!("must be at most maxValue ({max})")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    /// A command with these options.
    fn with(options: &Value) -> Value {
        json!([{ "name": "music", "description": "Music", "options": options }])
    }

    fn value_option(more: &Value) -> Value {
        let mut option = json!({ "name": "x", "description": "X", "type": "string" });
        for (field, value) in more.as_object().unwrap() {
            option[field] = value.clone();
        }
        option
    }

    #[track_caller]
    fn problem(sent: &Value) -> (String, String) {
        let problem = commands(sent).unwrap_err();
        (problem.field, problem.reason)
    }

    #[test]
    fn steps_are_stored_with_their_values_and_are_never_required() {
        let sent = with(&json!([
            { "name": "play", "description": " Play ", "type": "subcommand", "options": [
                { "name": "query", "description": "What", "type": "string", "required": true }] },
            { "name": "queue", "description": "Queue", "type": "subcommand_group", "requiredPermissions": ["KICK_MEMBERS"],
              "options": [{ "name": "clear", "description": "Empty", "type": "subcommand" }] },
        ]));

        let stored = serde_json::to_string(&commands(&sent).unwrap()[0].options).unwrap();

        assert_eq!(
            stored,
            concat!(
                r#"[{"name":"play","description":"Play","type":"subcommand","required":false,"#,
                r#""options":[{"name":"query","description":"What","type":"string","required":true}]},"#,
                r#"{"name":"queue","description":"Queue","type":"subcommand_group","required":false,"#,
                r#""options":[{"name":"clear","description":"Empty","type":"subcommand","required":false,"options":[]}],"#,
                r#""requiredPermissions":"64"}]"#,
            )
        );
    }

    #[test]
    fn a_whole_number_is_an_integer_however_it_is_written() {
        let sent = with(&json!([value_option(
            &json!({ "type": "integer", "minValue": 1.0, "maxValue": 5, "strictChoices": true,
                    "choices": [{ "name": "two", "value": 2.0 }] })
        )]));

        let option = &commands(&sent).unwrap()[0].options[0];

        assert_eq!(
            serde_json::to_value(option).unwrap(),
            json!({ "name": "x", "description": "X", "type": "integer", "required": false, "minValue": 1, "maxValue": 5,
                    "strictChoices": true, "choices": [{ "name": "two", "value": 2 }] })
        );
    }

    #[rstest]
    #[case(json!({}), "commands", "must be an array")]
    #[case(json!([5]), "commands[0]", "must be an object")]
    #[case(json!([{ "name": "Music", "description": "x" }]), "commands[0].name", "must be 1 to 32 characters of a-z, 0-9, _ and -")]
    #[case(json!([{ "name": "a", "description": " " }]), "commands[0].description", "must be 1 to 100 characters")]
    #[case(json!([{ "name": "a", "description": "x" }, { "name": "a", "description": "x" }]), "commands[1].name", "duplicate command name")]
    #[case(json!([{ "name": "a", "description": "x", "options": null }]), "commands[0].options", "must be an array")]
    #[case(json!([{ "name": "a", "description": "x", "requiredPermissions": ["FLY"] }]), "commands[0].requiredPermissions[0]", "must be a permission name")]
    #[case(json!([{ "name": "a", "description": "x", "requiredPermissions": "02" }]), "commands[0].requiredPermissions", "must be a decimal permission mask or a list of permission names")]
    #[case(json!([{ "name": "a", "description": "x", "requiredPermissions": "4294967296" }]), "commands[0].requiredPermissions", "names a permission that does not exist")]
    fn a_wrong_command_is_named(#[case] sent: Value, #[case] field: &str, #[case] reason: &str) {
        assert_eq!(problem(&sent), (field.to_owned(), reason.to_owned()));
    }

    #[rstest]
    #[case(json!({ "type": "text" }), "type", "must be one of string, integer, number, boolean, user, channel, role, subcommand, subcommand_group")]
    #[case(json!({ "required": 1 }), "required", "must be a boolean")]
    #[case(json!({ "options": [] }), "options", "not allowed for a string option")]
    #[case(json!({ "requiredPermissions": "2" }), "requiredPermissions", "not allowed for a string option")]
    #[case(json!({ "minValue": 1 }), "minValue", "not allowed for a string option")]
    #[case(json!({ "type": "integer", "maxValue": 1.5 }), "maxValue", "must be a safe integer")]
    #[case(json!({ "type": "number", "minValue": 2, "maxValue": 1 }), "minValue", "must not be greater than maxValue")]
    #[case(json!({ "type": "user", "maxLength": 5 }), "maxLength", "not allowed for a user option")]
    #[case(json!({ "maxLength": 0 }), "maxLength", "must be an integer from 1 to 2000")]
    #[case(json!({ "minLength": 2001 }), "minLength", "must be an integer from 0 to 2000")]
    #[case(json!({ "minLength": 5, "maxLength": 4 }), "minLength", "must not be greater than maxLength")]
    #[case(json!({ "type": "channel", "channelTypes": [] }), "channelTypes", "must be a non-empty list of distinct text, voice")]
    #[case(json!({ "type": "channel", "channelTypes": ["text", "text"] }), "channelTypes", "must be a non-empty list of distinct text, voice")]
    #[case(json!({ "channelTypes": ["text"] }), "channelTypes", "not allowed for a string option")]
    #[case(json!({ "strictChoices": true }), "strictChoices", "needs choices")]
    #[case(json!({ "type": "boolean", "choices": [] }), "choices", "not allowed for a boolean option")]
    #[case(json!({ "choices": [] }), "choices", "must hold 1 to 25 choices")]
    #[case(json!({ "choices": [{ "name": "a", "value": 1 }] }), "choices[0].value", "must be a string of 1 to 100 characters")]
    #[case(json!({ "maxLength": 1, "choices": [{ "name": "a", "value": "ab" }] }), "choices[0].value", "must be at most maxLength (1) characters")]
    #[case(json!({ "type": "integer", "minValue": 3, "choices": [{ "name": "a", "value": 1 }] }), "choices[0].value", "must be at least minValue (3)")]
    #[case(json!({ "choices": [{ "name": "a", "value": "x" }, { "name": "b", "value": "x" }] }), "choices[1].value", "duplicate choice value")]
    fn a_wrong_value_is_named(#[case] more: Value, #[case] field: &str, #[case] reason: &str) {
        let sent = with(&json!([value_option(&more)]));

        assert_eq!(
            problem(&sent),
            (format!("commands[0].options[0].{field}"), reason.to_owned())
        );
    }

    #[rstest]
    #[case(json!([{ "name": "a", "description": "x", "type": "subcommand" }, { "name": "b", "description": "x", "type": "string" }]),
        "[1].type", "subcommands and groups cannot sit beside value options")]
    #[case(json!([{ "name": "a", "description": "x", "type": "subcommand", "required": true }]),
        "[0].required", "not allowed for a subcommand")]
    #[case(json!([{ "name": "a", "description": "x", "type": "subcommand", "choices": [] }]),
        "[0].choices", "not allowed for a subcommand")]
    #[case(json!([{ "name": "a", "description": "x", "type": "subcommand", "options": [{ "name": "b", "description": "x", "type": "subcommand" }] }]),
        "[0].options[0].type", "a subcommand holds value options only")]
    #[case(json!([{ "name": "a", "description": "x", "type": "subcommand_group" }]),
        "[0].options", "must hold 1 to 25 subcommands")]
    #[case(json!([{ "name": "a", "description": "x", "type": "subcommand_group", "options": [{ "name": "b", "description": "x", "type": "string" }] }]),
        "[0].options[0].type", "a group holds subcommands only")]
    #[case(json!([{ "name": "a", "description": "x", "type": "string" }, { "name": "b", "description": "x", "type": "string", "required": true }]),
        "[1].required", "required options must come before optional ones")]
    fn a_wrong_step_is_named(#[case] options: Value, #[case] field: &str, #[case] reason: &str) {
        assert_eq!(
            problem(&with(&options)),
            (format!("commands[0].options{field}"), reason.to_owned())
        );
    }

    #[test]
    fn values_and_steps_are_counted_apart() {
        let list = |kind: &str, count: usize| {
            let options: Vec<_> = (0..count)
                .map(|number| json!({ "name": format!("o{number}"), "description": "x", "type": kind }))
                .collect();
            with(&json!(options))
        };

        assert!(commands(&list("string", 10)).is_ok());
        assert_eq!(problem(&list("string", 11)).1, "at most 10 options");
        assert!(commands(&list("subcommand", 25)).is_ok());
        assert_eq!(
            problem(&list("subcommand", 26)).1,
            "at most 25 subcommands and groups"
        );
    }
}
