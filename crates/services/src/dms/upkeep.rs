//! What the server does with conversations by itself.

use veyvox_domain::ids::ConversationId;

use crate::{App, Failure, Result, clock};

/// How long a group stays after its last member left.
const EMPTY_GROUP_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;

impl App {
    /// Deletes groups that everybody left, with their messages and files.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be deleted.
    pub async fn delete_empty_groups(&self) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let empty: Vec<ConversationId> = write
                    .prepare_cached("SELECT id FROM dm_channels WHERE deleted_at < ?1")?
                    .query_map([clock::now() - EMPTY_GROUP_LIFETIME_MS], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;

                for id in empty {
                    let files: Vec<String> = write
                        .prepare_cached(
                            "SELECT filename FROM attachments JOIN messages ON messages.id = message_id \
                             WHERE conversation_id = ?1 \
                             UNION ALL SELECT icon FROM dm_channels WHERE id = ?1 AND icon IS NOT NULL",
                        )?
                        .query_map([id], |row| row.get(0))?
                        .collect::<Result<_, _>>()?;
                    write.execute("DELETE FROM dm_channels WHERE id = ?1", [id])?;
                    write.execute("DELETE FROM read_states WHERE conversation_id = ?1", [id])?;
                    app.discard_files(write, files)?;
                    app.facts.refresh_dm(write, id)?;
                }
                Ok::<_, Failure>(())
            })
            .await
    }
}
