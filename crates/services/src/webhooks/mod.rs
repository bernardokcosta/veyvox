//! Webhooks: addresses through which programs write into a channel.
//!
//! An address has a token, of which only a hash is stored. It works for as long as
//! whoever made it could write there themselves.

mod deliver;
mod discord;
mod payload;
mod slack;

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{ConversationId, ItemId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ChannelKind, ErrorCode, Patch};
use veyvox_store::rusqlite::{self, Connection, OptionalExtension, Row};

pub use self::deliver::{Format, Posted};
use crate::{
    App, Conversation, Failure, Refusal, Result,
    accounts::tokens::{hash_secret, new_secret},
    clock,
    files::{self, Picture},
    limits::Limit,
};

/// How many webhooks a channel can have.
const MAX_PER_CHANNEL: i64 = 15;
/// What makes a token known as one, to people and to programs that look for leaks.
const PREFIX: &str = "bsw_";

/// To see and change the webhooks of a channel, in the order a refusal names them.
const MANAGE: [Permissions; 2] = [Permissions::VIEW_CHANNEL, Permissions::MANAGE_WEBHOOKS];
/// To have an address: whoever makes one must be able to write there.
const ISSUE: [Permissions; 3] = [
    Permissions::VIEW_CHANNEL,
    Permissions::MANAGE_WEBHOOKS,
    Permissions::SEND_MESSAGES,
];

/// How often webhooks can be used and changed.
pub(crate) struct WebhookLimits {
    /// Changes somebody makes.
    changes: Limit<UserId>,
    /// Messages of one webhook, wherever they come from.
    messages: Limit<ItemId>,
}

impl Default for WebhookLimits {
    fn default() -> Self {
        Self {
            changes: Limit::new(60, 1.0),
            messages: Limit::new(10, 0.5),
        }
    }
}

/// A webhook, for whoever manages them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Webhook {
    /// Its id.
    pub id: ItemId,
    /// Where it writes.
    pub channel_id: ConversationId,
    /// As whom it writes.
    pub name: String,
    /// The picture beside that.
    pub avatar: Option<String>,
    /// When it was made.
    pub created_at: i64,
    /// Whether its address works.
    pub active: bool,
}

/// A webhook and its token, which nobody can read again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct IssuedWebhook {
    pub webhook: Webhook,
    pub token: String,
}

/// `POST /channels/:id/webhooks`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewWebhook {
    pub name: String,
    pub avatar: Option<String>,
}

/// `PATCH /channels/:id/webhooks/:id`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeWebhook {
    pub name: Option<String>,
    pub avatar: Patch<String>,
}

/// A webhook as it is stored.
struct Stored {
    id: ItemId,
    channel_id: ConversationId,
    issuer_id: UserId,
    name: String,
    avatar: Option<String>,
    token_hash: String,
    created_at: i64,
}

impl Stored {
    const COLUMNS: &'static str = "id, channel_id, issuer_id, name, avatar, token_hash, created_at";

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            channel_id: row.get(1)?,
            issuer_id: row.get(2)?,
            name: row.get(3)?,
            avatar: row.get(4)?,
            token_hash: row.get(5)?,
            created_at: row.get(6)?,
        })
    }

    fn load(connection: &Connection, id: ItemId) -> Result<Option<Self>> {
        let webhook = connection
            .prepare_cached(&format!(
                "SELECT {} FROM webhooks WHERE id = ?1",
                Self::COLUMNS
            ))?
            .query_row([id], Self::read)
            .optional()?;
        Ok(webhook)
    }

    /// The one of a channel, whose permissions were just checked.
    fn of_channel(connection: &Connection, id: ItemId, channel: ConversationId) -> Result<Self> {
        Self::load(connection, id)?
            .filter(|webhook| webhook.channel_id == channel)
            .ok_or_else(|| ErrorCode::NotFound.into())
    }

    fn view(self, app: &App) -> Webhook {
        Webhook {
            active: app.is_issuer_allowed(&self),
            id: self.id,
            channel_id: self.channel_id,
            name: self.name,
            avatar: self.avatar,
            created_at: self.created_at,
        }
    }
}

