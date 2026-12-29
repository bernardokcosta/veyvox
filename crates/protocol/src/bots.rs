//! Bots, as their owners see them.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};

use crate::{ActivityKind, Patch};

/// A bot as whoever adds it to a space sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    /// Its account.
    pub id: UserId,
    /// The name it was made with, which stays.
    pub username: String,
    /// The name it shows.
    pub display_name: Option<String>,
    /// Colour shown instead of a picture.
    pub avatar_color: Option<String>,
    /// Its picture.
    pub avatar: Option<String>,
    /// What it says about itself.
    pub bio: Option<String>,
    /// What it does while it is connected.
    pub activity: Option<BotActivity>,
    /// What it asks for when it is added to a space.
    pub requested_permissions: Permissions,
    /// When it was made.
    pub created_at: i64,
}

impl Bot {
    /// The name it shows: its display name, or the one it was made with.
    #[must_use]
    pub fn shown_name(&self) -> &str {
        self.display_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.username)
    }
}

/// What a bot does while it is connected, as its owner chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotActivity {
    /// What kind of thing.
    #[serde(rename = "type")]
    pub kind: ActivityKind,
    /// What it is called.
    pub name: String,
}

/// A bot that was found by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundBot {
    /// The bot.
    #[serde(flatten)]
    pub bot: Bot,
    /// Whose it is, unless they do not want to be found.
    pub owner_username: Option<String>,
}

/// Bots whose owners let others find them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundBots {
    /// Those whose names fit, in no special order.
    pub bots: Vec<FoundBot>,
}

/// A bot that was just made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewBot {
    /// The bot.
    pub bot: Bot,
    /// Its first token, which is never shown again.
    pub token: String,
}

/// `PATCH /bots/:id`. What is left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeBot {
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub display_name: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub avatar: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub bio: Patch<String>,
    /// A [`BotActivity`]. The server says itself what is wrong with another one.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub activity: Patch<Value>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub requested_permissions: Patch<String>,
}

/// A space as the owner of a bot sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotSpace {
    /// The space.
    pub id: SpaceId,
    /// Its name.
    pub name: String,
    /// Its picture.
    pub icon: Option<String>,
    /// Whether the bot is there already.
    pub bot_is_member: bool,
}

/// `POST /bots/:id/spaces`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddBot {
    /// Where to.
    pub space_id: String,
    /// What the bot may do there, of what it asks for. Left out: all of it that
    /// whoever adds it may give.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<String>,
}

/// A token, without what it proves itself with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotToken {
    /// Its id, which is also part of the token.
    pub id: String,
    /// What its owner calls it.
    pub name: Option<String>,
    /// When it was made.
    pub created_at: i64,
    /// When it was last used, to the minute.
    pub last_used_at: Option<i64>,
}

/// Every token of a bot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotTokens {
    /// The tokens, the oldest first.
    pub tokens: Vec<BotToken>,
    /// Whether it still uses what bots had before there were tokens.
    pub legacy: bool,
}

/// A token that was just made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewBotToken {
    /// What the owner sees of it from now on.
    #[serde(flatten)]
    pub shown: BotToken,
    /// The whole token, which is never shown again.
    pub token: String,
}
