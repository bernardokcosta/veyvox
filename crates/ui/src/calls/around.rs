//! What the server says of calls, as the rules of a call want to know it.

use std::{collections::BTreeSet, time::Duration};

use veyvox_call::session::{Imposed, Room, Session, Surroundings};
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{ActiveCall, ErrorCode, Refused, ServerEvent};

/// What is around a call, as far as others decide it.
pub(super) fn surroundings(world: &World, room: Room) -> Surroundings {
    let me = world.me().id;
    let calls = world.calls();
    let people: BTreeSet<UserId> = calls
        .room(room.id)
        .map_or_default(|room| room.people.iter().copied().collect());
    let not_sharing = people
        .iter()
        .filter(|person| {
            calls
                .status(**person)
                .is_some_and(|status| !status.is_screen_sharing)
        })
        .copied()
        .collect();
    let channel = world.channel(room.id);
    let imposed = channel.map(|(space, _)| {
        let restriction = calls.restriction(space.space.id, me, room.id);
        Imposed {
            is_muted: restriction.space_muted
                || restriction.permission_muted
                || is_for_the_absent(world, room.id),
            is_deafened: restriction.space_deafened,
        }
    });
    Surroundings {
        people,
        not_sharing,
        imposed: imposed.unwrap_or_default(),
        voice_kbps: channel.and_then(|(_, channel)| channel.voice_bitrate_kbps),
        is_elsewhere: calls.seat_of(me).any(|id| id != room.id),
    }
}

/// Whether nobody speaks there: people are moved to it who went away.
pub(crate) fn is_for_the_absent(world: &World, id: ConversationId) -> bool {
    world
        .channel(id)
        .is_some_and(|(space, _)| space.space.afk_channel_id == Some(id))
}

/// Something the server said that a call wants to hear itself, and not only what follows
/// from it for the world.
#[derive(Debug, Clone)]
pub(crate) enum Heard {
    /// A new session on the socket, with the direct calls there are.
    Renewed(Vec<ActiveCall>),
    Resumed,
    Event(Box<ServerEvent>),
}

impl Heard {
    /// Keeps what a call wants to hear, before the world takes it.
    pub(crate) fn of(event: &ServerEvent) -> Option<Self> {
        match event {
            ServerEvent::Ready(ready) => Some(Self::Renewed(ready.active_calls.clone())),
            ServerEvent::Resumed => Some(Self::Resumed),
            ServerEvent::Pong
            | ServerEvent::Error { .. }
            | ServerEvent::VoiceMedia { .. }
            | ServerEvent::VoiceMoved { .. }
            | ServerEvent::VoiceDisconnected { .. }
            | ServerEvent::DmCallAccepted { .. }
            | ServerEvent::DmCallRejected { .. }
            | ServerEvent::DmCallEnded { .. } => Some(Self::Event(Box::new(event.clone()))),
            _ => None,
        }
    }

    /// The call that this client will be in because of it.
    pub(super) fn next_room(&self, session: &Session, me: UserId) -> Option<Room> {
        let Self::Event(event) = self else {
            return None;
        };
        match &**event {
            ServerEvent::DmCallAccepted { dm_channel_id, .. } => session
                .ringing()
                .filter(|ring| ring.id == *dm_channel_id)
                .map(|ring| Room {
                    id: ring.id,
                    is_direct: true,
                }),
            ServerEvent::VoiceMoved {
                user_id,
                old_channel_id,
                new_channel_id,
                ..
            } => {
                let is_ours = *user_id == me
                    && session
                        .room()
                        .is_some_and(|room| room.id == *old_channel_id);
                is_ours.then_some(Room {
                    id: *new_channel_id,
                    is_direct: false,
                })
            }
            _ => None,
        }
    }

    /// Tells the rules. `world` knows of it already.
    pub(super) fn tell(self, session: &mut Session, world: &World, now: Duration) {
        let me = world.me().id;
        let event = match self {
            Self::Renewed(calls) => {
                let has_seat = session
                    .room()
                    .is_some_and(|room| world.calls().seat_of(me).any(|id| id == room.id));
                session.renewed(&calls, has_seat, now);
                return;
            }
            Self::Resumed => {
                session.set_online(true, now);
                return;
            }
            Self::Event(event) => event,
        };
        match &*event {
            ServerEvent::VoiceMoved {
                user_id,
                old_channel_id,
                new_channel_id,
                ..
            } => {
                if *user_id == me {
                    session.moved(*old_channel_id, *new_channel_id, now);
                }
            }
            ServerEvent::VoiceDisconnected {
                user_id,
                channel_id,
                reason,
                ..
            } => {
                if *user_id == me {
                    session.seat_lost(*channel_id, *reason, now);
                }
            }
            ServerEvent::Error { error } => refused(session, error, now),
            event => session.told(event, now),
        }
    }
}

