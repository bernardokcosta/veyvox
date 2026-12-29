//! Commands of bots as somebody writes them: `/play query:some song volume:80`.
//!
//! Reads a draft, says what can come next, and makes the order that goes to the server. All
//! places in a text are bytes from its start.

mod arguments;
mod offers;
mod spacing;
#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, sync::Arc};

use serde::Serialize;
use serde_json::{Map, Value};
use veyvox_domain::ids::{ConversationId, RoleId, UserId};
use veyvox_protocol::{
    ChannelKind,
    commands::{Command, CommandOption, Offered, OptionKind, holds_steps},
};

pub use self::{
    arguments::{Frame, frames, remaining},
    offers::{Offer, offer, steps},
    spacing::{begun, space},
};
use crate::{api::Kind, world::World};

/// A command that can be given in a conversation.
pub type Listing = Arc<Offered>;

/// The values of a command by name.
pub type Values = Map<String, Value>;

const fn is_word(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-')
}

/// A space, but not a line break.
fn is_blank(letter: char) -> bool {
    letter != '\n' && letter.is_whitespace()
}

/// The word a text begins with. Can be empty.
fn word(text: &str) -> &str {
    let rest = text.trim_start_matches(is_word);
    &text[..text.len() - rest.len()]
}

/// How long the spaces are that a text begins with.
fn blanks(text: &str) -> usize {
    text.len() - text.trim_start_matches(is_blank).len()
}

fn find<'a>(options: &'a [CommandOption], name: &str) -> Option<&'a CommandOption> {
    options
        .iter()
        .find(|option| option.name.eq_ignore_ascii_case(name))
}

/// The name of the command that a draft begins with, once something comes after it.
#[must_use]
pub fn name_in(draft: &str) -> Option<&str> {
    let after = draft.strip_prefix('/')?;
    let name = word(after);
    let is_over = after[name.len()..].starts_with(char::is_whitespace);
    (is_over && !name.is_empty()).then_some(name)
}

/// The command that a draft is about. Several bots can have one of that name: the one that
/// was picked from the list comes first.
#[must_use]
pub fn meant<'a>(
    draft: &str,
    commands: &'a [Listing],
    picked: Option<&'a Listing>,
) -> Option<&'a Listing> {
    named(name_in(draft)?, commands, picked)
}

/// The name of the command that a whole draft gives, whatever comes after it.
#[must_use]
pub fn given(draft: &str) -> Option<&str> {
    let after = draft.strip_prefix('/')?;
    let name = word(after);
    (is_end_of_word(&after[name.len()..]) && !name.is_empty()).then_some(name)
}

/// The command with a name. The one that was picked from the list comes first.
#[must_use]
pub fn named<'a>(
    name: &str,
    commands: &'a [Listing],
    picked: Option<&'a Listing>,
) -> Option<&'a Listing> {
    let has_name = |listing: &&Listing| listing.command.name.eq_ignore_ascii_case(name);
    picked
        .filter(has_name)
        .or_else(|| commands.iter().find(has_name))
}

/// How far a draft of a command got: its name, and the steps to a subcommand.
#[derive(Debug, Clone, PartialEq)]
pub struct Head<'a> {
    /// The steps that are written, in order.
    pub path: Vec<String>,
    /// Just after the last word of them.
    pub end: usize,
    /// What has to come next.
    pub then: Then<'a>,
}

/// What comes after the [`Head`].
#[derive(Debug, Clone, PartialEq)]
pub enum Then<'a> {
    /// These values.
    Values(&'a [CommandOption]),
    /// One of these steps.
    Step {
        /// Which there are.
        among: &'a [CommandOption],
        /// Where the one begins that is being written.
        from: Option<usize>,
    },
}

/// Reads the head of a draft of `command`. Its last word is still being written, unless the
/// draft `is_sent`. `None` if the draft is about something else.
#[must_use]
pub fn head<'a>(draft: &str, command: &'a Command, is_sent: bool) -> Option<Head<'a>> {
    let name = word(draft.strip_prefix('/')?);
    let mut end = 1 + name.len();
    if !name.eq_ignore_ascii_case(&command.name) || !is_end_of_word(&draft[end..]) {
        return None;
    }

    let mut path = Vec::new();
    let mut among = command.options.as_slice();
    while holds_steps(among) {
        let start = end + blanks(&draft[end..]);
        let typed = word(&draft[start..]);
        let rest = &draft[start + typed.len()..];
        let is_typing = rest.is_empty() && !is_sent;
        let step = find(among, typed).filter(|_| {
            // Something has to be between two steps, and after one.
            start > end && !is_typing && is_end_of_word(rest)
        });
        let Some(step) = step else {
            let from = (start > end && is_typing).then_some(start);
            let then = Then::Step { among, from };
            return Some(Head { path, end, then });
        };

        path.push(step.name.clone());
        end = start + typed.len();
        among = step.options.as_deref().unwrap_or_default();
        if step.kind == OptionKind::Subcommand {
            break;
        }
    }
    let then = Then::Values(among);
    Some(Head { path, end, then })
}

fn is_end_of_word(rest: &str) -> bool {
    rest.is_empty() || rest.starts_with(char::is_whitespace)
}

