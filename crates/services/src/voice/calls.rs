//! Calls in direct conversations: they ring, are answered or not, and leave a message
//! that tells of them.

use std::{collections::HashSet, sync::Weak, time::Duration};

use tokio::{sync::mpsc, time::sleep};
use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{
    CallStatus, ErrorCode, MessageKind, ServerEvent, SystemEvent, VoiceAction, media::ToMedia,
};
use veyvox_store::Write;

use super::rooms::{Call, Kind, Room, Rooms};
use crate::{
    App, Failure, Parts, Result, clock,
    dms::system,
    facts::Dm,
    hub::{Audience, Session},
    messages::view::{MessageRow, MessageViews},
};

/// How long a call rings.
const RING_TIME: Duration = Duration::from_mins(1);
/// How long somebody waits alone in a call of two.
const WAITING_TIME: Duration = Duration::from_mins(5);
/// Records that wait to be stored. Each call has three.
const RECORD_QUEUE: usize = 1024;

/// Why a call ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// Nobody is left, or nobody answered.
    Over,
    Rejected,
    Cancelled,
}

/// The message about a call, as it is after a change.
#[derive(Debug)]
pub(crate) struct Record {
    dm_id: ConversationId,
    id: MessageId,
    caller: UserId,
    status: CallStatus,
    started_at: i64,
    content: SystemEvent,
}

pub(super) fn queue() -> (mpsc::Sender<Record>, mpsc::Receiver<Record>) {
    mpsc::channel(RECORD_QUEUE)
}

/// Stores what happens to calls, one after another, as long as the app exists.
pub(crate) async fn keep_records(parts: Weak<Parts>, mut records: mpsc::Receiver<Record>) {
    while let Some(record) = records.recv().await {
        let Some(app) = parts.upgrade().map(App::from) else {
            return;
        };
        if let Err(failure) = app.store_record(record).await {
            tracing::error!(%failure, "a call cannot be recorded");
        }
    }
}

/// Marks the calls that were going on when the server stopped.
pub(crate) fn mark_interrupted(write: &Write<'_>) -> Result<()> {
    write.execute(
        "UPDATE messages SET content = json_set(content, '$.status', 'interrupted', '$.endedAt', NULL) \
         WHERE id IN (SELECT message_id FROM open_calls)",
        [],
    )?;
    write.execute("DELETE FROM open_calls", [])?;
    Ok(())
}

impl App {
    /// Calls a direct conversation, or joins the call that is going on there.
    ///
    /// # Errors
    ///
    /// Refuses with `not_dm_member`, or `dm_call_in_progress` if they are in it.
    pub fn start_call(&self, session: &Session, id: ConversationId) -> Result<()> {
        let user_id = session.user_id;
        let dm = self.dm_to_call(user_id, id)?;
        let mut rooms = self.voice.rooms.lock();

        if let Some(room) = rooms.get(id) {
            if room.seat(user_id).is_some() || is_ringing_for(room, user_id) {
                return Err(ErrorCode::DmCallInProgress.into());
            }
            self.join_call(&mut rooms, session, id);
            return Ok(());
        }

        self.leave_for(&mut rooms, session);
        self.stop_ringing_of(&mut rooms, user_id, None);
        let record = self.ids.next(MessageId::new);
        let call = Call {
            caller: user_id,
            caller_session: session.id,
            is_group: dm.is_group(),
            declined: HashSet::new(),
            answered_at: None,
            waiting_until: None,
            record,
        };
        let room = rooms.open(id, Kind::Direct(call), clock::now());
        self.record(id, room, CallStatus::Ringing);

        self.after(RING_TIME, move |app| {
            let mut rooms = app.voice.rooms.lock();
            let still_rings = call_in(&rooms, id)
                .is_some_and(|call| call.record == record && call.answered_at.is_none());
            if still_rings {
                app.close_call(&mut rooms, id, Ending::Over);
            }
        });
        Ok(())
    }

