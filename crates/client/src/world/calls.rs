//! Who is in which call, as everybody who sees it is told.

use std::collections::{HashMap, HashSet};

use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_protocol::{ActiveCall, VoiceRestriction, VoiceSnapshot, VoiceStatus};

/// The calls one can see.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calls {
    rooms: HashMap<ConversationId, Room>,
    statuses: HashMap<UserId, VoiceStatus>,
    muted: HashSet<Restricted>,
    deafened: HashSet<Restricted>,
    may_not_speak: HashSet<Restricted>,
    /// Direct calls in which somebody is alone, and until when.
    waiting: HashMap<ConversationId, i64>,
    ringing: Option<Ring>,
    /// The time of the last change.
    pub(super) now_ms: i64,
}

/// The people in a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Room {
    /// In the order in which they came.
    pub people: Vec<UserId>,
    /// When the call began, by the clock of this device.
    pub since_ms: i64,
}

/// Somebody who calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ring {
    /// Where.
    pub conversation_id: ConversationId,
    /// Who.
    pub caller_id: UserId,
}

/// Whom a restriction is about. A bot can be in several calls of a space, and then it is
/// about one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Restricted {
    pub(super) space_id: SpaceId,
    pub(super) user_id: UserId,
    pub(super) seat: Option<ConversationId>,
}

/// The kinds of restriction.
#[derive(Debug, Clone, Copy)]
pub(super) enum Restriction {
    Muted,
    Deafened,
    MayNotSpeak,
}

impl Calls {
    pub(super) fn new(
        voice: VoiceSnapshot,
        active: &[ActiveCall],
        own: UserId,
        now_ms: i64,
    ) -> Self {
        let mut calls = Self {
            now_ms,
            ..Self::default()
        };
        calls.show(voice);
        for call in active {
            if let Some(until) = call.waiting_until {
                calls.waiting.insert(call.dm_channel_id, until);
            }
            if call.state == veyvox_protocol::CallState::Ringing && call.caller_id != own {
                calls.ringing = Some(Ring {
                    conversation_id: call.dm_channel_id,
                    caller_id: call.caller_id,
                });
            }
        }
        calls
    }

    /// Who is in a call, `None` if nobody is.
    #[must_use]
    pub fn room(&self, id: ConversationId) -> Option<&Room> {
        self.rooms.get(&id)
    }

    /// The calls somebody is in. Only bots can be in several.
    pub fn seat_of(&self, user_id: UserId) -> impl Iterator<Item = ConversationId> {
        self.rooms
            .iter()
            .filter(move |(_, room)| room.people.contains(&user_id))
            .map(|(id, _)| *id)
    }

    /// What somebody in a call has switched on.
    #[must_use]
    pub fn status(&self, user_id: UserId) -> Option<&VoiceStatus> {
        self.statuses.get(&user_id)
    }

    /// What others impose on somebody in a call of a space.
    #[must_use]
    pub fn restriction(
        &self,
        space_id: SpaceId,
        user_id: UserId,
        id: ConversationId,
    ) -> VoiceRestriction {
        let holds = |set: &HashSet<Restricted>| {
            [None, Some(id)].into_iter().any(|seat| {
                set.contains(&Restricted {
                    space_id,
                    user_id,
                    seat,
                })
            })
        };
        VoiceRestriction {
            space_muted: holds(&self.muted),
            space_deafened: holds(&self.deafened),
            permission_muted: holds(&self.may_not_speak),
        }
    }

    /// Until when a direct call goes on in which somebody is alone.
    #[must_use]
    pub fn waits_until(&self, id: ConversationId) -> Option<i64> {
        self.waiting.get(&id).copied()
    }

    /// Who is calling.
    #[must_use]
    pub const fn ringing(&self) -> Option<&Ring> {
        self.ringing.as_ref()
    }

    /// Everything about some channels at once. What is known of others stays.
    pub(super) fn show(&mut self, voice: VoiceSnapshot) {
        for (id, people) in voice.voice_states {
            let elapsed_seconds = voice
                .voice_channel_elapsed_seconds
                .get(&id)
                .copied()
                .unwrap_or_default();
            if people.is_empty() {
                self.rooms.remove(&id);
            } else {
                self.rooms.insert(
                    id,
                    Room {
                        people,
                        since_ms: self.now_ms - elapsed_seconds * 1000,
                    },
                );
            }
        }
        self.statuses.extend(voice.voice_user_states);
        for (key, restriction) in &voice.space_voice_states {
            let Some(whom) = restricted(key) else {
                continue;
            };
            self.restrict(Restriction::Muted, whom, restriction.space_muted);
            self.restrict(Restriction::Deafened, whom, restriction.space_deafened);
            self.restrict(Restriction::MayNotSpeak, whom, restriction.permission_muted);
        }
    }

