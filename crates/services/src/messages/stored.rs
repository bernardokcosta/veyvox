//! What happens to a stored message, wherever it is.

use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::ErrorCode;
use veyvox_store::{Write, rusqlite::Connection};

use super::{
    channel::Sent,
    draft::sent_before,
    view::{MessageRow, MessageViews, attachments_of},
};
use crate::{App, Result, clock};

impl App {
    /// The message that an earlier copy of the same request sent, if there was one.
    ///
    /// # Errors
    ///
    /// Refuses with `validation_failed`, like [`sent_before`].
    pub(crate) fn sent_already(
        &self,
        connection: &Connection,
        user_id: UserId,
        id: ConversationId,
        client_id: Option<&str>,
        is_dm: bool,
    ) -> Result<Option<Sent>> {
        let Some(sent) = sent_before(connection, user_id, id, client_id)? else {
            return Ok(None);
        };

        let row = MessageRow::load(connection, sent)?.ok_or(ErrorCode::MessageNotFound)?;
        let message = MessageViews::new(connection, &self.presence, is_dm).one(row)?;
        Ok(Some(Sent::Before(Box::new(message))))
    }

    /// Deletes a message and the files that only it had.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be deleted.
    pub(crate) fn remove_message(&self, write: &mut Write<'_>, id: MessageId) -> Result<()> {
        let files: Vec<_> = attachments_of(write, id)?
            .into_iter()
            .map(|file| file.filename)
            .collect();
        write.execute("DELETE FROM messages WHERE id = ?1", [id])?;
        self.discard_files(write, files)?;
        Ok(())
    }
}

/// Gives a message another text. The previews of the links in the old one go.
///
/// # Errors
///
/// Fails if it cannot be stored.
pub(crate) fn replace_text(write: &Write<'_>, row: &mut MessageRow, content: String) -> Result<()> {
    row.content = Some(content);
    row.edited_at = Some(clock::now());

    write.execute(
        "UPDATE messages SET content = ?2, edited_at = ?3 WHERE id = ?1",
        (row.id, &row.content, row.edited_at),
    )?;
    write.execute("DELETE FROM embeds WHERE message_id = ?1", [row.id])?;
    Ok(())
}
