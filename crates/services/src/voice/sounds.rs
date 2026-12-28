//! Sounds that somebody plays for everybody in a call.

use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{ErrorCode, ServerEvent};

use crate::{App, Result};

impl App {
    /// Whether somebody is in a call in which others can hear them.
    ///
    /// # Errors
    ///
    /// Refuses with `soundboard_voice_required`, `soundboard_muted` or
    /// `soundboard_deafened`. Whoever muted themselves can play sounds.
    pub(crate) fn check_can_play_sound(&self, user_id: UserId, id: ConversationId) -> Result<()> {
        let rooms = self.voice.rooms.lock();
        let seat = rooms
            .main_room(user_id)
            .filter(|(room, _)| *room == id)
            .and_then(|(_, room)| room.seat(user_id))
            .filter(|seat| self.hub.is_session_connected(user_id, seat.session))
            .ok_or(ErrorCode::SoundboardVoiceRequired)?;

        if seat.imposed.space_muted || seat.imposed.permission_muted {
            Err(ErrorCode::SoundboardMuted.into())
        } else if seat.shown_status().is_deafened {
            Err(ErrorCode::SoundboardDeafened.into())
        } else {
            Ok(())
        }
    }

    /// Tells everybody in a call who hears something, on the device they are there with.
    pub(crate) fn tell_listeners(&self, id: ConversationId, event: &ServerEvent) {
        let rooms = self.voice.rooms.lock();
        for seat in rooms.get(id).into_iter().flat_map(|room| &room.seats) {
            if !seat.shown_status().is_deafened {
                self.hub.tell_session(seat.user_id, seat.session, event);
            }
        }
    }
}
