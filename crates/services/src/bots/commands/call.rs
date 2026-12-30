//! Whether what somebody typed fits what a bot said about its command.

use serde_json::{Map, Value};
use veyvox_domain::permissions::Permissions;
use veyvox_protocol::{
    ErrorCode,
    commands::{ChoiceValue, CommandOption, OptionKind, holds_steps},
};

use super::{
    TEXT_MAX,
    check::{Problem, kind_of_number, length},
    definition::{is_less, number},
};
use crate::Refusal;

/// The end of the path somebody took through a command.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Leaf<'a> {
    /// The words after the name of the command.
    pub path: Vec<String>,
    /// The values it takes.
    pub options: &'a [CommandOption],
    /// What the steps ask for, besides the command.
    pub needed: Permissions,
}

/// Follows the path in `sent`. A command with subcommands needs one, any other none.
pub(super) fn follow<'a>(
    options: &'a [CommandOption],
    sent: Option<&Value>,
) -> Result<Leaf<'a>, Problem> {
    let problem = |reason: String| Err(Problem::new("subcommand", reason));
    let is_left_out = match sent {
        None | Some(Value::Null) => true,
        Some(sent) => sent.as_array().is_some_and(Vec::is_empty),
    };
    if !holds_steps(options) {
        return if is_left_out {
            Ok(Leaf {
                path: Vec::new(),
                options,
                needed: Permissions::empty(),
            })
        } else {
            problem("this command has no subcommands".to_owned())
        };
    }
    let Some(sent) = sent.filter(|_| !is_left_out) else {
        return problem(format!("is required: one of {}", names(options)));
    };

    let path: Option<Vec<String>> = serde_json::from_value(sent.clone()).ok();
    let (path, first, second) = match path {
        Some(path) => match path.as_slice() {
            [first] => (path.clone(), first.clone(), None),
            [first, second] => (path.clone(), first.clone(), Some(second.clone())),
            _ => return problem("must be a list of one or two names".to_owned()),
        },
        None => return problem("must be a list of one or two names".to_owned()),
    };
    let Some(first) = find(options, &first) else {
        return problem(format!("must start with one of {}", names(options)));
    };
    let inner = first.options.as_deref().unwrap_or_default();
    let needed = first.required_permissions.unwrap_or_default();

    if first.kind == OptionKind::Subcommand {
        return if second.is_none() {
            Ok(Leaf {
                path,
                options: inner,
                needed,
            })
        } else {
            problem(format!("{} is a subcommand, not a group", first.name))
        };
    }
    let Some(leaf) = second.and_then(|second| find(inner, &second)) else {
        return problem(format!("{} needs one of {}", first.name, names(inner)));
    };
    Ok(Leaf {
        path,
        options: leaf.options.as_deref().unwrap_or_default(),
        needed: needed | leaf.required_permissions.unwrap_or_default(),
    })
}

fn find<'a>(options: &'a [CommandOption], name: &str) -> Option<&'a CommandOption> {
    options.iter().find(|option| option.name == name)
}

fn names(options: &[CommandOption]) -> String {
    let names: Vec<_> = options.iter().map(|option| option.name.as_str()).collect();
    names.join(", ")
}

/// Refuses whoever does not have all of `needed`. Nobody has a permission in a direct
/// conversation, where `held` is `None`.
pub(super) fn need(held: Option<Permissions>, needed: Permissions) -> Result<(), Refusal> {
    let missing = match held {
        Some(held) if held.allows(needed) => return Ok(()),
        Some(held) => needed - held,
        None => needed,
    };
    if missing.is_empty() {
        return Ok(());
    }

    let names: Vec<_> = missing.iter_names().map(|(name, _)| name).collect();
    Err(Refusal::new(ErrorCode::MissingPermission).with("permission", names.join(", ")))
}

/// The options of a command as somebody sees them, or `None` if it is not for them.
/// Steps they may not take are left out, and with the last one goes the command.
pub(super) fn visible(
    options: Vec<CommandOption>,
    needed: Option<Permissions>,
    held: Option<Permissions>,
) -> Option<Vec<CommandOption>> {
    let is_allowed = |needed: Option<Permissions>| need(held, needed.unwrap_or_default()).is_ok();
    if !is_allowed(needed) {
        return None;
    }
    if !holds_steps(&options) {
        return Some(options);
    }

    let steps: Vec<_> = options
        .into_iter()
        .filter(|step| is_allowed(step.required_permissions))
        .filter_map(|mut step| {
            if step.kind == OptionKind::SubcommandGroup {
                let inner = step.options.as_mut()?;
                inner.retain(|step| is_allowed(step.required_permissions));
                if inner.is_empty() {
                    return None;
                }
            }
            Some(step)
        })
        .collect();
    (!steps.is_empty()).then_some(steps)
}

