//! Everybody in the call of this client, as it shows them.

use std::collections::BTreeSet;

use veyvox_call::session::{Connection, Session};
use veyvox_client::world::World;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

use super::around::is_for_the_absent;

/// Somebody in the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is something of its own that is shown of them"
)]
pub(crate) struct Participant {
    pub(crate) id: UserId,
    pub(crate) is_own: bool,
    /// By themself or by others.
    pub(crate) is_muted: bool,
    pub(crate) is_deafened: bool,
    pub(crate) has_camera: bool,
    pub(crate) shares_screen: bool,
}

/// Everybody, this client first: whoever has a seat, and whoever sends something, which can
/// arrive a moment before the news of their seat.
pub(crate) fn participants(session: &Session, world: &World) -> Vec<Participant> {
    let Some(room) = session.room() else {
        return Vec::new();
    };
    let me = world.me().id;
    let calls = world.calls();
    let is_absent = is_for_the_absent(world, room.id);
    let imposed = session.imposed();
    let own = Participant {
        id: me,
        is_own: true,
        is_muted: session.is_muted() || imposed.is_muted || session.is_listener(),
        is_deafened: session.is_deafened() || imposed.is_deafened,
        has_camera: session.is_camera_on(),
        shares_screen: session.is_sharing(),
    };

    let seated = calls.room(room.id).map(|room| room.people.as_slice());
    let sending = session.tracks().map(|it| it.track.user_id);
    let mut met = BTreeSet::from([me]);
    let others = seated
        .unwrap_or_default()
        .iter()
        .copied()
        .chain(sending)
        .filter(|id| met.insert(*id));
    let is_connected = session.connection() == Connection::Connected;
    let space = world.channel(room.id).map(|(space, _)| space.space.id);
    let others = others.map(|id| {
        let status = calls.status(id);
        let restriction = space.map(|space| calls.restriction(space, id, room.id));
        let is_silenced = restriction.is_some_and(|it| it.space_muted || it.permission_muted);
        Participant {
            id,
            is_own: false,
            is_muted: status.is_some_and(|it| it.is_muted)
                || (is_connected && !sends(session, id, Source::Microphone))
                || is_absent
                || is_silenced,
            is_deafened: status.is_some_and(|it| it.is_deafened),
            has_camera: sends(session, id, Source::Camera),
            shares_screen: session.shares(id),
        }
    });
    std::iter::once(own).chain(others).collect()
}

/// Whether somebody sends this.
fn sends(session: &Session, user: UserId, source: Source) -> bool {
    session
        .tracks()
        .any(|it| it.track.user_id == user && it.track.source == source)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use veyvox_call::settings::CallSettings;
    use veyvox_client::world::fixtures::{BOB, ME, VOICE, hear, world};

    use super::*;

    fn session() -> Session {
        let mut session = Session::new(CallSettings::default());
        session.join(VOICE, Duration::ZERO);
        session
    }

    #[test]
    fn nobody_is_shown_outside_of_a_call() {
        let session = Session::new(CallSettings::default());

        assert_eq!(participants(&session, &world()), []);
    }

    #[test]
    fn this_client_comes_first_and_only_once() {
        let mut world = world();
        world.seat_moved(None, Some(VOICE));

        let people = participants(&session(), &world);

        assert_eq!(people.iter().map(|it| it.id).collect::<Vec<_>>(), [ME, BOB]);
        assert!(people[0].is_own);
        assert!(!people[1].is_own);
    }

    #[test]
    fn whoever_a_moderator_muted_is_shown_so() {
        // The world of the tests has Bob muted by a moderator, although he did not mute himself.
        let mut world = world();
        assert!(participants(&session(), &world)[1].is_muted);

        hear(
            &mut world,
            json!({
                "type": "voice_space_muted", "userId": BOB, "channelId": VOICE, "spaceId": "10",
                "muted": false,
            }),
        );
        assert!(!participants(&session(), &world)[1].is_muted);
    }

    #[test]
    fn the_own_switches_are_seen_at_once() {
        let mut session = session();
        session.toggle_deafen(Duration::ZERO);

        let people = participants(&session, &world());

        assert!(people[0].is_muted);
        assert!(people[0].is_deafened);
    }
}