/// The server did not do something about a direct call.
fn refused(session: &mut Session, error: &Refused, now: Duration) {
    let Some(id) = error.dm_channel_id else {
        return;
    };
    let is_in_it = session
        .room()
        .is_some_and(|room| room.is_direct && room.id == id);
    let is_gone = matches!(
        error.code,
        ErrorCode::DmCallNotFound | ErrorCode::NotDmMember
    );
    let is_ringing = session.ringing().is_some_and(|ring| ring.id == id);
    if (is_in_it && is_gone) || is_ringing {
        session.told(&ServerEvent::DmCallEnded { dm_channel_id: id }, now);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use veyvox_call::{
        session::{Action, Connection},
        settings::CallSettings,
    };
    use veyvox_client::world::fixtures::{BOB, ME, TALK, VOICE, hear, world};
    use veyvox_protocol::ClientEvent;

    use super::*;

    const HALL: Room = Room {
        id: VOICE,
        is_direct: false,
    };
    const DIRECT: Room = Room {
        id: TALK,
        is_direct: true,
    };

    struct Scene {
        world: World,
        session: Session,
    }

    impl Scene {
        fn new() -> Self {
            let mut session = Session::new(CallSettings::default());
            session.set_online(true, Duration::ZERO);
            Self {
                world: world(),
                session,
            }
        }

        fn hear(&mut self, event: Value) {
            let known: ServerEvent = serde_json::from_value(event.clone()).unwrap();
            let heard = Heard::of(&known);
            hear(&mut self.world, event);
            if let Some(heard) = heard {
                heard.tell(&mut self.session, &self.world, Duration::ZERO);
            }
        }

        fn said(&mut self) -> Vec<ClientEvent> {
            std::iter::from_fn(|| self.session.next_action())
                .filter_map(|action| match action {
                    Action::Say(event) => Some(event),
                    _ => None,
                })
                .collect()
        }
    }

    #[test]
    fn a_call_knows_who_is_in_it_and_who_shares_nothing() {
        let around = surroundings(&world(), HALL);

        assert_eq!(around.people, BTreeSet::from([BOB]));
        assert_eq!(around.not_sharing, BTreeSet::from([BOB]));
        assert_eq!(around.imposed, Imposed::default());
        assert!(!around.is_elsewhere);
    }

    #[test]
    fn what_a_moderator_does_to_this_client_is_imposed() {
        let mut world = world();
        let event = |kind: &str, field: &str| {
            json!({
                "type": kind, "userId": ME, "channelId": VOICE, "spaceId": "10", field: true,
            })
        };

        hear(&mut world, event("voice_space_muted", "muted"));
        assert!(surroundings(&world, HALL).imposed.is_muted);
        assert!(!surroundings(&world, HALL).imposed.is_deafened);

        hear(&mut world, event("voice_space_deafened", "deafened"));
        assert!(surroundings(&world, HALL).imposed.is_deafened);
        assert_eq!(surroundings(&world, DIRECT).imposed, Imposed::default());
    }

    #[test]
    fn a_seat_in_another_call_is_seen() {
        let mut world = world();
        world.seat_moved(None, Some(VOICE));

        assert!(!surroundings(&world, HALL).is_elsewhere);
        assert!(surroundings(&world, DIRECT).is_elsewhere);
    }

    #[test]
    fn whoever_is_moved_goes_along_and_others_do_not_matter() {
        let mut scene = Scene::new();
        scene.session.join(VOICE, Duration::ZERO);
        let moved = |user: UserId| {
            json!({
                "type": "voice_moved", "userId": user, "oldChannelId": VOICE,
                "newChannelId": "22", "spaceId": "10",
            })
        };

        scene.hear(moved(BOB));
        assert_eq!(scene.session.room(), Some(HALL));

        scene.hear(moved(ME));
        assert_eq!(
            scene.session.room().map(|room| room.id),
            Some(ConversationId::new(22))
        );
    }

    #[test]
    fn a_call_that_the_server_refuses_does_not_ring_on() {
        let mut scene = Scene::new();
        scene.session.call(TALK, false);

        scene.hear(json!({
            "type": "error", "message": "", "code": "dm_call_in_progress", "dmChannelId": TALK,
        }));

        assert_eq!(scene.session.ringing(), None);
    }

    #[test]
    fn a_refusal_about_something_else_does_not_end_a_direct_call() {
        let mut scene = Scene::new();
        scene.session.answer(TALK, false, Duration::ZERO);
        let refusal = |code: &str| json!({ "type": "error", "message": "", "code": code, "dmChannelId": TALK });

        scene.hear(refusal("dm_call_in_progress"));
        assert_eq!(scene.session.room(), Some(DIRECT));

        scene.hear(refusal("dm_call_not_found"));
        assert_eq!(scene.session.room(), None);
    }

    #[test]
    fn a_new_session_takes_the_seat_again() {
        let mut scene = Scene::new();
        scene.session.join(VOICE, Duration::ZERO);
        scene.said();

        Heard::Renewed(Vec::new()).tell(&mut scene.session, &scene.world, Duration::ZERO);

        let said = scene.said();
        assert!(matches!(said[0], ClientEvent::VoiceJoin { channel_id } if channel_id == VOICE));
        assert_eq!(scene.session.connection(), Connection::Connecting);
    }

    #[test]
    fn what_waited_is_said_once_the_session_goes_on() {
        let mut scene = Scene::new();
        scene.session.set_online(false, Duration::ZERO);
        scene.session.join(VOICE, Duration::ZERO);
        assert_eq!(scene.said(), []);

        scene.hear(json!({ "type": "resumed" }));

        let said = scene.said();
        assert!(matches!(said[0], ClientEvent::VoiceJoin { channel_id } if channel_id == VOICE));
    }

    #[test]
    fn an_answered_call_is_known_before_it_begins() {
        let mut scene = Scene::new();
        scene.session.call(TALK, false);
        let accepted = Heard::of(&ServerEvent::DmCallAccepted {
            dm_channel_id: TALK,
            answered_by_user_id: BOB,
        });

        let room = accepted.unwrap().next_room(&scene.session, ME);

        assert_eq!(room, Some(DIRECT));
    }
}