    /// Answers a call, or joins it later. Whoever is in it already goes on from this
    /// device.
    ///
    /// # Errors
    ///
    /// Refuses with `not_dm_member`, `dm_call_not_found`, or `dm_call_in_progress` for
    /// the caller while it rings.
    pub fn accept_call(&self, session: &Session, id: ConversationId) -> Result<()> {
        self.dm_to_call(session.user_id, id)?;
        let mut rooms = self.voice.rooms.lock();
        let room = rooms.get(id).ok_or(ErrorCode::DmCallNotFound)?;

        if is_ringing_for(room, session.user_id) {
            return Err(ErrorCode::DmCallInProgress.into());
        }
        self.join_call(&mut rooms, session, id);
        Ok(())
    }

    /// Does not answer. A group goes on ringing for the others.
    pub fn reject_call(&self, user_id: UserId, id: ConversationId) {
        let Ok(dm) = self.dm_to_call(user_id, id) else {
            return;
        };
        let mut rooms = self.voice.rooms.lock();
        let Some(room) = rooms.get_mut(id) else {
            return;
        };
        let is_in_it = room.seat(user_id).is_some();
        let Some(call) = room.call_mut() else { return };
        if is_in_it || call.caller == user_id {
            return;
        }

        call.declined.insert(user_id);
        let is_answered = call.answered_at.is_some();
        let nobody_left = dm
            .member_ids()
            .all(|member| member == call.caller || call.declined.contains(&member));
        if !is_answered && nobody_left {
            self.close_call(&mut rooms, id, Ending::Rejected);
        } else {
            // Their other devices stop ringing.
            self.hub
                .tell(user_id, &ServerEvent::DmCallRejected { dm_channel_id: id });
        }
    }

    /// Leaves a call, or gives up calling.
    pub fn end_call(&self, user_id: UserId, id: ConversationId) {
        let mut rooms = self.voice.rooms.lock();
        let Some(room) = rooms.get(id).filter(|room| room.call().is_some()) else {
            return;
        };

        if is_ringing_for(room, user_id) {
            self.close_call(&mut rooms, id, Ending::Cancelled);
        } else if room.seat(user_id).is_some() {
            self.vacate(&mut rooms, id, user_id);
        } else {
            drop(rooms);
            self.reject_call(user_id, id);
        }
    }

    /// Somebody is not in the conversation any more, so they are not in its call.
    pub fn leave_call_of(&self, id: ConversationId, user_id: UserId) {
        let mut rooms = self.voice.rooms.lock();
        if rooms
            .get(id)
            .is_some_and(|room| is_ringing_for(room, user_id))
        {
            self.close_call(&mut rooms, id, Ending::Cancelled);
        } else {
            self.throw_out(&mut rooms, id, user_id);
        }
    }

    /// Rings for somebody who came into a conversation during a call.
    pub(crate) fn show_call_to(&self, id: ConversationId, user_id: UserId) {
        let rooms = self.voice.rooms.lock();
        if let Some(call) = call_in(&rooms, id) {
            self.hub
                .publish(&Audience::User(user_id), &self.incoming(id, call.caller));
        }
    }

    /// Ends the calls somebody makes that nobody answered, all or those of one device.
    pub(super) fn stop_ringing_of(&self, rooms: &mut Rooms, user_id: UserId, session: Option<u64>) {
        let ringing: Vec<_> = rooms
            .iter()
            .filter(|(_, room)| is_ringing_for(room, user_id))
            .filter(|(_, room)| {
                session.is_none_or(|session| {
                    room.call()
                        .is_some_and(|call| call.caller_session == session)
                })
            })
            .map(|(id, _)| id)
            .collect();

        for id in ringing {
            self.close_call(rooms, id, Ending::Cancelled);
        }
    }

    /// A call that nobody is in ends. In a call of two, the one who stays waits a
    /// while for the other.
    pub(super) fn after_somebody_left(&self, rooms: &mut Rooms, id: ConversationId) {
        let is_empty = rooms.get(id).is_some_and(|room| room.seats.is_empty());
        let is_answered = call_in(rooms, id).is_some_and(|call| call.answered_at.is_some());

        if is_empty && is_answered {
            self.close_call(rooms, id, Ending::Over);
        } else {
            self.update_waiting(rooms, id);
        }
    }

