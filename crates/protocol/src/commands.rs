//! The commands of bots: what a bot says about them, who gives one, and what comes back.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Number;
use veyvox_domain::{
    ids::{ConversationId, ItemId, SpaceId, UserId},
    permissions::Permissions,
};

use crate::{ChannelKind, User};

/// A command of a bot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    /// Its id, which stays while it keeps its name.
    pub id: ItemId,
    /// The bot.
    pub bot_id: UserId,
    /// What people type after the slash.
    pub name: String,
    /// What it does.
    pub description: String,
    /// What it takes: values, or the steps of a path.
    pub options: Vec<CommandOption>,
    /// What whoever gives it has to be allowed to do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_permissions: Option<Permissions>,
    /// When the bot last wrote it.
    pub updated_at: i64,
}

/// A value that a command takes, or a step of its path.
///
/// The fields are written in this order, as they always were.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandOption {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub description: String,
    /// What it takes.
    #[serde(rename = "type")]
    pub kind: OptionKind,
    /// Whether it cannot be left out.
    #[serde(default)]
    pub required: bool,
    /// The least a number can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_value: Option<Number>,
    /// The most a number can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_value: Option<Number>,
    /// The shortest a text can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<usize>,
    /// The longest a text can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    /// The kinds a channel can be of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_types: Option<Vec<ChannelKind>>,
    /// Whether nothing but the choices is right.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strict_choices: bool,
    /// Values to offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<Choice>>,
    /// What a step holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<Self>>,
    /// What whoever takes this step has to be allowed to do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_permissions: Option<Permissions>,
}

/// A value to offer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// What people see.
    pub name: String,
    /// What the bot gets.
    pub value: ChoiceValue,
}

/// The value of a [`Choice`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChoiceValue {
    /// For a number.
    Number(Number),
    /// For a text.
    Text(String),
}

impl ChoiceValue {
    /// Whether both are the same to a bot: `1` and `1.0` are.
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(one), Self::Number(other)) => one.as_f64() == other.as_f64(),
            (Self::Text(one), Self::Text(other)) => one == other,
            (Self::Number(_), Self::Text(_)) | (Self::Text(_), Self::Number(_)) => false,
        }
    }
}

impl fmt::Display for ChoiceValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => number.fmt(formatter),
            Self::Text(text) => formatter.write_str(text),
        }
    }
}

/// Whether a list holds the steps of a path instead of values.
#[must_use]
pub fn holds_steps(options: &[CommandOption]) -> bool {
    options.iter().any(|option| option.kind.is_step())
}

/// What an option takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum OptionKind {
    String,
    Integer,
    Number,
    Boolean,
    User,
    Channel,
    Role,
    /// The last word of a path, with values.
    Subcommand,
    /// The first of two words, with subcommands.
    SubcommandGroup,
}

impl OptionKind {
    /// Every kind, as refusals name them.
    pub const ALL: [Self; 9] = [
        Self::String,
        Self::Integer,
        Self::Number,
        Self::Boolean,
        Self::User,
        Self::Channel,
        Self::Role,
        Self::Subcommand,
        Self::SubcommandGroup,
    ];

    /// Its name on the wire.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::User => "user",
            Self::Channel => "channel",
            Self::Role => "role",
            Self::Subcommand => "subcommand",
            Self::SubcommandGroup => "subcommand_group",
        }
    }

    /// The kind with this name on the wire.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether it is a word of the path and not a value.
    #[must_use]
    pub const fn is_step(self) -> bool {
        matches!(self, Self::Subcommand | Self::SubcommandGroup)
    }

    /// Whether it takes a number.
    #[must_use]
    pub const fn is_number(self) -> bool {
        matches!(self, Self::Integer | Self::Number)
    }

    /// Whether a bot can offer values for it.
    #[must_use]
    pub const fn has_choices(self) -> bool {
        self.is_number() || matches!(self, Self::String)
    }
}

/// A command somebody can use in a chat, and whose it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offered {
    /// The command, without the steps that are not for them.
    #[serde(flatten)]
    pub command: Command,
    /// The bot.
    pub bot: CommandBot,
}

/// A bot next to one of its commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct CommandBot {
    pub id: UserId,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub avatar_color: Option<String>,
}

/// A command that was handed to its bot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invoked {
    /// What the bot answers to.
    pub id: String,
    /// Until when it can.
    pub expires_at: i64,
}

/// Where a command was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum Place {
    /// In a channel.
    Channel {
        /// The channel.
        channel_id: ConversationId,
        /// Its space, unless the channel is gone.
        #[serde(skip_serializing_if = "Option::is_none")]
        space_id: Option<SpaceId>,
    },
    /// In a direct conversation.
    Dm {
        /// The conversation.
        dm_channel_id: ConversationId,
    },
}

/// An answer for one person, which nobody can read again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct EphemeralReply {
    pub id: String,
    pub interaction_id: String,
    pub command: String,
    /// The bot.
    pub user: User,
    pub content: String,
    pub created_at: i64,
    #[serde(flatten)]
    pub place: Place,
}
