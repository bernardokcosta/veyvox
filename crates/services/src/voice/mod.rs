//! Calls: who is in which one, on which device, and what they may do there.
//!
//! All of it is in memory, behind one lock. Whoever changes it also tells people
//! before letting go of the lock, so that everybody hears of changes in the order
//! they happened. Nothing waits while the lock is held.
//!
//! Sound and pictures go through another program, see [`media`].

mod calls;
mod media;
mod moderation;
mod rooms;
mod sounds;

use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::mpsc;
use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{
    ActiveCall, CallState, ChannelKind, ErrorCode, ServerEvent, VoiceRestriction, VoiceSnapshot,
    VoiceStatus,
    media::{Allowed, ToMedia},
};

use self::{
    calls::Record,
    rooms::{Kind, Rooms, Seat},
};
use crate::{
    App, Refusal, Result, clock,
    facts::Space,
    games::RoomId,
    hub::{Audience, Session},
};

pub(crate) use calls::{keep_records, mark_interrupted};

/// How many voice channels a bot can be in at once.
pub const MAX_BOT_SEATS: u8 = 25;

/// What `voice_state_update` says.
const JOINED: &str = "join";
const LEFT: &str = "leave";

/// Why somebody's device is not in a call any more.
mod reason {
    pub const DISPLACED: &str = "displaced";
    pub const REJECTED: &str = "rejected";
}

/// The calls of the instance.
pub struct Voice {
    rooms: Mutex<Rooms>,
    media: Mutex<Option<mpsc::Sender<ToMedia>>>,
    records: mpsc::Sender<Record>,
}

/// Where somebody talks and how others see them there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoicePlace {
    /// The voice channel or direct conversation.
    pub room: ConversationId,
    /// The space, for a voice channel.
    pub space_id: Option<SpaceId>,
    /// The session of the device they talk with.
    pub session: u64,
    /// What is switched on, with what is imposed on them.
    pub status: VoiceStatus,
}

impl Voice {
    /// Also returns the records of calls to be stored, for [`keep_records`].
    pub(crate) fn new() -> (Self, mpsc::Receiver<Record>) {
        let (records, waiting) = calls::queue();
        let voice = Self {
            rooms: Mutex::default(),
            media: Mutex::default(),
            records,
        };
        (voice, waiting)
    }

    /// Where somebody talks, if they do.
    #[must_use]
    pub fn place_of(&self, user_id: UserId) -> Option<VoicePlace> {
        let rooms = self.rooms.lock();
        let (id, room) = rooms.main_room(user_id)?;
        let seat = room.seat(user_id)?;

        Some(VoicePlace {
            room: id,
            space_id: room.space_id(),
            session: seat.session,
            status: seat.shown_status(),
        })
    }

    /// Who is in a call, in the order they came.
    #[must_use]
    pub fn people_in(&self, id: ConversationId) -> Vec<UserId> {
        self.rooms
            .lock()
            .get(id)
            .map_or_default(rooms::Room::user_ids)
    }

    /// How many people are in calls.
    #[must_use]
    pub fn count(&self) -> usize {
        self.rooms
            .lock()
            .iter()
            .map(|(_, room)| room.seats.len())
            .sum()
    }
}

impl App {
    /// Goes into a voice channel, out of whatever call somebody was in. From there on
    /// `session` is the device they talk with.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found`, `voice_channel_required` or
    /// `voice_connect_forbidden`. Whoever was in that channel leaves it then.
    pub fn join_voice(&self, session: &Session, id: ConversationId) -> Result<()> {
        let user_id = session.user_id;
        let space = self.voice_channel_for(user_id, id);
        let mut rooms = self.voice.rooms.lock();

        let space = match space {
            Ok(space) => space,
            Err(failure) => {
                if rooms.main_room(user_id).is_some_and(|(room, _)| room == id) {
                    self.vacate(&mut rooms, id, user_id);
                }
                session.send(&disconnected(user_id, id, Some(reason::REJECTED)));
                return Err(failure);
            }
        };

        match rooms.get(id).and_then(|room| room.seat(user_id)) {
            Some(seat) if seat.is_extra => return Ok(()),
            Some(_) => {
                self.take_over(&mut rooms, id, session);
                session.send(&ServerEvent::SpaceVoiceState {
                    space_id: space.id,
                    voice: self.snapshot(&rooms, user_id, &[space]),
                });
                return Ok(());
            }
            None => {}
        }

        self.leave_for(&mut rooms, session);
        self.stop_ringing_of(&mut rooms, user_id, None);
        rooms.open(id, Kind::Channel(space.id), clock::now());
        self.take_seat(&mut rooms, id, user_id, session.id, false);
        Ok(())
    }

