//! What the events of calls do.

use std::sync::Arc;

use veyvox_protocol::{ClientEvent, ErrorCode};
use veyvox_services::{Result, facts::Silence, hub::Session};

use crate::Server;

pub(super) async fn handle(
    server: &Server,
    session: &Arc<Session>,
    event: ClientEvent,
) -> Result<()> {
    let app = &server.app;
    let user_id = session.user_id;

    match event {
        ClientEvent::VoiceJoin { channel_id } => app.join_voice(session, channel_id),
        ClientEvent::VoiceLeave {} => {
            app.leave_voice(session);
            Ok(())
        }
        ClientEvent::VoiceStatus { status } => {
            app.report_voice_status(session, status);
            Ok(())
        }
        ClientEvent::VoiceMedia { id, request } => app.ask_media(session, id, request),
        ClientEvent::VoiceSpaceMute {
            user_id: target,
            muted,
            channel_id,
        } => {
            app.silence(user_id, target, channel_id, Silence::Mute, muted)
                .await
        }
        ClientEvent::VoiceSpaceDeafen {
            user_id: target,
            deafened,
            channel_id,
        } => {
            app.silence(user_id, target, channel_id, Silence::Deafen, deafened)
                .await
        }
        ClientEvent::VoiceMove {
            user_id: target,
            target_channel_id,
        } => app.move_in_voice(user_id, target, target_channel_id),
        ClientEvent::VoiceDisconnect {
            user_id: target,
            channel_id,
        } => app.disconnect_from_voice(user_id, target, channel_id),
        ClientEvent::BotVoiceJoin { channel_id } => app.join_voice_as_bot(session, channel_id),
        ClientEvent::BotVoiceLeave { channel_id } => {
            app.leave_voice_as_bot(session, channel_id);
            Ok(())
        }
        ClientEvent::BotVoiceSound { channel_id, opus } => {
            app.play_in_voice(session, channel_id, opus)
        }
        ClientEvent::DmCallStart { dm_channel_id } => app.start_call(session, dm_channel_id),
        ClientEvent::DmCallAccept { dm_channel_id } => app.accept_call(session, dm_channel_id),
        ClientEvent::DmCallReject { dm_channel_id } => {
            app.reject_call(user_id, dm_channel_id);
            Ok(())
        }
        ClientEvent::DmCallEnd { dm_channel_id } => {
            app.end_call(user_id, dm_channel_id);
            Ok(())
        }
        _ => Err(ErrorCode::ValidationFailed.into()),
    }
}
