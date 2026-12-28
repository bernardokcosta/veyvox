//! The end of a space.

use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::{ErrorCode, ServerEvent};
use veyvox_store::Write;

use crate::{App, Failure, Result, hub::Audience};

/// Files that go with a space, if nothing else shows them.
const FILES: &str = "SELECT icon FROM spaces WHERE id = ?1 AND icon IS NOT NULL \
    UNION SELECT banner FROM spaces WHERE id = ?1 AND banner IS NOT NULL \
    UNION SELECT filename FROM soundboard_sounds WHERE space_id = ?1 \
    UNION SELECT avatar FROM webhooks WHERE avatar IS NOT NULL \
        AND channel_id IN (SELECT id FROM channels WHERE space_id = ?1) \
    UNION SELECT avatar FROM webhook_messages WHERE avatar IS NOT NULL AND message_id IN ( \
        SELECT id FROM messages WHERE conversation_id IN (SELECT id FROM channels WHERE space_id = ?1)) \
    UNION SELECT filename FROM attachments WHERE message_id IN ( \
        SELECT id FROM messages WHERE conversation_id IN (SELECT id FROM channels WHERE space_id = ?1))";

impl App {
    /// Deletes somebody's own space.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `space_owner_only`.
    pub async fn delete_space(&self, user_id: UserId, space_id: SpaceId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space = super::access::existing(write, space_id)?;
                if space.owner_id != user_id {
                    return Err(ErrorCode::SpaceOwnerOnly.into());
                }
                app.erase_space(write, space_id)?;
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Deletes a space with everything in it. Each member is told that they are out.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub(crate) fn erase_space(&self, write: &mut Write<'_>, space_id: SpaceId) -> Result<()> {
        let files: Vec<String> = write
            .prepare_cached(FILES)?
            .query_map([space_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;

        // These have no foreign key. Everything else goes with the row of the space.
        for sql in [
            "DELETE FROM read_states WHERE conversation_id IN (SELECT id FROM channels WHERE space_id = ?1)",
            "DELETE FROM space_folder_members WHERE space_id = ?1",
            "DELETE FROM spaces WHERE id = ?1",
        ] {
            write.execute(sql, [space_id])?;
        }

        let app = self.clone();
        write.after_commit(move || {
            app.hub.publish_each(&Audience::Space(space_id), |user_id| {
                Some(ServerEvent::MemberLeft { space_id, user_id })
            });
        });
        self.facts.refresh_space(write, space_id)?;
        self.check_voice(write, space_id);
        self.discard_many_files(write, files);
        Ok(())
    }
}