    fn dm_to_call(&self, user_id: UserId, id: ConversationId) -> Result<std::sync::Arc<Dm>> {
        self.facts
            .dm(id)
            .filter(|dm| dm.is_member(user_id) && !dm.is_deleted)
            .ok_or_else(|| ErrorCode::NotDmMember.into())
    }

    fn join_call(&self, rooms: &mut Rooms, session: &Session, id: ConversationId) {
        let user_id = session.user_id;
        self.answer(rooms, id);

        if rooms.get(id).and_then(|room| room.seat(user_id)).is_some() {
            self.take_over(rooms, id, session);
        } else {
            self.leave_for(rooms, session);
            self.stop_ringing_of(rooms, user_id, None);
            if let Some(call) = rooms.get_mut(id).and_then(Room::call_mut) {
                call.declined.remove(&user_id);
            }
            self.hub.publish(
                &Audience::Dm(id),
                &ServerEvent::DmCallAccepted {
                    dm_channel_id: id,
                    answered_by_user_id: user_id,
                },
            );
            self.take_seat(rooms, id, user_id, session.id, false);
        }
        self.update_waiting(rooms, id);
    }

    /// The first one who joins a call that rings brings the caller in.
    fn answer(&self, rooms: &mut Rooms, id: ConversationId) {
        let Some(call) = rooms
            .get_mut(id)
            .and_then(Room::call_mut)
            .filter(|call| call.answered_at.is_none())
        else {
            return;
        };

        call.answered_at = Some(clock::now());
        let (caller, session) = (call.caller, call.caller_session);
        if let Some(room) = rooms.get(id) {
            self.record(id, room, CallStatus::Active);
        }
        self.take_seat(rooms, id, caller, session, false);
    }

    fn update_waiting(&self, rooms: &mut Rooms, id: ConversationId) {
        let Some(room) = rooms.get_mut(id) else {
            return;
        };
        let count = room.seats.len();
        let Some(call) = room
            .call_mut()
            .filter(|call| !call.is_group && call.answered_at.is_some())
        else {
            return;
        };

        let ends_at = match (count, call.waiting_until) {
            (1, None) => {
                let wait = i64::try_from(WAITING_TIME.as_millis()).unwrap_or(i64::MAX);
                Some(clock::now().saturating_add(wait))
            }
            (2.., Some(_)) => None,
            _ => return,
        };
        call.waiting_until = ends_at;
        let record = call.record;
        self.hub.publish(
            &Audience::Dm(id),
            &ServerEvent::DmCallWaiting {
                dm_channel_id: id,
                ends_at,
            },
        );

        if ends_at.is_some() {
            self.after(WAITING_TIME, move |app| {
                let mut rooms = app.voice.rooms.lock();
                let still_waits = call_in(&rooms, id)
                    .is_some_and(|call| call.record == record && call.waiting_until == ends_at);
                if still_waits {
                    app.close_call(&mut rooms, id, Ending::Over);
                }
            });
        }
    }

    fn close_call(&self, rooms: &mut Rooms, id: ConversationId, ending: Ending) {
        let Some(room) = rooms.close(id) else { return };
        let Some(call) = room.call() else { return };

        let is_answered = call.answered_at.is_some();
        let progress = match ending {
            Ending::Rejected => CallStatus::Rejected,
            Ending::Cancelled => CallStatus::Cancelled,
            Ending::Over if is_answered => CallStatus::Ended,
            Ending::Over => CallStatus::Missed,
        };
        self.record(id, &room, progress);
        if !is_answered && ending != Ending::Rejected {
            self.push_missed_call(id, call.caller, &call.declined);
        }

        let audience = Audience::Dm(id);
        for seat in &room.seats {
            self.tell_media(ToMedia::Leave { peer: seat.peer });
            self.hub.publish(
                &audience,
                &ServerEvent::VoiceStateUpdate {
                    channel_id: id,
                    user_id: seat.user_id,
                    action: VoiceAction::Leave,
                    channel_elapsed_seconds: None,
                },
            );
        }
        let event = if ending == Ending::Rejected {
            ServerEvent::DmCallRejected { dm_channel_id: id }
        } else {
            ServerEvent::DmCallEnded { dm_channel_id: id }
        };
        self.hub.publish(&audience, &event);
    }

