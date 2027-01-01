//! The seat in a call: asking for it, losing it, and coming back.

use std::time::Duration;

use veyvox_domain::ids::ConversationId;
use veyvox_protocol::{ActiveCall, ClientEvent, ServerEvent, VoiceEnd, media::MediaEvent};

use super::{
    Action, Call, Connection, Early, Notice, Quality, RETURN_WINDOW, Room, SEAT_KEPT, Session,
    TICK, Timer, Trouble,
};
use crate::{
    engine::Counters,
    media::{Media, MediaState},
    shares::{RemoteShares, ShareWatchers},
    watch::WatchList,
};

/// Media events that are kept for a call that did not begin yet.
const EARLY_EVENTS: usize = 200;

/// One second says little: a single lost packet would make it a bad one.
const RATE_EVERY: Duration = Duration::from_secs(5);
/// What somebody would say of a call over a connection like this: milliseconds there and
/// back, and lost packets in percent.
const EXCELLENT: (u32, f64) = (120, 1.0);
const GOOD: (u32, f64) = (250, 4.0);

/// How a call begins.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Join {
    /// The server gave the seat already.
    pub(super) is_seated: bool,
    /// The person was in this call before. When it does not work, it stays selected.
    pub(super) is_return: bool,
    pub(super) starts_camera: bool,
}

impl Session {
    /// Goes into the call of a voice channel, out of any other.
    pub fn join(&mut self, id: ConversationId, now: Duration) {
        self.go_to(id, false, now);
    }

    /// Goes back into the call that was lost.
    pub fn retry(&mut self, now: Duration) {
        if self.call.is_some() {
            return;
        }
        if let Some(room) = self.room {
            let join = Join {
                is_return: true,
                ..Join::default()
            };
            self.begin(room, join, now);
        }
    }

    /// Leaves the call, or stops calling.
    pub fn leave(&mut self, now: Duration) {
        self.stop_calling();
        let Some(room) = self.room else {
            return;
        };
        if room.is_direct {
            self.end_direct(room.id);
        } else if self.is_online {
            self.say(ClientEvent::VoiceLeave {});
        }
        self.end(now);
        self.forget_room();
    }

    /// Something the server said. Everything it says can be told here.
    pub fn told(&mut self, event: &ServerEvent, now: Duration) {
        match event {
            ServerEvent::VoiceMedia { channel_id, event } => {
                self.told_of_media(*channel_id, event.clone(), now);
            }
            _ => self.told_of_direct(event, now),
        }
        self.settle(now);
    }

    /// The account of this client was moved to another channel.
    pub fn moved(&mut self, from: ConversationId, to: ConversationId, now: Duration) {
        if self.room.is_some_and(|room| room.id == from) {
            self.go_to(to, true, now);
        }
    }

    /// The server gave no seat, or took it away.
    pub fn seat_lost(&mut self, id: ConversationId, why: Option<VoiceEnd>, now: Duration) {
        let is_displaced = why == Some(VoiceEnd::Displaced);
        let Some(call) = self.call.as_ref().filter(|call| call.room.id == id) else {
            // A channel that was kept for another try.
            if self.room.is_some_and(|room| room.id == id) {
                self.forget_room();
            }
            return;
        };
        if !call.has_joined && !is_displaced {
            self.end(now);
            self.forget_room();
            self.trouble = Some(Trouble::NotJoined);
            return;
        }
        self.end(now);
        self.forget_room();
        if is_displaced {
            self.notice(Notice::JoinedElsewhere);
        }
    }

    /// A new session on the socket: the server knows nothing of what the old one did. Tell
    /// what is around first. Where the socket only came back this is not called.
    pub fn renewed(&mut self, calls: &[ActiveCall], has_seat: bool, now: Duration) {
        self.is_online = true;
        self.said = None;
        self.direct_calls_are(calls, now);
        let Some(call) = &mut self.call else {
            return;
        };
        let id = call.room.id;
        call.media.set_online(true, now);
        let away = now.saturating_sub(self.last_online);
        self.last_online = now;
        if self.around.is_elsewhere || (has_seat && away > SEAT_KEPT) {
            // Our own seat is gone by now, so another device sits there. It keeps the call.
            self.seat_lost(id, Some(VoiceEnd::Displaced), now);
        } else if away > RETURN_WINDOW {
            self.give_up(now);
        } else {
            self.take_seat();
        }
        self.settle(now);
    }