/// The values a bot gets. `look_up` finds what an id names, or says why it names
/// nothing here.
pub(super) fn values<E: From<Problem>>(
    options: &[CommandOption],
    sent: Option<&Value>,
    mut look_up: impl FnMut(&CommandOption, &str) -> Result<Option<String>, E>,
) -> Result<Map<String, Value>, E> {
    let nothing = Map::new();
    let sent = match sent {
        None | Some(Value::Null) => &nothing,
        Some(Value::Object(sent)) => sent,
        Some(_) => return Err(Problem::new("options", "must be an object").into()),
    };
    if let Some(unknown) = sent.keys().find(|name| find(options, name).is_none()) {
        let reason = "is not an option of this command";
        return Err(Problem::new(format!("options.{unknown}"), reason).into());
    }

    let mut values = Map::new();
    for option in options {
        let problem = |reason: String| Problem::new(format!("options.{}", option.name), reason);
        let Some(sent) = sent.get(&option.name).filter(|sent| !sent.is_null()) else {
            if option.required {
                return Err(problem("is required".to_owned()).into());
            }
            continue;
        };

        let value = value(option, sent).map_err(problem)?;
        if matches!(
            option.kind,
            OptionKind::User | OptionKind::Channel | OptionKind::Role
        ) && let Some(reason) = look_up(option, value.as_str().unwrap_or_default())?
        {
            return Err(problem(reason).into());
        }
        if option.strict_choices && !is_choice(option, &value) {
            return Err(problem("must be one of the listed choices".to_owned()).into());
        }
        values.insert(option.name.clone(), value);
    }
    Ok(values)
}

fn value(option: &CommandOption, sent: &Value) -> Result<Value, String> {
    match option.kind {
        OptionKind::String => {
            let (min, max) = (
                option.min_length.unwrap_or(1),
                option.max_length.unwrap_or(TEXT_MAX),
            );
            sent.as_str()
                .filter(|text| (min..=max).contains(&length(text)))
                .map(Value::from)
                .ok_or_else(|| format!("must be a string of {min} to {max} characters"))
        }
        OptionKind::Integer | OptionKind::Number => {
            let number = number(sent, option.kind).ok_or(kind_of_number(option.kind))?;
            match (&option.min_value, &option.max_value) {
                (Some(min), _) if is_less(&number, min) => Err(format!("must be at least {min}")),
                (_, Some(max)) if is_less(max, &number) => Err(format!("must be at most {max}")),
                _ => Ok(number.into()),
            }
        }
        OptionKind::Boolean => sent
            .as_bool()
            .map(Value::from)
            .ok_or_else(|| "must be a boolean".to_owned()),
        OptionKind::User | OptionKind::Channel | OptionKind::Role => sent
            .as_str()
            .filter(|id| !id.is_empty())
            .map(Value::from)
            .ok_or_else(|| format!("must be the id of a {}", option.kind.name())),
        // A path ends at values, so this is never asked.
        OptionKind::Subcommand | OptionKind::SubcommandGroup => {
            Err("is not an option of this command".to_owned())
        }
    }
}