    /// Puts a bot into a voice channel without taking it out of others.
    ///
    /// # Errors
    ///
    /// Refuses like [`join_voice`](Self::join_voice), and with `bot_account_required`
    /// or `bot_voice_limit`.
    pub fn join_voice_as_bot(&self, session: &Session, id: ConversationId) -> Result<()> {
        let user_id = session.user_id;
        if !self
            .facts
            .account(user_id)
            .is_some_and(|account| account.is_bot)
        {
            return Err(ErrorCode::BotAccountRequired.into());
        }
        let space = self.voice_channel_for(user_id, id)?;

        let mut rooms = self.voice.rooms.lock();
        let seats = rooms.rooms_of(user_id);
        if let Some(seat) = rooms.get(id).and_then(|room| room.seat(user_id)) {
            if seat.session != session.id {
                self.take_over(&mut rooms, id, session);
            }
            return Ok(());
        }
        if seats.len() >= usize::from(MAX_BOT_SEATS) {
            return Err(Refusal::new(ErrorCode::BotVoiceLimit)
                .with("max", MAX_BOT_SEATS)
                .into());
        }

        rooms.open(id, Kind::Channel(space.id), clock::now());
        self.take_seat(&mut rooms, id, user_id, session.id, true);
        Ok(())
    }

    /// Leaves whatever call somebody is in. Does nothing if they went on from another
    /// device.
    pub fn leave_voice(&self, session: &Session) {
        let user_id = session.user_id;
        let mut rooms = self.voice.rooms.lock();
        let place = rooms
            .main_room(user_id)
            .and_then(|(id, room)| Some((id, room.seat(user_id)?.session)));

        if let Some((id, device)) = place
            && (device == session.id || !self.hub.is_session_connected(user_id, device))
        {
            self.vacate(&mut rooms, id, user_id);
        }
    }

    /// Takes a bot out of one channel.
    pub fn leave_voice_as_bot(&self, session: &Session, id: ConversationId) {
        let mut rooms = self.voice.rooms.lock();
        let is_there = rooms
            .get(id)
            .and_then(|room| room.seat(session.user_id))
            .is_some_and(|seat| seat.is_extra);

        if is_there {
            self.vacate(&mut rooms, id, session.user_id);
        }
    }

    /// Shows what somebody switched on and off. Only the device that is in the call
    /// has a say.
    pub fn report_voice_status(&self, session: &Session, status: VoiceStatus) {
        let user_id = session.user_id;
        let mut rooms = self.voice.rooms.lock();
        let Some(id) = rooms.main_room(user_id).map(|(id, _)| id) else {
            return;
        };
        let audience = audience_of(&rooms, id);
        let Some(seat) = rooms
            .get_mut(id)
            .and_then(|room| room.seat_mut(user_id))
            .filter(|seat| seat.session == session.id)
        else {
            return;
        };

        seat.status = VoiceStatus {
            // Only a room that is open in this call is shown.
            game: status.game.and_then(|game| self.games.shown(id, &game)),
            ..status
        };
        let shown = seat.status.game.as_ref().map(|game| RoomId {
            channel_id: id,
            game_id: game.game_id.clone(),
            room_id: game.room_id.clone(),
        });
        self.stay_in_arena(user_id, shown.as_ref());
        self.update_allowed(id, seat);
        self.hub.publish(
            &audience,
            &ServerEvent::VoiceStatusUpdate {
                user_id,
                channel_id: id,
                status: seat.shown_status(),
            },
        );
    }

    /// A room of a game is over: nobody is shown in it any more.
    pub(crate) fn close_voice_game(&self, id: ConversationId, game_id: &str, room_id: &str) {
        let mut rooms = self.voice.rooms.lock();
        let audience = audience_of(&rooms, id);
        let Some(room) = rooms.get_mut(id) else {
            return;
        };
        for seat in &mut room.seats {
            let was_there = seat
                .status
                .game
                .take_if(|game| game.game_id == game_id && game.room_id == room_id)
                .is_some();
            if was_there {
                self.hub.publish(
                    &audience,
                    &ServerEvent::VoiceStatusUpdate {
                        user_id: seat.user_id,
                        channel_id: id,
                        status: seat.shown_status(),
                    },
                );
            }
        }
    }