    fn go_to(&mut self, id: ConversationId, is_seated: bool, now: Duration) {
        let room = Room {
            id,
            is_direct: false,
        };
        let is_selected = self.room == Some(room);
        if is_selected && self.call.is_some() {
            return;
        }
        // The server ends another call of this account by itself.
        self.ringing = None;
        let join = Join {
            is_seated,
            is_return: is_selected,
            starts_camera: false,
        };
        self.begin(room, join, now);
    }

    pub(super) fn begin(&mut self, room: Room, join: Join, now: Duration) {
        let from = self.room.filter(|room| !room.is_direct).map(|room| room.id);
        let to = (!room.is_direct).then_some(room.id);
        self.close(now);
        if from != to {
            self.actions.push_back(Action::Moved { from, to });
        }

        self.room = Some(room);
        self.connection = Connection::Connecting;
        self.trouble = None;
        self.quality = Quality::Unknown;
        self.last_online = now;
        self.last_tick = now;
        self.trusts_socket_at = now;
        let mut media = Media::default();
        media.set_online(self.is_online, now);
        let mut watch = WatchList::default();
        watch.set_receive(self.settings.receive, now);
        self.call = Some(Call {
            room,
            media,
            is_return: join.is_return,
            has_joined: false,
            wants_seat: false,
            unsent: Vec::new(),
            watch,
            shares: RemoteShares::default(),
            watchers: ShareWatchers::default(),
            starts_camera: join.starts_camera,
            counters: None,
            rated: None,
        });
        self.timers
            .set(now + super::CONNECT_TIMEOUT, Timer::Connect);
        self.timers.set(now + TICK, Timer::Tick);
        if join.is_seated {
            self.said = None;
            self.say_status();
        } else {
            self.take_seat();
        }

        self.use_microphone();
        self.own_changed(now);
        self.send_microphone();
        if let Some(early) = self.early.take_if(|early| early.id == room.id) {
            for event in early.events {
                self.told_of_media(room.id, event, now);
            }
        }
        self.settle(now);
    }

    /// Asks for a seat, or for a fresh start of its media.
    pub(super) fn take_seat(&mut self) {
        let Some(call) = &mut self.call else {
            return;
        };
        // All of it was about what ends now.
        call.unsent.clear();
        call.wants_seat = !self.is_online;
        if !self.is_online {
            return;
        }
        let Room { id, is_direct } = call.room;
        self.say(if is_direct {
            ClientEvent::DmCallAccept { dm_channel_id: id }
        } else {
            ClientEvent::VoiceJoin { channel_id: id }
        });
        self.said = None;
        self.say_status();
    }

    fn told_of_media(&mut self, id: ConversationId, event: MediaEvent, now: Duration) {
        if let Some(call) = self.call.as_mut().filter(|call| call.room.id == id) {
            if matches!(event, MediaEvent::Ready { .. }) {
                call.unsent.clear();
            }
            call.media.told(event, now);
            return;
        }
        let is_start = matches!(event, MediaEvent::Ready { .. });
        let early = match &mut self.early {
            Some(early) if early.id == id && !is_start => early,
            early => early.insert(Early {
                id,
                events: Vec::new(),
            }),
        };
        if early.events.len() < EARLY_EVENTS {
            early.events.push(event);
        }
    }

    // --- The end ---

