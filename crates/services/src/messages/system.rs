//! What the server itself writes into a conversation, such as that somebody joined
//! a group.

use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{Message, MessageKind};
use veyvox_store::{Write, rusqlite::params};

use super::view::{MessageRow, MessageViews};
use crate::{App, Result, clock};

impl App {
    /// Writes one, in the name of whoever caused it. Telling people is up to the
    /// caller.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn write_system_message(
        &self,
        write: &Write<'_>,
        id: ConversationId,
        user_id: UserId,
        content: String,
    ) -> Result<Message> {
        let row = MessageRow {
            id: self.ids.next(MessageId::new),
            conversation_id: id,
            user_id: Some(user_id),
            reply_to_id: None,
            kind: MessageKind::System,
            content: Some(content),
            edited_at: None,
            created_at: clock::now(),
        };
        write.execute(
            "INSERT INTO messages (id, conversation_id, user_id, type, content, created_at) \
             VALUES (?1, ?2, ?3, 'system', ?4, ?5)",
            params![row.id, id, user_id, row.content, row.created_at],
        )?;

        // A direct conversation that is as new as the message is not in the facts yet.
        let is_dm = self.facts.space_of(id).is_none();
        MessageViews::new(write, &self.presence, is_dm).one(row)
    }
}