    /// Roles, overrides, members or the channel for people who are away changed in a
    /// space: whoever may not be in a call any more leaves it, others are muted or
    /// not, and everybody gets to know the calls they see now.
    pub fn voice_access_changed(&self, space_id: SpaceId) {
        let mut rooms = self.voice.rooms.lock();
        let ids = rooms.rooms_in(space_id);
        if ids.is_empty() {
            return;
        }
        let space = self.facts.space(space_id);

        for id in ids {
            let users = rooms.get(id).map_or_default(rooms::Room::user_ids);
            for user_id in users {
                match &space {
                    Some(space) if self.may_be_in(space, id, user_id) => {
                        self.update_seat(&mut rooms, id, user_id);
                    }
                    _ => self.throw_out(&mut rooms, id, user_id),
                }
            }
        }

        if let Some(space) = space {
            self.hub.publish_each(&Audience::Space(space_id), |viewer| {
                Some(ServerEvent::SpaceVoiceState {
                    space_id,
                    voice: self.snapshot(&rooms, viewer, &[Arc::clone(&space)]),
                })
            });
        }
    }

    /// A voice channel is gone, or is not one any more: so is its call.
    pub fn voice_channel_deleted(&self, id: ConversationId) {
        let mut rooms = self.voice.rooms.lock();
        for user_id in rooms.get(id).map_or_default(rooms::Room::user_ids) {
            self.throw_out(&mut rooms, id, user_id);
        }
    }

    /// An account left everything: it was deleted, or signed out everywhere.
    pub fn end_voice(&self, user_id: UserId) {
        let mut rooms = self.voice.rooms.lock();
        for id in rooms.rooms_of(user_id) {
            self.throw_out(&mut rooms, id, user_id);
        }
        self.stop_ringing_of(&mut rooms, user_id, None);
    }

    /// Nobody comes back for this session, so what it was in ends. Of a bot that
    /// cannot come back only what it took besides its main seat, which happens sooner.
    pub(crate) fn end_voice_of(&self, session: &Session, only_extra: bool) {
        let user_id = session.user_id;
        let mut rooms = self.voice.rooms.lock();
        for id in rooms.rooms_of(user_id) {
            let is_over = rooms
                .get(id)
                .and_then(|room| room.seat(user_id))
                .is_some_and(|seat| seat.session == session.id && (seat.is_extra || !only_extra));
            if is_over {
                self.vacate(&mut rooms, id, user_id);
            }
        }

        if !only_extra {
            self.stop_ringing_of(&mut rooms, user_id, Some(session.id));
        }
    }

    /// The calls somebody sees, for `ready`.
    pub(crate) fn voice_for(
        &self,
        viewer: UserId,
        spaces: &[Arc<Space>],
    ) -> (VoiceSnapshot, Vec<ActiveCall>) {
        let rooms = self.voice.rooms.lock();
        let mut voice = self.snapshot(&rooms, viewer, spaces);
        let mut active = Vec::new();

        for (id, room) in rooms.iter() {
            let Some(call) = room.call() else { continue };
            let is_member = self.facts.dm(id).is_some_and(|dm| dm.is_member(viewer));
            // Who declined is not called again because they connected again.
            let is_declined = call.answered_at.is_none() && call.declined.contains(&viewer);
            if !is_member || is_declined {
                continue;
            }

            if !room.seats.is_empty() {
                voice.voice_states.insert(id, room.user_ids());
                add_statuses(&mut voice, room);
            }
            active.push(ActiveCall {
                dm_channel_id: id,
                caller_id: call.caller,
                participants: room.user_ids(),
                started_at: room.started_at,
                state: if call.answered_at.is_some() {
                    CallState::Active
                } else {
                    CallState::Ringing
                },
                waiting_until: call.waiting_until,
            });
        }
        (voice, active)
    }

    fn voice_channel_for(&self, user_id: UserId, id: ConversationId) -> Result<Arc<Space>> {
        let space = self.facts.space_of(id).ok_or(ErrorCode::ChannelNotFound)?;
        if !space.members.contains_key(&user_id) {
            return Err(ErrorCode::NotSpaceMember.into());
        }
        if space.channels.get(&id).map(|channel| channel.kind) != Some(ChannelKind::Voice) {
            return Err(ErrorCode::VoiceChannelRequired.into());
        }

        if self.may_be_in(&space, id, user_id) {
            Ok(space)
        } else {
            Err(ErrorCode::VoiceConnectForbidden.into())
        }
    }