    fn after(&self, time: Duration, action: impl FnOnce(&Self) + Send + 'static) {
        let app = self.clone();
        self.runtime.spawn(async move {
            sleep(time).await;
            action(&app);
        });
    }

    fn record(&self, dm_id: ConversationId, room: &Room, status: CallStatus) {
        let Some(call) = room.call() else { return };
        let is_over = !matches!(status, CallStatus::Ringing | CallStatus::Active);
        let record = Record {
            dm_id,
            id: call.record,
            caller: call.caller,
            status,
            started_at: room.started_at,
            content: SystemEvent::CallHistory {
                started_at: room.started_at,
                connected_at: call.answered_at,
                ended_at: is_over.then(clock::now),
                status,
            },
        };

        if self.voice.records.try_send(record).is_err() {
            tracing::error!("too many calls at once to record them all");
        }
    }

    async fn store_record(&self, record: Record) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let Record { dm_id, id, caller, status, started_at, content } = record;
                let content = system::content(&content)?;

                if status == CallStatus::Ringing {
                    let Some(dm) = Dm::load(write, dm_id)? else {
                        return Ok(());
                    };
                    app.reopen(write, &dm)?;
                    write.execute(
                        "INSERT INTO messages (id, conversation_id, user_id, type, content, created_at) \
                         VALUES (?1, ?2, ?3, 'system', ?4, ?5)",
                        (id, dm_id, caller, &content, started_at),
                    )?;
                    write.execute("INSERT INTO open_calls (message_id) VALUES (?1)", [id])?;
                } else {
                    write.execute("UPDATE messages SET content = ?2 WHERE id = ?1", (id, &content))?;
                }
                if !matches!(status, CallStatus::Ringing | CallStatus::Active) {
                    write.execute("DELETE FROM open_calls WHERE message_id = ?1", [id])?;
                }

                let message = MessageViews::new(write, &app.presence, true).one(MessageRow {
                    id,
                    conversation_id: dm_id,
                    user_id: Some(caller),
                    reply_to_id: None,
                    kind: MessageKind::System,
                    content: Some(content),
                    edited_at: None,
                    created_at: started_at,
                })?;
                let event = if status == CallStatus::Ringing {
                    ServerEvent::DmMessageCreated { message }
                } else {
                    ServerEvent::DmMessageUpdated { message }
                };
                app.announce(write, Audience::Dm(dm_id), event);
                if status == CallStatus::Ringing {
                    let app = app.clone();
                    write.after_commit(move || app.ring(dm_id, id, caller));
                }
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Tells the others that somebody calls, unless it is over already. Comes after
    /// the conversation is on everybody's list, so that it can show the call.
    fn ring(&self, id: ConversationId, record: MessageId, caller: UserId) {
        let rooms = self.voice.rooms.lock();
        let still_rings = call_in(&rooms, id)
            .is_some_and(|call| call.record == record && call.answered_at.is_none());
        if !still_rings {
            return;
        }

        self.hub
            .publish_except(&Audience::Dm(id), Some(caller), &self.incoming(id, caller));
        self.push_incoming_call(id, caller);
    }

    fn incoming(&self, id: ConversationId, caller: UserId) -> ServerEvent {
        ServerEvent::DmCallIncoming {
            dm_channel_id: id,
            caller_id: caller,
            caller_name: self
                .facts
                .account(caller)
                .map_or_default(|account| account.username.clone()),
        }
    }
}

fn call_in(rooms: &Rooms, id: ConversationId) -> Option<&Call> {
    rooms.get(id)?.call()
}

/// Whether somebody calls there and nobody answered yet.
fn is_ringing_for(room: &Room, caller: UserId) -> bool {
    room.call()
        .is_some_and(|call| call.caller == caller && call.answered_at.is_none())
}
