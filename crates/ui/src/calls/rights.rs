//! What this account may do in the call it is in.

use dioxus::prelude::*;
use veyvox_call::session::Room;
use veyvox_client::world::World;
use veyvox_domain::permissions::Permissions;

use super::{around::is_for_the_absent, use_phone};
use crate::account::Known;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Rights {
    /// Turning on the camera belongs to it.
    pub(crate) speaks: bool,
    pub(crate) shares_screen: bool,
}

impl Rights {
    fn of(world: &World, room: Room) -> Self {
        if room.is_direct {
            return Self {
                speaks: true,
                shares_screen: true,
            };
        }
        let Some((space, channel)) = world.channel(room.id) else {
            return Self::default();
        };
        let rights = channel.my_permissions.unwrap_or(space.my_permissions);
        Self {
            speaks: rights.contains(Permissions::SPEAK) && !is_for_the_absent(world, room.id),
            shares_screen: rights.contains(Permissions::STREAM),
        }
    }
}

/// Nothing without a call.
pub(crate) fn use_rights() -> Rights {
    let known: Known = use_context();
    let phone = use_phone();
    use_memo(move || {
        let room = phone.session().read().room();
        let known = known.read();
        known
            .as_ref()
            .zip(room)
            .map_or_default(|(world, room)| Rights::of(world, room))
    })()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_client::world::fixtures::{VOICE, channel, hear, with, world};

    use super::*;

    fn rights_with(permissions: Permissions) -> Rights {
        let mut world = world();
        let voice = with(
            channel(VOICE, "voice", 1, Some("40")),
            json!({ "myPermissions": permissions.bits().to_string() }),
        );
        hear(
            &mut world,
            json!({ "type": "channel_updated", "channel": voice, "spaceId": "10" }),
        );
        let room = Room {
            id: VOICE,
            is_direct: false,
        };
        Rights::of(&world, room)
    }

    #[test]
    fn a_channel_says_what_may_be_done_in_it() {
        let listener = rights_with(Permissions::VIEW_CHANNEL | Permissions::CONNECT);
        assert_eq!(listener, Rights::default());

        let streamer = rights_with(Permissions::CONNECT | Permissions::STREAM);
        assert!(streamer.shares_screen && !streamer.speaks);
    }

    #[test]
    fn everything_may_be_done_in_a_direct_call() {
        let room = Room {
            id: VOICE,
            is_direct: true,
        };
        let rights = Rights::of(&world(), room);
        assert!(rights.speaks && rights.shares_screen);
    }
}
