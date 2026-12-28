//! The link to `veyvox-media`, which carries sound and pictures.
//!
//! This side decides who may be where and do what; that side knows nothing else. It
//! may stop and start again at any time: whoever is in a call then connects again.

use tokio::sync::mpsc;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::{
    ErrorCode, ServerEvent,
    media::{FromMedia, MediaEvent, MediaRequest, Peer, ToMedia},
};

use super::rooms::Seat;
use crate::{App, Result, hub::Session};

impl App {
    /// The media server started, for the first time or again. It gets everybody who is
    /// in a call.
    pub fn media_started(&self, link: mpsc::Sender<ToMedia>) {
        let rooms = self.voice.rooms.lock();
        *self.voice.media.lock() = Some(link);

        for (id, room) in rooms.iter() {
            for seat in &room.seats {
                self.enter_media(id, seat);
            }
        }
    }

    /// The media server stopped. Calls go on without sound until it is back.
    pub fn media_stopped(&self) {
        let rooms = self.voice.rooms.lock();
        if self.voice.media.lock().take().is_none() {
            return;
        }

        for (id, room) in rooms.iter() {
            for seat in &room.seats {
                self.tell_seat(id, seat, MediaEvent::Unavailable);
            }
        }
    }

    /// Hands on what the media server says.
    pub fn heard_from_media(&self, message: FromMedia) {
        let FromMedia::Tell { peer, event } = message else {
            return;
        };
        let rooms = self.voice.rooms.lock();
        // Whoever left meanwhile does not need it.
        let found = rooms.iter().find_map(|(id, room)| {
            let seat = room.seats.iter().find(|seat| seat.peer == peer)?;
            Some((id, seat))
        });

        if let Some((id, seat)) = found {
            self.tell_seat(id, seat, event);
        }
    }

    /// Hands on what a client asks of the media server.
    ///
    /// # Errors
    ///
    /// Refuses with `voice_not_connected` if this device is not in a call.
    pub fn ask_media(&self, session: &Session, id: u32, request: MediaRequest) -> Result<()> {
        let peer = self.peer_of(session).ok_or(ErrorCode::VoiceNotConnected)?;
        self.tell_media(ToMedia::Ask { peer, id, request });
        Ok(())
    }

    /// Plays a packet of Opus in a channel a bot is in, right after the ones before.
    ///
    /// # Errors
    ///
    /// Refuses with `bot_account_required`, or `voice_not_connected` if this session is
    /// not in that channel.
    pub fn play_in_voice(&self, session: &Session, id: ConversationId, opus: String) -> Result<()> {
        let user_id = session.user_id;
        let is_bot = self
            .facts
            .account(user_id)
            .is_some_and(|account| account.is_bot);
        if !is_bot {
            return Err(ErrorCode::BotAccountRequired.into());
        }

        let peer = self
            .voice
            .rooms
            .lock()
            .get(id)
            .and_then(|room| room.seat(user_id))
            .filter(|seat| seat.session == session.id)
            .map(|seat| seat.peer)
            .ok_or(ErrorCode::VoiceNotConnected)?;
        self.tell_media(ToMedia::Sound { peer, opus });
        Ok(())
    }

    fn peer_of(&self, session: &Session) -> Option<Peer> {
        let rooms = self.voice.rooms.lock();
        let (_, room) = rooms.main_room(session.user_id)?;
        let seat = room.seat(session.user_id)?;
        (seat.session == session.id).then_some(seat.peer)
    }

    pub(super) fn enter_media(&self, id: ConversationId, seat: &Seat) {
        let is_told = self.tell_media(ToMedia::Enter {
            peer: seat.peer,
            room: id,
            user_id: seat.user_id,
            allowed: seat.allowed,
        });
        if !is_told {
            self.tell_seat(id, seat, MediaEvent::Unavailable);
        }
    }

    /// Returns whether there is a media server to tell. One that does not keep up with
    /// what little it is told is broken, and is started again.
    pub(super) fn tell_media(&self, message: ToMedia) -> bool {
        let mut media = self.voice.media.lock();
        let Some(link) = media.as_ref() else {
            return false;
        };

        if link.try_send(message).is_ok() {
            return true;
        }
        tracing::error!("the media server does not take what it is told");
        *media = None;
        false
    }

    fn tell_seat(&self, id: ConversationId, seat: &Seat, event: MediaEvent) {
        self.hub.tell_session(
            seat.user_id,
            seat.session,
            &ServerEvent::VoiceMedia {
                channel_id: id,
                event,
            },
        );
    }
}
