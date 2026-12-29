//! The commands of bots.

use reqwest::Method;
use serde::Deserialize;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::commands::{Invoked, Offered};

use super::{Answer, Api, Kind};
use crate::commands::Order;

impl Api {
    /// The commands that can be given in a conversation.
    ///
    /// # Errors
    ///
    /// Refused for whoever does not see the conversation.
    pub async fn commands_in(&self, (kind, id): (Kind, ConversationId)) -> Answer<Vec<Offered>> {
        #[derive(Deserialize)]
        struct Found {
            commands: Vec<Offered>,
        }

        let field = match kind {
            Kind::Channel => "channelId",
            Kind::Direct => "dmChannelId",
        };
        let found: Found = self.get(&format!("/commands?{field}={id}")).await?;
        Ok(found.commands)
    }

    /// Gives a command to its bot.
    ///
    /// # Errors
    ///
    /// Refused if a value is missing or wrong, or if the bot is gone.
    pub async fn give_command(&self, order: &Order) -> Answer<Invoked> {
        self.ask(Method::POST, "/interactions", Some(order)).await
    }
}
