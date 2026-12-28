//! Who sits where. State alone: what it means and who is told is decided outside.

use std::collections::{HashMap, HashSet};

use veyvox_domain::ids::{ConversationId, MessageId, SpaceId, UserId};
use veyvox_protocol::{
    VoiceRestriction, VoiceStatus,
    media::{Allowed, Peer},
};

/// Every call that is going on.
#[derive(Debug, Default)]
pub(super) struct Rooms {
    by_id: HashMap<ConversationId, Room>,
    /// Where somebody talks. A bot can listen and play in more places.
    main: HashMap<UserId, ConversationId>,
    last_peer: Peer,
}

/// A call and who is in it.
#[derive(Debug)]
pub(super) struct Room {
    pub kind: Kind,
    pub started_at: i64,
    /// In the order they came.
    pub seats: Vec<Seat>,
}

#[derive(Debug)]
pub(super) enum Kind {
    /// The call of a voice channel. It is over when the last one leaves.
    Channel(SpaceId),
    /// A call in a direct conversation. It begins before anybody sits in it.
    Direct(Call),
}

/// What there is to know about a direct call.
#[derive(Debug)]
pub(super) struct Call {
    pub caller: UserId,
    /// The device that rings.
    pub caller_session: u64,
    pub is_group: bool,
    pub declined: HashSet<UserId>,
    /// Since when it is answered.
    pub answered_at: Option<i64>,
    /// When it ends unless the other one comes back.
    pub waiting_until: Option<i64>,
    /// The message that tells of it. Also tells two calls in one conversation apart.
    pub record: MessageId,
}

/// Somebody's place in a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Seat {
    pub user_id: UserId,
    /// The device they talk with.
    pub session: u64,
    /// Changes with every device and every move, see [`Peer`].
    pub peer: Peer,
    /// What they switched on and off.
    pub status: VoiceStatus,
    /// What others were told is imposed on them.
    pub imposed: VoiceRestriction,
    /// What the media server was told they may do.
    pub allowed: Allowed,
    /// Whether a bot took it besides its main one.
    pub is_extra: bool,
}

impl Seat {
    /// What others see: what is imposed on somebody counts more than what they chose.
    pub fn shown_status(&self) -> VoiceStatus {
        VoiceStatus {
            is_muted: self.status.is_muted
                || self.imposed.space_muted
                || self.imposed.permission_muted,
            is_deafened: self.status.is_deafened || self.imposed.space_deafened,
            ..self.status.clone()
        }
    }
}

impl Room {
    pub fn seat(&self, user_id: UserId) -> Option<&Seat> {
        self.seats.iter().find(|seat| seat.user_id == user_id)
    }

    pub fn seat_mut(&mut self, user_id: UserId) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|seat| seat.user_id == user_id)
    }

    pub fn space_id(&self) -> Option<SpaceId> {
        match self.kind {
            Kind::Channel(space_id) => Some(space_id),
            Kind::Direct(_) => None,
        }
    }

    pub fn call(&self) -> Option<&Call> {
        match &self.kind {
            Kind::Channel(_) => None,
            Kind::Direct(call) => Some(call),
        }
    }

    pub fn call_mut(&mut self) -> Option<&mut Call> {
        match &mut self.kind {
            Kind::Channel(_) => None,
            Kind::Direct(call) => Some(call),
        }
    }

    pub fn elapsed_seconds(&self, now: i64) -> i64 {
        (now - self.started_at).max(0) / 1000
    }

    pub fn user_ids(&self) -> Vec<UserId> {
        self.seats.iter().map(|seat| seat.user_id).collect()
    }
}

impl Rooms {
    pub fn get(&self, id: ConversationId) -> Option<&Room> {
        self.by_id.get(&id)
    }

