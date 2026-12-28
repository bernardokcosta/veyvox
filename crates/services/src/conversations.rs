//! What channels and direct conversations have in common.

use veyvox_domain::ids::{ConversationId, UserId};

use crate::{App, Conversation, facts::Dm, hub::Audience};

impl App {
    /// The conversation, for somebody who takes part in it: who is in the space and
    /// sees the channel, or is in the direct conversation. For everybody else it does
    /// not exist. Administering the instance is not taking part.
    pub(crate) fn conversation_of(
        &self,
        user_id: UserId,
        id: ConversationId,
    ) -> Option<Conversation> {
        let conversation = self.facts.conversation(id)?;
        let takes_part = match &conversation {
            Conversation::Channel(space, _) => {
                space.members.contains_key(&user_id)
                    && space.can_view(id, user_id, self.facts.is_admin(user_id))
            }
            Conversation::Dm(dm) => dm.is_member(user_id),
        };
        takes_part.then_some(conversation)
    }

    /// Whether everybody else in a conversation of two deleted their account. Nothing
    /// in it changes any more. A group goes on without them.
    pub(crate) fn is_abandoned(&self, dm: &Dm, user_id: UserId) -> bool {
        let mut others = dm
            .member_ids()
            .filter(|member| *member != user_id)
            .peekable();

        dm.owner_id.is_none()
            && others.peek().is_some()
            && others.all(|member| {
                self.facts
                    .account(member)
                    .is_none_or(|account| account.is_deleted)
            })
    }
}

impl Conversation {
    /// Everybody who sees what happens in it.
    pub(crate) const fn audience(&self, id: ConversationId) -> Audience {
        match self {
            Self::Channel(..) => Audience::Channel(id),
            Self::Dm(_) => Audience::Dm(id),
        }
    }
}
