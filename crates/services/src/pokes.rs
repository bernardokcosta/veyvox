//! Poking somebody in a channel.

use serde_json::json;
use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, ServerEvent};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use crate::{App, Failure, Result, accounts::ProfileRow, facts::Space, hub::Audience};

impl App {
    /// Pokes somebody: everybody who sees the channel reads that it happened, and the
    /// client of who is poked makes a sound. It is a message of its own kind, which is
    /// never unread.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found` who does not see the channel, without the
    /// permission to write there, somebody who is not in the space or does not see the
    /// channel, and too many pokes at once.
    pub async fn poke(
        &self,
        user_id: UserId,
        channel_id: ConversationId,
        target_id: UserId,
    ) -> Result<()> {
        self.channel_with(user_id, channel_id, Permissions::VIEW_CHANNEL)
            .map_err(|_| ErrorCode::ChannelNotFound)?;
        let space = self.channel_with(user_id, channel_id, Permissions::SEND_MESSAGES)?;
        if !space.members.contains_key(&target_id) {
            return Err(ErrorCode::MemberNotFound.into());
        }
        if !space.can_view(channel_id, target_id, self.facts.is_admin(target_id)) {
            return Err(ErrorCode::PokeTargetNoAccess.into());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                let name = name_in(write, &space, target_id)?.ok_or(ErrorCode::MemberNotFound)?;
                // Only a poke that happens counts.
                app.pokes.take(user_id)?;

                // The name is for when they are no longer in the space.
                let content = json!({
                    "event": "channel_poke",
                    "targetUserId": target_id,
                    "targetDisplayName": name,
                });
                let message =
                    app.write_system_message(write, channel_id, user_id, content.to_string())?;
                let event = ServerEvent::ChannelPoke { message };
                app.announce(write, Audience::Channel(channel_id), event);
                Ok::<_, Failure>(())
            })
            .await?;

        Ok(())
    }
}

/// What somebody is called in a space, `None` if they are not in it.
fn name_in(connection: &Connection, space: &Space, user_id: UserId) -> Result<Option<String>> {
    let nickname: Option<Option<String>> = connection
        .query_row(
            "SELECT nickname FROM space_members WHERE space_id = ?1 AND user_id = ?2",
            (space.id, user_id),
            |row| row.get(0),
        )
        .optional()?;
    let Some(nickname) = nickname else {
        return Ok(None);
    };
    if let Some(nickname) = nickname.filter(|nickname| !nickname.is_empty()) {
        return Ok(Some(nickname));
    }

    Ok(ProfileRow::load(connection, user_id)?.map(|profile| profile.shown_name().to_owned()))
}