    fn may_be_in(&self, space: &Space, id: ConversationId, user_id: UserId) -> bool {
        let own = space.permissions_in(id, user_id, self.facts.is_admin(user_id));
        space.members.contains_key(&user_id)
            && own.allows(Permissions::VIEW_CHANNEL.union(Permissions::CONNECT))
    }

    /// Makes `session` the device somebody talks with, in the call they are in.
    fn take_over(&self, rooms: &mut Rooms, id: ConversationId, session: &Session) {
        let user_id = session.user_id;
        let Some(old) = rooms.hand_over(id, user_id, session.id) else {
            return;
        };

        if old.session != session.id {
            self.hub.tell_session(
                user_id,
                old.session,
                &disconnected(user_id, id, Some(reason::DISPLACED)),
            );
        }
        self.tell_media(ToMedia::Leave { peer: old.peer });
        if let Some(seat) = rooms.get(id).and_then(|room| room.seat(user_id)) {
            self.enter_media(id, seat);
        }
    }

    /// Takes somebody out of the call they are in, because `session` goes elsewhere.
    fn leave_for(&self, rooms: &mut Rooms, session: &Session) {
        let user_id = session.user_id;
        let Some(id) = rooms.main_room(user_id).map(|(id, _)| id) else {
            return;
        };

        if let Some(seat) = self.vacate(rooms, id, user_id)
            && seat.session != session.id
        {
            self.hub.tell_session(
                user_id,
                seat.session,
                &disconnected(user_id, id, Some(reason::DISPLACED)),
            );
        }
    }

    /// Seats somebody and tells everybody who can see it.
    fn take_seat(
        &self,
        rooms: &mut Rooms,
        id: ConversationId,
        user_id: UserId,
        session: u64,
        is_extra: bool,
    ) {
        if rooms.sit(id, user_id, session, is_extra).is_none() {
            return;
        }

        let elapsed = rooms
            .get(id)
            .filter(|room| room.space_id().is_some())
            .map(|room| room.elapsed_seconds(clock::now()));
        self.hub.publish(
            &audience_of(rooms, id),
            &ServerEvent::VoiceStateUpdate {
                channel_id: id,
                user_id,
                action: JOINED,
                channel_elapsed_seconds: elapsed,
            },
        );
        self.update_seat(rooms, id, user_id);
        if let Some(seat) = rooms.get(id).and_then(|room| room.seat(user_id)) {
            self.enter_media(id, seat);
        }
    }

    /// Takes somebody's seat away and tells everybody who can see it.
    fn vacate(&self, rooms: &mut Rooms, id: ConversationId, user_id: UserId) -> Option<Seat> {
        let audience = audience_of(rooms, id);
        let space_id = rooms.get(id)?.space_id();
        let seat = rooms.stand_up(id, user_id)?;

        if !seat.is_extra {
            self.leave_arena(user_id);
        }
        self.tell_media(ToMedia::Leave { peer: seat.peer });
        self.hub.publish(
            &audience,
            &ServerEvent::VoiceStateUpdate {
                channel_id: id,
                user_id,
                action: LEFT,
                channel_elapsed_seconds: None,
            },
        );
        if let Some(space_id) = space_id
            && seat.imposed.permission_muted
        {
            self.hub.publish(
                &audience,
                &ServerEvent::VoicePermissionMuted {
                    user_id,
                    space_id,
                    channel_id: seat.is_extra.then_some(id),
                    muted: false,
                },
            );
        }
        if space_id.is_none() {
            self.after_somebody_left(rooms, id);
        }
        Some(seat)
    }

    /// Takes somebody out who did not ask for it, and tells their device.
    fn throw_out(&self, rooms: &mut Rooms, id: ConversationId, user_id: UserId) {
        if let Some(seat) = self.vacate(rooms, id, user_id) {
            self.hub
                .tell_session(user_id, seat.session, &disconnected(user_id, id, None));
        }
    }

    /// Works out again what is imposed on somebody, and tells what changed.
    fn update_seat(&self, rooms: &mut Rooms, id: ConversationId, user_id: UserId) {
        let Some(space) = rooms
            .get(id)
            .and_then(rooms::Room::space_id)
            .and_then(|space_id| self.facts.space(space_id))
        else {
            return;
        };
        let Some(seat) = rooms.get_mut(id).and_then(|room| room.seat_mut(user_id)) else {
            return;
        };

        let own = space.permissions_in(id, user_id, self.facts.is_admin(user_id));
        let silenced = space
            .silenced
            .get(&(user_id, seat.is_extra.then_some(id)))
            .copied()
            .unwrap_or_default();
        let before = std::mem::replace(
            &mut seat.imposed,
            VoiceRestriction {
                space_muted: silenced.muted,
                space_deafened: silenced.deafened,
                permission_muted: !own.allows(Permissions::SPEAK) || is_afk(&space, id),
            },
        );
        self.update_allowed(id, seat);
        self.announce_imposed(space.id, id, seat, before);
    }