/// Where the values of a draft begin, and which there can be. `None` until the head is
/// written and followed by a space.
fn values_in<'a>(draft: &str, command: &'a Command) -> Option<(usize, &'a [CommandOption])> {
    let head = head(draft, command, false)?;
    let Then::Values(options) = head.then else {
        return None;
    };
    let gap = draft[head.end..].chars().next()?;
    Some((head.end + gap.len_utf8(), options))
}

/// A command as the list shows it: one without steps, or one way through its steps.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The command.
    pub listing: Listing,
    /// The steps.
    pub path: Vec<String>,
    /// What it does.
    pub description: String,
    /// The values it takes.
    pub options: Vec<CommandOption>,
}

/// Every row of a command.
#[must_use]
pub fn rows(listing: &Listing) -> Vec<Row> {
    let command = &listing.command;
    let row = |path: &[&str], description: &str, options: &[CommandOption]| Row {
        listing: Arc::clone(listing),
        path: path.iter().map(|step| (*step).to_owned()).collect(),
        description: description.to_owned(),
        options: options.to_vec(),
    };
    if !holds_steps(&command.options) {
        return vec![row(&[], &command.description, &command.options)];
    }

    let mut rows = Vec::new();
    for step in &command.options {
        let inner = step.options.as_deref().unwrap_or_default();
        if step.kind == OptionKind::Subcommand {
            rows.push(row(&[&step.name], &step.description, inner));
            continue;
        }
        for leaf in inner {
            let options = leaf.options.as_deref().unwrap_or_default();
            let path = [step.name.as_str(), leaf.name.as_str()];
            rows.push(row(&path, &leaf.description, options));
        }
    }
    rows
}

/// Whom and what the values of a command can name in a conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Around {
    /// Everybody, with every name they go by here.
    pub people: Vec<(UserId, Vec<String>)>,
    /// The roles of the space.
    pub roles: Vec<(RoleId, String)>,
    /// The channels of the space.
    pub channels: Vec<(ConversationId, String, ChannelKind)>,
}

impl Around {
    /// What is around a conversation. In a channel only `viewers`, if it is known who they
    /// are.
    #[must_use]
    pub fn of(world: &World, place: ConversationId, viewers: Option<&BTreeSet<UserId>>) -> Self {
        let named = |id: UserId, nickname: Option<&String>| {
            let user = world.person(id)?;
            let names = [Some(&user.username), user.display_name.as_ref(), nickname];
            let names = names.into_iter().flatten().filter(|name| !name.is_empty());
            Some((id, names.cloned().collect()))
        };
        let Some((space, _)) = world.channel(place) else {
            let members = world.conversation(place).map(|it| it.members.iter());
            let others = members.into_iter().flatten().copied();
            let others = others.filter(|id| *id != world.me().id);
            return Self {
                people: others.filter_map(|id| named(id, None)).collect(),
                ..Self::default()
            };
        };

        let members = space.members.iter();
        let members = members.filter(|(id, _)| viewers.is_none_or(|viewers| viewers.contains(id)));
        let people = members.filter_map(|(id, member)| named(*id, member.nickname.as_ref()));
        let roles = space.roles.values();
        let channels = space.channels.values();
        Self {
            people: people.collect(),
            roles: roles.map(|role| (role.id, role.name.clone())).collect(),
            channels: channels
                .map(|channel| (channel.id, channel.name.clone(), channel.kind))
                .collect(),
        }
    }

    /// The channels that `option` takes.
    pub fn channels_for(
        &self,
        option: &CommandOption,
    ) -> impl Iterator<Item = &(ConversationId, String, ChannelKind)> {
        let kinds = option.channel_types.clone();
        self.channels
            .iter()
            .filter(move |(_, _, kind)| kinds.as_ref().is_none_or(|kinds| kinds.contains(kind)))
    }
}

/// A command as the server gets it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    bot_id: UserId,
    command: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    subcommand: Vec<String>,
    options: Values,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_id: Option<ConversationId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dm_channel_id: Option<ConversationId>,
}

/// Why a draft cannot be sent as a command.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unfinished {
    /// It needs one of these steps.
    #[error("one of the steps is missing: {}", .0.join(", "))]
    Step(Vec<String>),
    /// No value takes this text.
    #[error("no value takes this: {0}")]
    Extra(String),
}

impl Order {
    /// Reads a whole draft of a command. What is missing or wrong in its values is for the
    /// server to say.
    ///
    /// # Errors
    ///
    /// If its steps lead nowhere, or if there is text that no value takes.
    pub fn read(
        draft: &str,
        command: &Command,
        (kind, place): (Kind, ConversationId),
        around: &Around,
    ) -> Result<Self, Unfinished> {
        let head = head(draft, command, true).ok_or_else(|| Unfinished::Step(Vec::new()))?;
        let options = match head.then {
            Then::Values(options) => options,
            Then::Step { among, .. } => {
                let names = among.iter().map(|step| step.name.clone());
                return Err(Unfinished::Step(names.collect()));
            }
        };
        let options =
            arguments::parse(options, &draft[head.end..], around).map_err(Unfinished::Extra)?;

        let is_direct = kind == Kind::Direct;
        Ok(Self {
            bot_id: command.bot_id,
            command: command.name.clone(),
            subcommand: head.path,
            options,
            channel_id: (!is_direct).then_some(place),
            dm_channel_id: is_direct.then_some(place),
        })
    }
}
