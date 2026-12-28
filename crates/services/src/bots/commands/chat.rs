//! Where a command is given: a channel or a direct conversation.

use std::sync::Arc;

use serde::Deserialize;
use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::ErrorCode;

use super::check::Problem;
use crate::{
    App, Refusal, Result,
    facts::{Dm, Space},
};

/// How a request names a chat: with one of the two.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct InChat {
    pub channel_id: Option<String>,
    pub dm_channel_id: Option<String>,
}

/// A chat somebody may use.
pub(super) enum Chat {
    Channel(Arc<Space>, ConversationId),
    Dm(Arc<Dm>),
}

impl Chat {
    pub(super) fn id(&self) -> ConversationId {
        match self {
            Self::Channel(_, id) => *id,
            Self::Dm(dm) => dm.id,
        }
    }

    pub(super) fn has(&self, user_id: UserId) -> bool {
        match self {
            Self::Channel(space, _) => space.members.contains_key(&user_id),
            Self::Dm(dm) => dm.is_member(user_id),
        }
    }

    /// What somebody may do in it. In a direct conversation there is no such thing.
    pub(super) fn held(&self, app: &App, user_id: UserId) -> Option<Permissions> {
        match self {
            Self::Channel(space, id) => {
                Some(space.permissions_in(*id, user_id, app.facts.is_admin(user_id)))
            }
            Self::Dm(_) => None,
        }
    }

    /// The bots in it.
    pub(super) fn bots(&self, app: &App) -> Vec<UserId> {
        let mut bots: Vec<_> = match self {
            Self::Channel(space, _) => space.members.keys().copied().collect(),
            Self::Dm(dm) => dm.member_ids().collect(),
        };
        bots.retain(|id| {
            app.facts
                .account(*id)
                .is_some_and(|account| account.is_bot && !account.is_deleted)
        });
        bots
    }
}

impl App {
    /// A chat, for somebody who sees it.
    pub(super) fn chat_to_see(&self, user_id: UserId, chat: &InChat) -> Result<Chat> {
        self.chat_with(user_id, chat, Permissions::VIEW_CHANNEL)
    }

    /// A chat, for somebody who may write there.
    pub(super) fn chat_to_write_in(&self, user_id: UserId, chat: &InChat) -> Result<Chat> {
        self.chat_with(user_id, chat, Permissions::SEND_MESSAGES)
    }

    fn chat_with(&self, user_id: UserId, chat: &InChat, needed: Permissions) -> Result<Chat> {
        let sent = |id: &Option<String>| id.clone().filter(|id| !id.is_empty());
        match (sent(&chat.channel_id), sent(&chat.dm_channel_id)) {
            (Some(channel), None) => {
                let id = channel.parse().map_err(|_| ErrorCode::ChannelNotFound)?;
                let space = self.channel_with(user_id, id, needed)?;
                // Whoever administers the instance may do everything, but is not there.
                if space.members.contains_key(&user_id) {
                    Ok(Chat::Channel(space, id))
                } else {
                    Err(Refusal::missing(needed).into())
                }
            }
            (None, Some(dm)) => {
                let id = dm.parse().map_err(|_| ErrorCode::NotDmMember)?;
                self.dm_for(user_id, id).map(Chat::Dm)
            }
            (Some(_), Some(_)) | (None, None) => {
                let reason = "give exactly one of channelId and dmChannelId";
                Err(Problem::new("channelId", reason).into())
            }
        }
    }
}
