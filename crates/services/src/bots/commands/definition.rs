//! What a bot says about its commands, as it is stored and as clients get it.

use serde::{Deserialize, Serialize};
use serde_json::Number;
use veyvox_domain::{
    ids::{ItemId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::ChannelKind;

/// A command of a bot.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
    #[serde(skip_serializing_if = "Option::is_none")]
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
    pub(super) const ALL: [Self; 9] = [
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

    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether it is a word of the path and not a value.
    #[must_use]
    pub const fn is_step(self) -> bool {
        matches!(self, Self::Subcommand | Self::SubcommandGroup)
    }

    pub(super) const fn is_number(self) -> bool {
        matches!(self, Self::Integer | Self::Number)
    }

    pub(super) const fn has_choices(self) -> bool {
        self.is_number() || matches!(self, Self::String)
    }
}

/// The largest whole number every client can hold.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// A number as JavaScript has them, if `kind` takes it. A whole one is written as one.
pub(super) fn number(value: &serde_json::Value, kind: OptionKind) -> Option<Number> {
    let number = value.as_number()?;
    if kind != OptionKind::Integer {
        return Some(number.clone());
    }

    let float = number.as_f64()?;
    #[expect(clippy::cast_possible_truncation, reason = "it is a safe integer")]
    let whole = float as i64;
    (float.fract() == 0.0 && float.abs() <= MAX_SAFE).then(|| whole.into())
}

pub(super) fn is_less(one: &Number, other: &Number) -> bool {
    one.as_f64() < other.as_f64()
}

/// Whether a list holds the steps of a path instead of values.
pub(super) fn holds_steps(options: &[CommandOption]) -> bool {
    options.iter().any(|option| option.kind.is_step())
}

impl ChoiceValue {
    /// Whether both are the same to a bot: `1` and `1.0` are.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(one), Self::Number(other)) => one.as_f64() == other.as_f64(),
            (Self::Text(one), Self::Text(other)) => one == other,
            (Self::Number(_), Self::Text(_)) | (Self::Text(_), Self::Number(_)) => false,
        }
    }
}
