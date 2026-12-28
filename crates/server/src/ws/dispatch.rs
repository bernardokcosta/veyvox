//! What each event of a client does.

use std::sync::Arc;

use veyvox_domain::ids::ConversationId;
use veyvox_protocol::{ClientEvent, CreateMessage};
use veyvox_services::{Result, hub::Session};

use crate::Server;

/// Whether the event is about this moment and worth nothing a second later. These
/// have a limit of their own, so that many of them never keep somebody from leaving a
/// call.
const fn is_passing(event: &ClientEvent) -> bool {
    matches!(
        event,
        ClientEvent::TypingStart { .. }
            | ClientEvent::DmTypingStart { .. }
            | ClientEvent::ActivityUpdate { .. }
            | ClientEvent::PresenceUpdate { .. }
            | ClientEvent::ChannelAck { .. }
            | ClientEvent::MarkUnread { .. }
    )
}

/// The direct conversation a refusal is about, so that the client knows which call
/// did not work.
pub(super) const fn call_of(event: &ClientEvent) -> Option<ConversationId> {
    match event {
        ClientEvent::DmCallStart { dm_channel_id }
        | ClientEvent::DmCallAccept { dm_channel_id } => Some(*dm_channel_id),
        _ => None,
    }
}

pub(super) async fn handle(
    server: &Server,
    session: &Arc<Session>,
    event: ClientEvent,
) -> Result<()> {
    let app = &server.app;
    let user_id = session.user_id;

    let limit = match &event {
        ClientEvent::BotVoiceSound { .. } => &server.bot_sounds,
        event if is_passing(event) => &server.passing_events,
        _ => &server.events,
    };
    limit.take(user_id)?;

    match event {
        ClientEvent::MessageCreate {
            channel_id,
            content,
            reply_to_id,
        } => {
            let request = CreateMessage {
                content: Some(content),
                reply_to_id,
                ..CreateMessage::default()
            };
            app.send_message(user_id, channel_id, request)
                .await
                .map(drop)
        }
        ClientEvent::MessageEdit {
            message_id,
            content,
        } => app
            .edit_message(user_id, message_id, &content)
            .await
            .map(drop),
        ClientEvent::MessageDelete { message_id } => app.delete_message(user_id, message_id).await,
        ClientEvent::DmMessageCreate {
            dm_channel_id,
            content,
            attachments,
            reply_to_id,
        } => {
            let request = CreateMessage {
                content,
                attachments,
                reply_to_id,
                client_id: None,
            };
            app.send_dm(user_id, dm_channel_id, request).await.map(drop)
        }
        ClientEvent::DmMessageEdit {
            message_id,
            content,
        } => app
            .edit_dm_message(user_id, message_id, &content)
            .await
            .map(drop),
        ClientEvent::DmMessageDelete { message_id } => {
            app.delete_dm_message(user_id, message_id).await
        }
        ClientEvent::PresenceUpdate { status } => app.choose_status(user_id, status).await,
        ClientEvent::ActivityUpdate { activities } => {
            app.report_activities(session, &activities).await
        }
        ClientEvent::UnreadCount { channel_ids } => {
            session.send(&app.count_unread(user_id, channel_ids).await?);
            Ok(())
        }
        ClientEvent::ChannelAck {
            channel_id,
            message_id,
        } => app.acknowledge(user_id, channel_id, message_id).await,
        ClientEvent::MarkUnread {
            channel_id,
            message_id,
        } => app.mark_unread(user_id, channel_id, message_id).await,
        ClientEvent::TypingStart { channel_id } => {
            app.show_typing(user_id, channel_id);
            Ok(())
        }
        ClientEvent::DmTypingStart { dm_channel_id } => {
            app.show_dm_typing(user_id, dm_channel_id);
            Ok(())
        }
        ClientEvent::ReactionAdd { message_id, emoji } => {
            app.react(user_id, message_id, emoji).await.map(drop)
        }
        ClientEvent::ReactionRemove { message_id, emoji } => {
            app.unreact(user_id, message_id, emoji).await.map(drop)
        }
        ClientEvent::ChannelPoke {
            channel_id,
            target_user_id,
        } => app.poke(user_id, channel_id, target_user_id).await,
        event => super::voice::handle(server, session, event).await,
    }
}