    /// Lets go of everything the call holds.
    fn close(&mut self, now: Duration) {
        let Some(mut call) = self.call.take() else {
            return;
        };
        call.media.close();
        while let Some(action) = call.media.next_action() {
            if let crate::media::MediaAction::Order { link, order } = action {
                self.order(crate::engine::EngineOrder::Link(link, order));
            }
        }
        self.timers.cancel(&Timer::Connect);
        self.timers.cancel(&Timer::Tick);
        self.camera.off();
        self.screen.off();
        self.speaking.clear();
        self.is_speaking = false;
        self.share_volumes.clear();
        self.silenced_shares.clear();
        self.said = None;
        self.last_online = now;
    }

    /// The call is over. The room stays selected.
    pub(super) fn end(&mut self, now: Duration) {
        self.close(now);
        self.connection = Connection::None;
        self.quality = Quality::Unknown;
        self.silenced.clear();
        self.microphone.reset();
        self.set_up();
    }

    pub(super) fn forget_room(&mut self) {
        let from = self.room.take().filter(|room| !room.is_direct);
        if let Some(room) = from {
            self.actions.push_back(Action::Moved {
                from: Some(room.id),
                to: None,
            });
        }
        self.trouble = None;
    }

    /// The call is over here, and stays selected for another try.
    pub(super) fn give_up(&mut self, now: Duration) {
        self.end(now);
        self.trouble = Some(Trouble::Lost);
    }

    pub(super) fn took_too_long(&mut self, now: Duration) {
        let Some(call) = &self.call else {
            return;
        };
        if call.is_return {
            self.give_up(now);
            return;
        }
        // The server may have given a seat whose media never came.
        if self.is_online && !call.room.is_direct {
            self.say(ClientEvent::VoiceLeave {});
        }
        self.end(now);
        self.forget_room();
        self.trouble = Some(Trouble::NotJoined);
    }

    // --- Staying in touch ---

    pub(super) fn note_online(&mut self, now: Duration) {
        if now.saturating_sub(self.last_tick) > SEAT_KEPT {
            // The computer slept. The socket still reads as open until somebody finds out
            // that it is not.
            self.trusts_socket_at = now + SEAT_KEPT;
        }
        self.last_tick = now;
        if now >= self.trusts_socket_at {
            self.last_online = now;
        }
    }

    /// Whether there still is a call to go back to.
    pub(super) fn tick(&mut self, now: Duration) {
        self.timers.set(now + TICK, Timer::Tick);
        if self.is_online {
            self.note_online(now);
            return;
        }
        self.last_tick = now;
        if now.saturating_sub(self.last_online) > RETURN_WINDOW {
            self.give_up(now);
        }
    }

    pub(super) fn measured(&mut self, counters: Counters, now: Duration) {
        let Some(call) = &mut self.call else {
            return;
        };
        call.counters = Some(counters);
        let before = call.rated.map(|(_, before)| before);
        let is_due = call
            .rated
            .is_none_or(|(at, _)| now.saturating_sub(at) >= RATE_EVERY);
        if is_due && call.media.state() == MediaState::Connected {
            call.rated = Some((now, counters));
            self.quality = rate(before.as_ref(), &counters);
        }
        self.measure_share(&counters, now);
    }
}

/// How good a connection is since the last time.
fn rate(before: Option<&Counters>, now: &Counters) -> Quality {
    let Some(round_trip) = now.round_trip_ms else {
        return Quality::Unknown;
    };
    let count = |of: fn(&Counters) -> u64| {
        let before = before.map_or_else(|| of(now), of);
        u32::try_from(of(now).saturating_sub(before)).unwrap_or(u32::MAX)
    };
    let received = f64::from(count(|it| it.received));
    let lost = f64::from(count(|it| it.lost));
    let received_loss = if lost > 0.0 {
        lost / (received + lost) * 100.0
    } else {
        0.0
    };
    let worst_loss = received_loss.max(now.sent_lost_percent.map_or(0.0, f64::from));
    let is_within =
        |(most_ms, most_lost): (u32, f64)| round_trip <= most_ms && worst_loss <= most_lost;
    if is_within(EXCELLENT) {
        Quality::Excellent
    } else if is_within(GOOD) {
        Quality::Good
    } else {
        Quality::Poor
    }
}