    fn announce_imposed(
        &self,
        space_id: SpaceId,
        id: ConversationId,
        seat: &Seat,
        before: VoiceRestriction,
    ) {
        let (user_id, now) = (seat.user_id, seat.imposed);
        let audience = Audience::Channel(id);

        if before.space_muted != now.space_muted {
            self.hub.publish(
                &audience,
                &ServerEvent::VoiceSpaceMuted {
                    user_id,
                    channel_id: id,
                    space_id,
                    muted: now.space_muted,
                    bot_seat: seat.is_extra,
                },
            );
        }
        if before.space_deafened != now.space_deafened {
            self.hub.publish(
                &audience,
                &ServerEvent::VoiceSpaceDeafened {
                    user_id,
                    channel_id: id,
                    space_id,
                    deafened: now.space_deafened,
                    bot_seat: seat.is_extra,
                },
            );
        }
        if before.permission_muted != now.permission_muted {
            self.hub.publish(
                &audience,
                &ServerEvent::VoicePermissionMuted {
                    user_id,
                    space_id,
                    channel_id: seat.is_extra.then_some(id),
                    muted: now.permission_muted,
                },
            );
        }
    }

    /// Works out again what the media server lets somebody do.
    fn update_allowed(&self, id: ConversationId, seat: &mut Seat) {
        let own = self
            .facts
            .space_of(id)
            .map(|space| space.permissions_in(id, seat.user_id, self.facts.is_admin(seat.user_id)));
        let may_stream = own.is_none_or(|own| own.allows(Permissions::STREAM));
        let allowed = Allowed {
            speak: !seat.imposed.space_muted && !seat.imposed.permission_muted,
            camera: !seat.imposed.permission_muted,
            screen: may_stream,
            hear: !seat.imposed.space_deafened && !seat.status.is_deafened,
        };

        if seat.allowed != allowed {
            seat.allowed = allowed;
            self.tell_media(ToMedia::Allow {
                peer: seat.peer,
                allowed,
            });
        }
    }

    /// The calls of these spaces that somebody can see.
    fn snapshot(&self, rooms: &Rooms, viewer: UserId, spaces: &[Arc<Space>]) -> VoiceSnapshot {
        let is_admin = self.facts.is_admin(viewer);
        let now = clock::now();
        let mut voice = VoiceSnapshot::default();

        for (id, room) in rooms.iter() {
            let Some(space) = room
                .space_id()
                .and_then(|space_id| spaces.iter().find(|space| space.id == space_id))
            else {
                continue;
            };
            if !space.can_view(id, viewer, is_admin) {
                continue;
            }

            voice.voice_states.insert(id, room.user_ids());
            voice
                .voice_channel_elapsed_seconds
                .insert(id, room.elapsed_seconds(now));
            add_statuses(&mut voice, room);
            for seat in room
                .seats
                .iter()
                .filter(|seat| seat.imposed != VoiceRestriction::default())
            {
                let key = if seat.is_extra {
                    format!("{}:{}:{id}", space.id, seat.user_id)
                } else {
                    format!("{}:{}", space.id, seat.user_id)
                };
                voice.space_voice_states.insert(key, seat.imposed);
            }
        }
        voice
    }
}

fn add_statuses(voice: &mut VoiceSnapshot, room: &rooms::Room) {
    voice.voice_user_states.extend(
        room.seats
            .iter()
            .filter(|seat| !seat.is_extra)
            .map(|seat| (seat.user_id, seat.shown_status())),
    );
}

/// Whoever sees a call.
fn audience_of(rooms: &Rooms, id: ConversationId) -> Audience {
    match rooms.get(id).map(|room| &room.kind) {
        Some(Kind::Direct(_)) => Audience::Dm(id),
        Some(Kind::Channel(_)) | None => Audience::Channel(id),
    }
}

fn is_afk(space: &Space, id: ConversationId) -> bool {
    space.afk_channel_id == Some(id)
}

const fn disconnected(
    user_id: UserId,
    channel_id: ConversationId,
    reason: Option<&'static str>,
) -> ServerEvent {
    ServerEvent::VoiceDisconnected {
        user_id,
        channel_id,
        reason,
    }
}