/// A new token and its hash.
fn new_token() -> (String, String) {
    let token = format!("{PREFIX}{}", new_secret());
    let hash = hash_secret(&token);
    (token, hash)
}

/// The picture somebody chose: one they uploaded, and none that is elsewhere, since
/// everybody in the channel would ask there for it.
pub(crate) fn own_picture(sent: Option<&str>) -> Result<Option<&str>> {
    let Some(sent) = sent else {
        return Ok(None);
    };
    if files::is_safe_name(files::name_of(sent)) {
        Ok(Some(sent))
    } else {
        Err(ErrorCode::AvatarUrlInvalid.into())
    }
}

impl App {
    /// Refuses whoever may not do one of `needed` in a text channel.
    fn need_webhook_rights(
        &self,
        user_id: UserId,
        id: ConversationId,
        needed: &[Permissions],
    ) -> Result<()> {
        let is_text = matches!(
            self.facts.conversation(id),
            Some(Conversation::Channel(_, ChannelKind::Text))
        );
        if !is_text {
            return Err(ErrorCode::ChannelNotFound.into());
        }
        for permission in needed {
            self.channel_with(user_id, id, *permission)?;
        }
        Ok(())
    }

    /// Whether whoever made the token could still make it.
    fn is_issuer_allowed(&self, webhook: &Stored) -> bool {
        let is_there = self
            .facts
            .account(webhook.issuer_id)
            .is_some_and(|account| !account.is_deleted);
        is_there
            && self
                .need_webhook_rights(webhook.issuer_id, webhook.channel_id, &ISSUE)
                .is_ok()
    }

    /// The webhooks of a channel, oldest first.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found`, or without the permission to manage them.
    pub async fn webhooks(&self, user_id: UserId, channel: ConversationId) -> Result<Vec<Webhook>> {
        self.need_webhook_rights(user_id, channel, &MANAGE)?;

        let app = self.clone();
        self.store
            .read(move |connection| {
                let webhooks = connection
                    .prepare_cached(&format!(
                        "SELECT {} FROM webhooks WHERE channel_id = ?1 ORDER BY created_at, id",
                        Stored::COLUMNS
                    ))?
                    .query_map([channel], Stored::read)?
                    .map(|webhook| webhook.map(|webhook| webhook.view(&app)))
                    .collect::<Result<_, _>>()?;
                Ok(webhooks)
            })
            .await
    }

