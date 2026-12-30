//! The rows of the list over the field.

use std::{collections::BTreeSet, sync::Arc};

use veyvox_client::{
    commands::{Listing, Offer, Row, begun, head, remaining, rows, space, steps},
    world::{World, spaces::JoinedSpace},
};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{
    ChannelKind,
    commands::{CommandOption, OptionKind},
};

use crate::talk::{
    mentions::{Candidate, people},
    people::space_of,
};

/// How many commands, steps, roles or channels are listed.
const MOST: usize = 25;
const MOST_OPTIONS: usize = 10;

/// One row. Picking it writes something into the draft.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Choice {
    Command(Row),
    Step(CommandOption),
    Option(CommandOption),
    Value(Value),
}

/// Something a value can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Value {
    /// What tells it from the others.
    pub(super) key: String,
    pub(super) label: String,
    pub(super) detail: Option<String>,
    /// What is written into the draft.
    written: String,
}

impl Value {
    fn plain(text: &str) -> Self {
        Self {
            key: text.to_owned(),
            label: text.to_owned(),
            detail: None,
            written: text.to_owned(),
        }
    }
}

impl Choice {
    pub(super) fn key(&self) -> String {
        match self {
            Self::Command(row) => {
                format!("{} {}", row.listing.command.id, row.path.join(" "))
            }
            Self::Step(option) | Self::Option(option) => option.name.clone(),
            Self::Value(value) => value.key.clone(),
        }
    }

    /// The draft with this in it, and where the caret goes.
    pub(super) fn write(&self, draft: &str, offer: &Offer) -> (String, usize) {
        match (self, offer) {
            (Self::Command(row), _) => begun(&row.listing.command, &row.path, &row.options),
            (Self::Step(step), Offer::Steps { listing, .. }) => step_taken(draft, listing, step),
            (Self::Option(option), Offer::Options { listing, from, .. }) => {
                let written = format!("{}{}:", &draft[..*from], option.name);
                space(&written, &listing.command, written.len())
            }
            (Self::Value(value), Offer::Values { from, .. }) => {
                let written = format!("{}{}", &draft[..*from], value.written);
                let end = written.len();
                (written, end)
            }
            _ => (draft.to_owned(), draft.len()),
        }
    }
}

fn step_taken(draft: &str, listing: &Listing, step: &CommandOption) -> (String, usize) {
    let command = &listing.command;
    let mut path = head(draft, command, false).map_or_default(|head| head.path);
    path.push(step.name.clone());
    if step.kind == OptionKind::Subcommand {
        return begun(command, &path, step.options.as_deref().unwrap_or_default());
    }
    let draft = format!("/{} {} ", command.name, path.join(" "));
    let end = draft.len();
    (draft, end)
}

/// What an offer comes to. In a channel only `viewers` are listed, if it is known who they
/// are.
pub(super) fn choices(
    offer: &Offer,
    draft: &str,
    commands: &[Listing],
    world: &World,
    place: ConversationId,
    viewers: Option<&BTreeSet<UserId>>,
) -> Vec<Choice> {
    match offer {
        Offer::Commands { typed } => {
            let found = commands.iter();
            let found = found.filter(|it| it.command.name.contains(typed.as_str()));
            let rows = found.flat_map(|listing| rows(&Arc::clone(listing)));
            rows.take(MOST).map(Choice::Command).collect()
        }
        Offer::Steps { listing, typed } => {
            let steps = steps(draft, &listing.command, typed).into_iter();
            steps.take(MOST).cloned().map(Choice::Step).collect()
        }
        Offer::Options { listing, typed, .. } => {
            let options = remaining(draft, &listing.command).into_iter();
            let options = options.filter(|it| it.name.to_lowercase().starts_with(typed.as_str()));
            options
                .take(MOST_OPTIONS)
                .cloned()
                .map(Choice::Option)
                .collect()
        }
        Offer::Values { option, typed, .. } => {
            let values = values(option, typed, world, place, viewers).into_iter();
            values.map(Choice::Value).collect()
        }
    }
}

fn values(
    option: &CommandOption,
    typed: &str,
    world: &World,
    place: ConversationId,
    viewers: Option<&BTreeSet<UserId>>,
) -> Vec<Value> {
    let matches = |name: &str| name.to_lowercase().contains(typed);
    if let Some(choices) = option.choices.as_ref().filter(|it| !it.is_empty()) {
        // The list shows the name and writes it. The bot gets the value.
        let choices = choices.iter().filter_map(|choice| {
            let value = choice.value.to_string();
            let is_one = matches(&choice.name) || matches(&value);
            is_one.then(|| Value {
                key: value.clone(),
                label: choice.name.clone(),
                detail: (value != choice.name).then_some(value),
                written: quoted(&choice.name),
            })
        });
        return choices.collect();
    }

    match option.kind {
        OptionKind::Boolean => {
            let both = ["true", "false"].into_iter();
            let both = both.filter(|it| it.starts_with(typed));
            both.map(Value::plain).collect()
        }
        OptionKind::User => {
            let people = people(world, place, typed, viewers).into_iter();
            people.filter_map(|it| person(world, it)).collect()
        }
        OptionKind::Role => roles(world, place, &matches),
        OptionKind::Channel => channels(option, world, place, &matches),
        _ => Vec::new(),
    }
}

fn person(world: &World, candidate: Candidate) -> Option<Value> {
    let Candidate::Person { named, face, .. } = candidate else {
        return None;
    };
    let username = &world.person(face.id)?.username;
    Some(Value {
        key: face.id.to_string(),
        label: named.name,
        detail: Some(format!("@{username}")),
        written: format!("<@{}>", face.id),
    })
}

fn roles(world: &World, place: ConversationId, matches: &impl Fn(&str) -> bool) -> Vec<Value> {
    let roles = space_of(world, place).map(|space| space.roles.values());
    let roles = roles.into_iter().flatten();
    let mut roles: Vec<_> = roles.filter(|role| matches(&role.name)).collect();
    roles.sort_by_key(|role| std::cmp::Reverse(role.position));
    let roles = roles.into_iter().take(MOST);
    roles
        .map(|role| Value {
            key: role.id.to_string(),
            label: role.name.clone(),
            detail: None,
            written: format!("<@&{}>", role.id),
        })
        .collect()
}

fn channels(
    option: &CommandOption,
    world: &World,
    place: ConversationId,
    matches: &impl Fn(&str) -> bool,
) -> Vec<Value> {
    let kinds = option.channel_types.as_ref();
    let sections = space_of(world, place).map(JoinedSpace::sections);
    let channels = sections.into_iter().flatten().flat_map(|it| it.channels);
    let channels = channels
        .filter(|it| kinds.is_none_or(|kinds| kinds.contains(&it.kind)) && matches(&it.name));
    channels
        .take(MOST)
        .map(|channel| {
            let label = format!("#{}", channel.name);
            Value {
                key: channel.id.to_string(),
                written: quoted(&label),
                label,
                detail: Some(kind_name(channel.kind).to_owned()),
            }
        })
        .collect()
}

/// As bots call it. It is not translated in the web client either.
const fn kind_name(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Text => "text",
        ChannelKind::Voice => "voice",
    }
}

/// In quotes if it has a space, or the value would end there.
fn quoted(text: &str) -> String {
    if text.contains(char::is_whitespace) {
        format!("\"{text}\"")
    } else {
        text.to_owned()
    }
}
