//! Showing that somebody is writing.

use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::ServerEvent;

use crate::{App, hub::Audience};

impl App {
    /// Shows who sees a channel that somebody writes in it. Of who may not, nothing is
    /// shown; they are not told either, because a client learns of a lost permission
    /// only while its user is writing.
    pub fn show_typing(&self, user_id: UserId, channel_id: ConversationId) {
        let may_write = self
            .channel_with(user_id, channel_id, Permissions::SEND_MESSAGES)
            .is_ok();
        if let Some(account) = self.facts.account(user_id).filter(|_| may_write) {
            let event = ServerEvent::Typing {
                channel_id,
                user_id,
                username: account.username.clone(),
            };
            self.hub
                .publish_except(&Audience::Channel(channel_id), Some(user_id), &event);
        }
    }

    /// The same in a direct conversation.
    pub fn show_dm_typing(&self, user_id: UserId, dm_channel_id: ConversationId) {
        let is_member = self
            .facts
            .dm(dm_channel_id)
            .is_some_and(|dm| dm.is_member(user_id));
        if let Some(account) = self.facts.account(user_id).filter(|_| is_member) {
            let event = ServerEvent::DmTyping {
                dm_channel_id,
                user_id,
                username: account.username.clone(),
            };
            self.hub
                .publish_except(&Audience::Dm(dm_channel_id), Some(user_id), &event);
        }
    }
}
