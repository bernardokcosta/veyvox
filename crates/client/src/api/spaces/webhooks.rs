//! Addresses at which other programs write into a channel.

use veyvox_domain::ids::{ConversationId, ItemId};
use veyvox_protocol::webhooks::{ChangeWebhook, IssuedWebhook, NewWebhook, Webhook, Webhooks};

use super::{Answer, Api, Method};

fn all(channel: ConversationId) -> String {
    format!("/channels/{channel}/webhooks")
}

fn one(channel: ConversationId, id: ItemId) -> String {
    format!("/channels/{channel}/webhooks/{id}")
}

impl Api {
    /// The webhooks of a channel.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_WEBHOOKS`.
    pub async fn webhooks(&self, channel: ConversationId) -> Answer<Vec<Webhook>> {
        let answer: Webhooks = self.get(&all(channel)).await?;
        Ok(answer.webhooks)
    }

    /// Makes a webhook. Its token is only in this answer.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_WEBHOOKS` and `SEND_MESSAGES`, and where there are as many
    /// as there can be.
    pub async fn create_webhook(
        &self,
        channel: ConversationId,
        name: &str,
    ) -> Answer<IssuedWebhook> {
        let new = NewWebhook {
            name: name.to_owned(),
            avatar: None,
        };
        self.ask(Method::POST, &all(channel), Some(&new)).await
    }

    /// Changes its name or picture.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_WEBHOOKS`.
    pub async fn change_webhook(
        &self,
        channel: ConversationId,
        id: ItemId,
        change: &ChangeWebhook,
    ) -> Answer<Webhook> {
        self.ask(Method::PATCH, &one(channel, id), Some(change))
            .await
    }

    /// Gives it another token. The one before does not work any more.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_WEBHOOKS`.
    pub async fn rotate_webhook(
        &self,
        channel: ConversationId,
        id: ItemId,
    ) -> Answer<IssuedWebhook> {
        let path = format!("{}/rotate", one(channel, id));
        self.ask(Method::POST, &path, None::<&()>).await
    }

    /// Deletes it. What it wrote stays.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_WEBHOOKS`.
    pub async fn delete_webhook(&self, channel: ConversationId, id: ItemId) -> Answer<()> {
        self.tell(Method::DELETE, &one(channel, id), None::<&()>)
            .await
    }
}
