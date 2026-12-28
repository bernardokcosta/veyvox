//! Direct conversations as clients get them.

use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{DmChannel, DmPreview, MessageKind, PreviewAttachment};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use crate::{
    Result, accounts::ProfileRow, facts::Dm, messages::view::MessageRow, presence::Presence,
};

/// A conversation with its members and its newest message.
///
/// # Errors
///
/// Fails if something of it cannot be read.
pub fn load_dm(connection: &Connection, presence: &Presence, dm: &Dm) -> Result<Option<DmChannel>> {
    let found = connection
        .prepare_cached(
            "SELECT created_at, name, icon, metadata_updated_at FROM dm_channels WHERE id = ?1",
        )?
        .query_row([dm.id], |row| {
            Ok(DmChannel {
                id: dm.id,
                owner_id: dm.owner_id,
                created_at: row.get(0)?,
                members: Vec::new(),
                last_message: None,
                name: row.get(1)?,
                icon: row.get(2)?,
                metadata_updated_at: row.get(3)?,
            })
        })
        .optional()?;
    let Some(mut channel) = found else {
        return Ok(None);
    };

    for user_id in dm.member_ids() {
        channel
            .members
            .extend(ProfileRow::load(connection, user_id)?.map(|profile| profile.view(presence)));
    }
    channel.last_message = load_preview(connection, dm.id)?;
    Ok(Some(channel))
}

/// The newest message of a conversation, notices about pins aside.
fn load_preview(connection: &Connection, id: ConversationId) -> Result<Option<DmPreview>> {
    let newest = connection
        .prepare_cached(&format!(
            "SELECT {} FROM messages WHERE conversation_id = ?1 \
             AND NOT EXISTS (SELECT 1 FROM dm_pin_notices WHERE message_id = messages.id) ORDER BY id DESC LIMIT 1",
            MessageRow::COLUMNS
        ))?
        .query_row([id], MessageRow::read)
        .optional()?;
    let Some(message) = newest else {
        return Ok(None);
    };

    let attachments = connection
        .prepare_cached(
            "SELECT mimetype, original_name FROM attachments WHERE message_id = ?1 ORDER BY id",
        )?
        .query_map([message.id], |row| {
            Ok(PreviewAttachment {
                mimetype: row.get(0)?,
                filename: row.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Some(DmPreview {
        id: message.id,
        dm_channel_id: id,
        user_id: message.user_id.unwrap_or(UserId::new(0)),
        content: message.content,
        created_at: message.created_at,
        kind: message.kind,
        attachments,
    }))
}

/// Whether a message can be answered, edited and the like.
#[must_use]
pub fn is_written(message: &MessageRow) -> bool {
    message.kind == MessageKind::User
}

/// The conversations somebody keeps in their sidebar, in their order.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn load_sidebar(connection: &Connection, user_id: UserId) -> Result<Vec<ConversationId>> {
    let ids = connection
        .prepare_cached(
            "SELECT sidebar_dms.dm_channel_id FROM sidebar_dms \
             JOIN dm_members ON dm_members.dm_channel_id = sidebar_dms.dm_channel_id \
               AND dm_members.user_id = sidebar_dms.user_id \
             JOIN dm_channels ON dm_channels.id = sidebar_dms.dm_channel_id AND dm_channels.deleted_at IS NULL \
             WHERE sidebar_dms.user_id = ?1 ORDER BY sidebar_dms.position",
        )?
        .query_map([user_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}
