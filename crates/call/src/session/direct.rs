//! Direct calls: they ring before somebody is in them.

use std::time::Duration;

use veyvox_domain::ids::ConversationId;
use veyvox_protocol::{ActiveCall, ClientEvent, ServerEvent};

use super::{Action, Room, Session, seat::Join};

/// A call that rings at the others and that nobody answered yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutgoingRing {
    /// Where.
    pub id: ConversationId,
    /// Whether the camera goes on once somebody answers.
    pub with_camera: bool,
}

impl Session {
    /// The call that rings at the others.
    #[must_use]
    pub const fn ringing(&self) -> Option<OutgoingRing> {
        self.ringing
    }

    /// Whether a direct call can be begun. There is one at a time; `is_rung` says whether
    /// somebody is calling here.
    #[must_use]
    pub fn can_call(&self, id: ConversationId, is_rung: bool) -> bool {
        let is_in_one = self.room.is_some_and(|room| room.is_direct);
        self.is_online
            && self.ringing.is_none()
            && !is_rung
            && !is_in_one
            && !self.ending.contains_key(&id)
    }

    /// Whether a call that rings here can be answered. Not while the last one there ends.
    #[must_use]
    pub fn can_answer(&self, id: ConversationId) -> bool {
        self.is_online && !self.ending.contains_key(&id)
    }

    /// Calls the others of a direct conversation. Ask [`can_call`](Self::can_call) before.
    pub fn call(&mut self, id: ConversationId, with_camera: bool) {
        self.say(ClientEvent::DmCallStart { dm_channel_id: id });
        self.ringing = Some(OutgoingRing { id, with_camera });
        self.microphone.reset();
        self.use_microphone();
        self.set_up();
    }

    /// Goes into a direct call: one that rings here, or one that others are in.
    pub fn answer(&mut self, id: ConversationId, with_camera: bool, now: Duration) {
        if !self.can_answer(id) {
            return;
        }
        self.say(ClientEvent::DmCallAccept { dm_channel_id: id });
        self.actions.push_back(Action::RingEnded(id));
        self.enter_direct(id, with_camera, now);
    }

    /// Does not go into a call that rings here.
    pub fn decline(&mut self, id: ConversationId) {
        if self.is_online {
            self.say(ClientEvent::DmCallReject { dm_channel_id: id });
            self.fence(id);
        }
        self.actions.push_back(Action::RingEnded(id));
    }

    /// Stops calling the others.
    pub fn stop_calling(&mut self) {
        if let Some(ring) = self.ringing.take() {
            self.end_direct(ring.id);
            self.set_up();
        }
    }

    fn enter_direct(&mut self, id: ConversationId, with_camera: bool, now: Duration) {
        let room = Room {
            id,
            is_direct: true,
        };
        let join = Join {
            is_seated: true,
            starts_camera: with_camera,
            ..Join::default()
        };
        self.begin(room, join, now);
    }

    pub(super) fn end_direct(&mut self, id: ConversationId) {
        if self.is_online {
            self.say(ClientEvent::DmCallEnd { dm_channel_id: id });
            self.fence(id);
        }
    }

    /// The server handles an end, and says what follows from it, before the next event.
    /// Another call in this conversation waits for that.
    fn fence(&mut self, id: ConversationId) {
        for pings in self.ending.values_mut() {
            *pings += 1;
        }
        self.ending.insert(id, 1);
        self.say(ClientEvent::Ping { seen: None });
    }

    /// What the server says about direct calls.
    pub(super) fn told_of_direct(&mut self, event: &ServerEvent, now: Duration) {
        match event {
            ServerEvent::Pong => self.ending.retain(|_, pings| {
                *pings = pings.saturating_sub(1);
                *pings > 0
            }),
            ServerEvent::DmCallAccepted { dm_channel_id, .. } => {
                let ring = self.ringing.take_if(|ring| ring.id == *dm_channel_id);
                if let Some(ring) = ring {
                    self.enter_direct(ring.id, ring.with_camera, now);
                }
            }
            ServerEvent::DmCallRejected { dm_channel_id }
            | ServerEvent::DmCallEnded { dm_channel_id } => self.direct_ended(*dm_channel_id, now),
            _ => {}
        }
    }

    fn direct_ended(&mut self, id: ConversationId, now: Duration) {
        if self.ringing.take_if(|ring| ring.id == id).is_some() {
            self.set_up();
        }
        if self
            .room
            .is_some_and(|room| room.is_direct && room.id == id)
        {
            self.end(now);
            self.forget_room();
        }
    }

    /// The direct calls there are when a connection begins anew.
    pub(super) fn direct_calls_are(&mut self, calls: &[ActiveCall], now: Duration) {
        self.ending.clear();
        let goes_on = |id| calls.iter().any(|call| call.dm_channel_id == id);
        let direct = self.room.filter(|room| room.is_direct).map(|room| room.id);
        for id in self.ringing.map(|ring| ring.id).into_iter().chain(direct) {
            if !goes_on(id) {
                self.direct_ended(id, now);
            }
        }
    }
}