fn is_choice(option: &CommandOption, value: &Value) -> bool {
    let value = match value {
        Value::Number(number) => ChoiceValue::Number(number.clone()),
        Value::String(text) => ChoiceValue::Text(text.clone()),
        _ => return false,
    };
    option
        .choices
        .iter()
        .flatten()
        .any(|choice| choice.value.is_same(&value))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn options(sent: Value) -> Vec<CommandOption> {
        serde_json::from_value(sent).unwrap()
    }

    fn music() -> Vec<CommandOption> {
        options(json!([
            { "name": "play", "description": "x", "type": "subcommand", "options": [
                { "name": "query", "description": "x", "type": "string", "required": true }] },
            { "name": "queue", "description": "x", "type": "subcommand_group", "requiredPermissions": "2048", "options": [
                { "name": "clear", "description": "x", "type": "subcommand", "requiredPermissions": "64", "options": [] },
                { "name": "show", "description": "x", "type": "subcommand", "options": [] }] },
        ]))
    }

    #[test]
    fn a_path_ends_at_a_subcommand_and_asks_for_what_its_steps_do() {
        let music = music();

        let play = follow(&music, Some(&json!(["play"]))).unwrap();
        let clear = follow(&music, Some(&json!(["queue", "clear"]))).unwrap();

        assert_eq!(play.options[0].name, "query");
        assert_eq!(clear.path, ["queue", "clear"]);
        assert_eq!(
            clear.needed,
            Permissions::MANAGE_MESSAGES | Permissions::KICK_MEMBERS
        );
    }

    #[rstest]
    #[case(None, "is required: one of play, queue")]
    #[case(Some(json!([])), "is required: one of play, queue")]
    #[case(Some(json!("play")), "must be a list of one or two names")]
    #[case(Some(json!(["a", "b", "c"])), "must be a list of one or two names")]
    #[case(Some(json!(["stop"])), "must start with one of play, queue")]
    #[case(Some(json!(["play", "x"])), "play is a subcommand, not a group")]
    #[case(Some(json!(["queue"])), "queue needs one of clear, show")]
    #[case(Some(json!(["queue", "x"])), "queue needs one of clear, show")]
    fn a_wrong_path_is_refused_and_says_what_there_is(
        #[case] sent: Option<Value>,
        #[case] reason: &str,
    ) {
        assert_eq!(
            follow(&music(), sent.as_ref()),
            Err(Problem::new("subcommand", reason))
        );
    }

    #[test]
    fn a_command_without_subcommands_has_no_path() {
        assert_eq!(
            follow(&[], Some(&json!(["play"]))),
            Err(Problem::new(
                "subcommand",
                "this command has no subcommands"
            ))
        );
        assert_eq!(follow(&[], Some(&json!([]))).unwrap().path, [""; 0]);
    }

    #[test]
    fn steps_somebody_may_not_take_are_hidden_and_with_the_last_one_the_command() {
        let names = |held: Option<Permissions>| {
            visible(music(), None, held).map(|steps| {
                steps
                    .iter()
                    .map(|step| (step.name.clone(), step.options.as_ref().map_or(0, Vec::len)))
                    .collect::<Vec<_>>()
            })
        };
        let both = |inner| Some(vec![("play".to_owned(), 1), ("queue".to_owned(), inner)]);

        assert_eq!(names(None), Some(vec![("play".to_owned(), 1)]));
        assert_eq!(names(Some(Permissions::MANAGE_MESSAGES)), both(1));
        assert_eq!(names(Some(Permissions::ADMINISTRATOR)), both(2));
        let only_queue = music().split_off(1);
        assert_eq!(visible(only_queue, None, None), None);
        assert_eq!(
            visible(Vec::new(), Some(Permissions::KICK_MEMBERS), None),
            None
        );
    }

    #[test]
    fn what_is_missing_is_named() {
        let needed = Permissions::KICK_MEMBERS | Permissions::MANAGE_MESSAGES;

        let refusal = need(Some(Permissions::VIEW_CHANNEL), needed).unwrap_err();

        assert_eq!(
            refusal.details["permission"],
            "KICK_MEMBERS, MANAGE_MESSAGES"
        );
        assert_eq!(need(None, Permissions::empty()), Ok(()));
        assert_eq!(need(Some(Permissions::ADMINISTRATOR), needed), Ok(()));
    }

    fn check(option: Value, sent: &Value) -> Result<Map<String, Value>, Problem> {
        let mut option = option;
        option["name"] = json!("x");
        option["description"] = json!("x");
        values(&options(json!([option])), Some(sent), |_, id| {
            Ok((id == "0").then(|| "is nowhere".to_owned()))
        })
    }

    #[rstest]
    #[case(json!({ "type": "string" }), json!("a"), json!("a"))]
    #[case(json!({ "type": "string", "minLength": 0 }), json!(""), json!(""))]
    #[case(json!({ "type": "integer", "minValue": 1, "maxValue": 5 }), json!(5.0), json!(5))]
    #[case(json!({ "type": "number" }), json!(1.5), json!(1.5))]
    #[case(json!({ "type": "boolean" }), json!(false), json!(false))]
    #[case(json!({ "type": "role" }), json!("7"), json!("7"))]
    #[case::only_a_suggestion(json!({ "type": "integer", "choices": [{ "name": "a", "value": 1 }] }), json!(2), json!(2))]
    fn a_value_that_fits_goes_to_the_bot(
        #[case] option: Value,
        #[case] sent: Value,
        #[case] expected: Value,
    ) {
        let values = check(option, &json!({ "x": sent })).unwrap();

        assert_eq!(Value::Object(values), json!({ "x": expected }));
    }

    #[rstest]
    #[case(json!({ "type": "string" }), json!(""), "must be a string of 1 to 2000 characters")]
    #[case(json!({ "type": "string", "maxLength": 2 }), json!("abc"), "must be a string of 1 to 2 characters")]
    #[case(json!({ "type": "integer" }), json!(1.5), "must be a safe integer")]
    #[case(json!({ "type": "integer", "minValue": 2 }), json!(1), "must be at least 2")]
    #[case(json!({ "type": "number", "maxValue": 1.5 }), json!(2), "must be at most 1.5")]
    #[case(json!({ "type": "boolean" }), json!("true"), "must be a boolean")]
    #[case(json!({ "type": "user" }), json!(5), "must be the id of a user")]
    #[case(json!({ "type": "user" }), json!("0"), "is nowhere")]
    #[case(json!({ "type": "string", "strictChoices": true, "choices": [{ "name": "a", "value": "a" }] }), json!("b"), "must be one of the listed choices")]
    #[case(json!({ "type": "string", "required": true }), json!(null), "is required")]
    fn a_value_that_does_not_fit_is_refused(
        #[case] option: Value,
        #[case] sent: Value,
        #[case] reason: &str,
    ) {
        assert_eq!(
            check(option, &json!({ "x": sent })),
            Err(Problem::new("options.x", reason))
        );
    }

    #[test]
    fn a_value_nobody_asked_for_is_refused() {
        let option = json!({ "type": "string" });

        assert_eq!(
            check(option.clone(), &json!({ "y": 1 })),
            Err(Problem::new(
                "options.y",
                "is not an option of this command"
            ))
        );
        assert_eq!(
            check(option, &json!([])),
            Err(Problem::new("options", "must be an object"))
        );
    }
}
