//! What a program posts through a webhook becomes a message.

use serde_json::Value;
use veyvox_domain::{
    ids::{ItemId, MessageId},
    mentions::RoleMention,
};
use veyvox_protocol::{Author, Embed, EmbedId, ErrorCode, Message, MessageKind, ServerEvent};
use veyvox_store::Write;

use super::{
    Stored, discord,
    payload::{self, Identity, Post},
    slack,
};
use crate::{
    App, Failure, Result,
    accounts::tokens::is_secret,
    clock,
    hub::Audience,
    messages::{
        channel::is_freely_mentioned,
        view::{MessageRow, MessageViews},
    },
};

/// Whose body a program sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// The one of a Discord webhook.
    Discord,
    /// The one of an incoming webhook of Slack.
    Slack,
}

/// A message that came through a webhook.
#[derive(Debug, Clone, PartialEq)]
pub struct Posted {
    webhook_id: ItemId,
    message: Box<Message>,
}

impl Posted {
    /// The message as the API of Discord returns it.
    #[must_use]
    pub fn as_discord(&self) -> Value {
        let name = match &self.message.user {
            Author::Webhook(user) => user.display_name.as_deref(),
            Author::Account(_) => None,
        };
        discord::message(
            &self.message,
            &self.webhook_id.to_string(),
            name.unwrap_or_default(),
        )
    }
}

impl App {
    /// Writes what a program sent. The token is all it needs: who sends it does not
    /// matter, so a page that makes a browser send something gains nothing.
    ///
    /// # Errors
    ///
    /// Refuses with `not_found` for an unknown webhook and a wrong token alike, with
    /// `forbidden` while whoever made the token could not write there, and with
    /// `invalid_body`, `content_too_long` or `message_empty`.
    pub async fn post_through_webhook(
        &self,
        id: ItemId,
        token: String,
        format: Format,
        body: &Value,
    ) -> Result<Posted> {
        let webhook = self
            .store
            .read(move |connection| Stored::load(connection, id))
            .await?
            .filter(|webhook| is_secret(&token, &webhook.token_hash))
            .ok_or(ErrorCode::NotFound)?;
        self.webhook_limits.messages.take(id)?;
        if !self.is_issuer_allowed(&webhook) {
            return Err(ErrorCode::Forbidden.into());
        }

        let own = Identity {
            name: webhook.name.clone(),
            avatar: webhook.avatar.clone(),
        };
        let post = match format {
            Format::Discord => payload::discord(body, &own)?,
            Format::Slack => slack::slack(body, &own)?,
        };

        let app = self.clone();
        let message = self
            .store
            .write(move |write| app.store_post(write, &webhook, post))
            .await?;
        self.push_message(&message);
        self.resolve_embeds(
            message.place.channel_id,
            message.id,
            message.content.as_deref(),
        );
        Ok(Posted {
            webhook_id: id,
            message: Box::new(message),
        })
    }

    fn store_post(&self, write: &mut Write<'_>, webhook: &Stored, post: Post) -> Result<Message> {
        // The address may have stopped since.
        Stored::load(write, webhook.id)?
            .filter(|now| now.token_hash == webhook.token_hash)
            .ok_or(ErrorCode::NotFound)?;
        let channel_id = webhook.channel_id;
        let space = self
            .facts
            .space_of(channel_id)
            .ok_or(ErrorCode::Forbidden)?;

        let row = MessageRow {
            id: self.ids.next(MessageId::new),
            conversation_id: channel_id,
            user_id: None,
            reply_to_id: None,
            kind: MessageKind::User,
            content: post.content,
            edited_at: None,
            created_at: clock::now(),
        };
        write.execute(
            "INSERT INTO messages (id, conversation_id, user_id, content, created_at) VALUES (?1, ?2, NULL, ?3, ?4)",
            (row.id, channel_id, &row.content, row.created_at),
        )?;

        // Only what anybody may mention. A webhook may nothing of its own, and whoever
        // has its address does not get what its maker may.
        let mut roles: Vec<RoleMention> = Vec::new();
        for role in post.roles {
            if is_freely_mentioned(write, &space, role)? {
                roles.push(role);
            }
        }
        let cards: Vec<Embed> = (0..)
            .zip(post.cards)
            .map(|(index, card)| card.into_embed(EmbedId::Card(row.id, index), row.created_at))
            .collect();
        let as_json = |value: serde_json::Result<String>| {
            value.map_err(|error| Failure::Broken(error.to_string()))
        };
        write.execute(
            "INSERT INTO webhook_messages (message_id, webhook_id, webhook_name, name, avatar, mention_role_ids, embeds) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (
                row.id,
                webhook.id,
                &webhook.name,
                &post.identity.name,
                &post.identity.avatar,
                as_json(serde_json::to_string(&roles))?,
                as_json(serde_json::to_string(&cards))?,
            ),
        )?;

        let message = MessageViews::new(write, &self.presence, false).one(row)?;
        self.announce(
            write,
            Audience::Channel(channel_id),
            ServerEvent::MessageCreated {
                message: message.clone(),
            },
        );
        Ok(message)
    }
}