    /// Makes a webhook.
    ///
    /// # Errors
    ///
    /// Refuses whoever may not manage webhooks and write there, and with `invalid_body`
    /// for its name, `avatar_url_invalid` or `webhook_limit_reached`.
    pub async fn create_webhook(
        &self,
        user_id: UserId,
        channel: ConversationId,
        request: NewWebhook,
    ) -> Result<IssuedWebhook> {
        self.need_webhook_rights(user_id, channel, &ISSUE)?;
        self.webhook_limits.changes.take(user_id)?;
        let name = payload::name(&request.name)?;
        own_picture(request.avatar.as_deref())?;

        let app = self.clone();
        let (token, token_hash) = new_token();
        self.store
            .write(move |write| {
                app.need_webhook_rights(user_id, channel, &ISSUE)?;
                let count: i64 = write.query_row(
                    "SELECT count(*) FROM webhooks WHERE channel_id = ?1",
                    [channel],
                    |row| row.get(0),
                )?;
                if count >= MAX_PER_CHANNEL {
                    return Err(Refusal::new(ErrorCode::WebhookLimitReached)
                        .with("max", MAX_PER_CHANNEL)
                        .into());
                }

                let avatar = app.claim_picture(
                    write,
                    user_id,
                    Picture::Avatar,
                    request.avatar.as_deref(),
                    None,
                    ErrorCode::AvatarUrlInvalid,
                )?;
                let webhook = Stored {
                    id: app.ids.next(ItemId::new),
                    channel_id: channel,
                    issuer_id: user_id,
                    name,
                    avatar,
                    token_hash,
                    created_at: clock::now(),
                };
                write.execute(
                    "INSERT INTO webhooks (id, channel_id, issuer_id, name, avatar, token_hash, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    (
                        webhook.id,
                        webhook.channel_id,
                        webhook.issuer_id,
                        &webhook.name,
                        &webhook.avatar,
                        &webhook.token_hash,
                        webhook.created_at,
                    ),
                )?;
                Ok::<_, Failure>(IssuedWebhook {
                    webhook: webhook.view(&app),
                    token,
                })
            })
            .await
    }

    /// Changes what a webhook is called and looks like. Its address stays.
    ///
    /// # Errors
    ///
    /// Refuses whoever may not manage webhooks, and with `not_found`, `invalid_body` for
    /// its name or `avatar_url_invalid`.
    pub async fn change_webhook(
        &self,
        user_id: UserId,
        channel: ConversationId,
        id: ItemId,
        change: ChangeWebhook,
    ) -> Result<Webhook> {
        self.need_webhook_rights(user_id, channel, &MANAGE)?;
        self.webhook_limits.changes.take(user_id)?;
        let name = change.name.as_deref().map(payload::name).transpose()?;
        if let Patch::Set(avatar) = &change.avatar {
            own_picture(Some(avatar))?;
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                app.need_webhook_rights(user_id, channel, &MANAGE)?;
                let mut webhook = Stored::of_channel(write, id, channel)?;
                let old = webhook.avatar.clone();
                if let Some(sent) = change.avatar.change() {
                    webhook.avatar = app.claim_picture(
                        write,
                        user_id,
                        Picture::Avatar,
                        sent.as_deref(),
                        old.as_deref(),
                        ErrorCode::AvatarUrlInvalid,
                    )?;
                }
                if let Some(name) = name {
                    webhook.name = name;
                }

                write.execute(
                    "UPDATE webhooks SET name = ?2, avatar = ?3 WHERE id = ?1",
                    (id, &webhook.name, &webhook.avatar),
                )?;
                if old != webhook.avatar {
                    app.discard_files(write, old)?;
                }
                Ok::<_, Failure>(webhook.view(&app))
            })
            .await
    }

    /// Gives a webhook another token. The old address stops at once, and the new one
    /// depends on whoever asked for it.
    ///
    /// # Errors
    ///
    /// Refuses whoever may not manage webhooks and write there, and with `not_found`.
    pub async fn rotate_webhook(
        &self,
        user_id: UserId,
        channel: ConversationId,
        id: ItemId,
    ) -> Result<IssuedWebhook> {
        self.need_webhook_rights(user_id, channel, &ISSUE)?;
        self.webhook_limits.changes.take(user_id)?;

        let app = self.clone();
        let (token, token_hash) = new_token();
        self.store
            .write(move |write| {
                app.need_webhook_rights(user_id, channel, &ISSUE)?;
                let mut webhook = Stored::of_channel(write, id, channel)?;
                webhook.issuer_id = user_id;
                write.execute(
                    "UPDATE webhooks SET token_hash = ?2, issuer_id = ?3 WHERE id = ?1",
                    (id, token_hash, user_id),
                )?;
                Ok::<_, Failure>(IssuedWebhook {
                    webhook: webhook.view(&app),
                    token,
                })
            })
            .await
    }

    /// Deletes a webhook. What it wrote stays.
    ///
    /// # Errors
    ///
    /// Refuses whoever may not manage webhooks, and with `not_found`.
    pub async fn delete_webhook(
        &self,
        user_id: UserId,
        channel: ConversationId,
        id: ItemId,
    ) -> Result<()> {
        self.need_webhook_rights(user_id, channel, &MANAGE)?;
        self.webhook_limits.changes.take(user_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                app.need_webhook_rights(user_id, channel, &MANAGE)?;
                let webhook = Stored::of_channel(write, id, channel)?;
                write.execute("DELETE FROM webhooks WHERE id = ?1", [id])?;
                app.discard_files(write, webhook.avatar)?;
                Ok::<_, Failure>(())
            })
            .await
    }
}
