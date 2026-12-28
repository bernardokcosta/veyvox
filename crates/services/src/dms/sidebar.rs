//! The conversations somebody keeps in their sidebar.

use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{ErrorCode, ServerEvent};

use super::view::load_sidebar;
use crate::{App, Failure, Refusal, Result, hub::Audience};

const MAX_SIDEBAR: usize = 50;

impl App {
    /// Replaces the conversations in somebody's sidebar. Those they are not in are
    /// left out.
    ///
    /// # Errors
    ///
    /// Refuses more than 50 with `validation_failed`.
    pub async fn arrange_dms(
        &self,
        user_id: UserId,
        ids: Vec<ConversationId>,
    ) -> Result<Vec<ConversationId>> {
        if ids.len() > MAX_SIDEBAR {
            return Err(Refusal::new(ErrorCode::ValidationFailed)
                .with("field", "dmChannelIds")
                .into());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                write.execute("DELETE FROM sidebar_dms WHERE user_id = ?1", [user_id])?;
                let own = ids.iter().filter(|id| app.facts.dm(**id).is_some_and(|dm| dm.is_member(user_id)));
                for (id, position) in own.zip(0_i64..) {
                    write.execute(
                        "INSERT INTO sidebar_dms (user_id, dm_channel_id, position) VALUES (?1, ?2, ?3) \
                         ON CONFLICT DO NOTHING",
                        (user_id, id, position),
                    )?;
                }

                let dm_channel_ids = load_sidebar(write, user_id)?;
                let event = ServerEvent::SidebarDmsUpdated { dm_channel_ids: dm_channel_ids.clone() };
                app.announce(write, Audience::User(user_id), event);
                Ok::<_, Failure>(dm_channel_ids)
            })
            .await
    }
}