    /// Forgets what is imposed on people in a space, because all of it follows.
    pub(super) fn lift_restrictions(&mut self, space_id: SpaceId) {
        for set in [&mut self.muted, &mut self.deafened, &mut self.may_not_speak] {
            set.retain(|whom| whom.space_id != space_id);
        }
    }

    pub(super) fn restrict(&mut self, kind: Restriction, whom: Restricted, applies: bool) {
        let set = match kind {
            Restriction::Muted => &mut self.muted,
            Restriction::Deafened => &mut self.deafened,
            Restriction::MayNotSpeak => &mut self.may_not_speak,
        };
        if applies {
            set.insert(whom);
        } else {
            set.remove(&whom);
        }
    }

    pub(super) fn join(&mut self, id: ConversationId, user_id: UserId, elapsed: Option<i64>) {
        let room = self.rooms.entry(id).or_insert_with(|| Room {
            people: Vec::new(),
            since_ms: self.now_ms,
        });
        if !room.people.contains(&user_id) {
            room.people.push(user_id);
        }
        if let Some(seconds) = elapsed {
            room.since_ms = self.now_ms - seconds * 1000;
        }
    }

    pub(super) fn leave(&mut self, id: ConversationId, user_id: UserId, space: Option<SpaceId>) {
        let Some(room) = self.rooms.get_mut(&id) else {
            return;
        };
        if !room.people.contains(&user_id) {
            return;
        }
        room.people.retain(|person| *person != user_id);
        if room.people.is_empty() {
            self.rooms.remove(&id);
        }
        self.statuses.remove(&user_id);
        if let Some(space_id) = space {
            let whom = Restricted {
                space_id,
                user_id,
                seat: None,
            };
            self.restrict(Restriction::MayNotSpeak, whom, false);
        }
    }

    /// Somebody goes from one channel to another without leaving in between.
    pub(super) fn r#move(
        &mut self,
        from: ConversationId,
        to: ConversationId,
        whom: Restricted,
        elapsed_seconds: i64,
        may_not_speak: bool,
    ) {
        let status = self.statuses.remove(&whom.user_id);
        self.leave(from, whom.user_id, None);
        self.join(to, whom.user_id, Some(elapsed_seconds));
        self.restrict(Restriction::MayNotSpeak, whom, may_not_speak);
        if let Some(status) = status {
            // Pictures and games belong to the channel they were moved out of.
            self.statuses.insert(
                whom.user_id,
                VoiceStatus {
                    is_muted: status.is_muted || may_not_speak,
                    is_deafened: status.is_deafened,
                    ..VoiceStatus::default()
                },
            );
        }
    }

    pub(super) fn set_status(&mut self, user_id: UserId, status: VoiceStatus) {
        self.statuses.insert(user_id, status);
    }

    pub(super) fn wait(&mut self, id: ConversationId, until: Option<i64>) {
        match until {
            Some(until) => self.waiting.insert(id, until),
            None => self.waiting.remove(&id),
        };
    }

    pub(super) fn ring(&mut self, ring: Ring) {
        self.ringing = Some(ring);
    }

    pub(super) fn stop_ringing(&mut self, id: ConversationId) {
        self.ringing.take_if(|ring| ring.conversation_id == id);
    }

    /// Nobody is in this call any more, or nobody here sees it.
    pub(super) fn forget(&mut self, id: ConversationId) {
        let people = self.rooms.remove(&id).map(|room| room.people);
        for user_id in people.into_iter().flatten() {
            let is_elsewhere = self
                .rooms
                .values()
                .any(|room| room.people.contains(&user_id));
            if !is_elsewhere {
                self.statuses.remove(&user_id);
            }
        }
        self.waiting.remove(&id);
        self.stop_ringing(id);
    }
}

/// Reads `space:user`, or `space:user:channel` for one of the calls of a bot.
fn restricted(key: &str) -> Option<Restricted> {
    let mut parts = key.split(':');
    Some(Restricted {
        space_id: parts.next()?.parse().ok()?,
        user_id: parts.next()?.parse().ok()?,
        seat: parts.next().map(str::parse).transpose().ok()?,
    })
}