    pub fn get_mut(&mut self, id: ConversationId) -> Option<&mut Room> {
        self.by_id.get_mut(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (ConversationId, &Room)> {
        self.by_id.iter().map(|(id, room)| (*id, room))
    }

    /// Where somebody talks.
    pub fn main_room(&self, user_id: UserId) -> Option<(ConversationId, &Room)> {
        let id = *self.main.get(&user_id)?;
        Some((id, self.by_id.get(&id)?))
    }

    /// Everywhere somebody sits.
    pub fn rooms_of(&self, user_id: UserId) -> Vec<ConversationId> {
        self.iter()
            .filter(|(_, room)| room.seat(user_id).is_some())
            .map(|(id, _)| id)
            .collect()
    }

    pub fn rooms_in(&self, space_id: SpaceId) -> Vec<ConversationId> {
        self.iter()
            .filter(|(_, room)| room.space_id() == Some(space_id))
            .map(|(id, _)| id)
            .collect()
    }

    /// Begins a call nobody sits in yet.
    pub fn open(&mut self, id: ConversationId, kind: Kind, now: i64) -> &mut Room {
        self.by_id.entry(id).or_insert_with(|| Room {
            kind,
            started_at: now,
            seats: Vec::new(),
        })
    }

    /// Gives somebody a seat in a call that exists. Whoever takes a main one must have
    /// left theirs.
    pub fn sit(
        &mut self,
        id: ConversationId,
        user_id: UserId,
        session: u64,
        is_extra: bool,
    ) -> Option<&mut Seat> {
        let room = self.by_id.get_mut(&id)?;
        self.last_peer += 1;
        if !is_extra {
            self.main.insert(user_id, id);
        }

        room.seats.retain(|seat| seat.user_id != user_id);
        room.seats.push(Seat {
            user_id,
            session,
            peer: self.last_peer,
            status: VoiceStatus::default(),
            imposed: VoiceRestriction::default(),
            allowed: Allowed::ALL,
            is_extra,
        });
        room.seats.last_mut()
    }

    /// Lets somebody go on from another device, which is a new place for the media.
    pub fn hand_over(&mut self, id: ConversationId, user_id: UserId, session: u64) -> Option<Seat> {
        let seat = self.by_id.get_mut(&id)?.seat_mut(user_id)?;
        let old = seat.clone();
        self.last_peer += 1;
        seat.session = session;
        seat.peer = self.last_peer;
        Some(old)
    }

    /// Takes somebody's seat away. A channel's call ends with its last one; a direct
    /// one is for its rules to end.
    pub fn stand_up(&mut self, id: ConversationId, user_id: UserId) -> Option<Seat> {
        let room = self.by_id.get_mut(&id)?;
        let index = room.seats.iter().position(|seat| seat.user_id == user_id)?;
        let seat = room.seats.remove(index);

        if room.seats.is_empty() && room.space_id().is_some() {
            self.by_id.remove(&id);
        }
        if !seat.is_extra {
            self.main.remove(&user_id);
        }
        Some(seat)
    }

    /// Ends a call with everybody in it.
    pub fn close(&mut self, id: ConversationId) -> Option<Room> {
        let room = self.by_id.remove(&id)?;
        for seat in room.seats.iter().filter(|seat| !seat.is_extra) {
            self.main.remove(&seat.user_id);
        }
        Some(room)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: ConversationId = ConversationId::new(1);
    const THERE: ConversationId = ConversationId::new(2);
    const SPACE: SpaceId = SpaceId::new(3);
    const ALICE: UserId = UserId::new(4);
    const BOB: UserId = UserId::new(5);

    fn rooms() -> Rooms {
        let mut rooms = Rooms::default();
        rooms.open(HERE, Kind::Channel(SPACE), 1000);
        rooms.open(THERE, Kind::Channel(SPACE), 1000);
        rooms
    }

    #[test]
    fn the_call_of_a_channel_ends_with_the_last_one_in_it() {
        let mut rooms = rooms();
        rooms.sit(HERE, ALICE, 1, false);
        rooms.sit(HERE, BOB, 2, false);

        rooms.stand_up(HERE, ALICE);
        assert!(rooms.get(HERE).is_some());

        rooms.stand_up(HERE, BOB);
        assert!(rooms.get(HERE).is_none());
        assert!(rooms.main_room(BOB).is_none());
    }

    #[test]
    fn a_seat_besides_the_main_one_does_not_change_where_somebody_talks() {
        let mut rooms = rooms();
        rooms.sit(HERE, ALICE, 1, false);
        rooms.sit(THERE, ALICE, 1, true);

        assert_eq!(rooms.main_room(ALICE).map(|(id, _)| id), Some(HERE));

        rooms.stand_up(THERE, ALICE);
        assert_eq!(rooms.main_room(ALICE).map(|(id, _)| id), Some(HERE));
    }

    #[test]
    fn going_on_from_another_device_is_a_new_place_for_the_media_with_the_same_status() {
        let mut rooms = rooms();
        let seat = rooms.sit(HERE, ALICE, 1, false).unwrap();
        seat.status.is_muted = true;
        let old_peer = seat.peer;

        let old = rooms.hand_over(HERE, ALICE, 2).unwrap();
        let new = rooms.get(HERE).unwrap().seat(ALICE).unwrap();

        assert_eq!((old.session, old.peer), (1, old_peer));
        assert_eq!(new.session, 2);
        assert_ne!(new.peer, old_peer);
        assert!(new.status.is_muted);
    }

    #[test]
    fn others_see_somebody_muted_who_was_muted_by_a_moderator() {
        let mut rooms = rooms();
        let seat = rooms.sit(HERE, ALICE, 1, false).unwrap();
        seat.imposed.space_muted = true;

        assert!(seat.shown_status().is_muted);
        assert!(!seat.status.is_muted);
    }
}
