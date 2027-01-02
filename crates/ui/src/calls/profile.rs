//! The screen that somebody shares, in their profile.

use dioxus::prelude::*;
use veyvox_call::session::Session;
use veyvox_client::world::World;
use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};

use super::{look::use_look, stage::EYE, tiles::TileKey, use_call, use_phone};
use crate::{
    account::{Known, use_view},
    parts::Icon,
    place::{place_of, use_place},
    texts::use_texts,
};

/// A screen that somebody shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shared {
    channel: ConversationId,
    /// Whether this client may go where it is shared, or is there.
    can_connect: bool,
}

impl Shared {
    /// Nothing for oneself, and nothing if it is not clear in which call they are. `here` is the
    /// call of this client.
    fn of(world: &World, user: UserId, here: Option<ConversationId>) -> Option<Self> {
        if world.me().id == user {
            return None;
        }
        let calls = world.calls();
        if !calls.status(user)?.is_screen_sharing {
            return None;
        }
        let mut seats = calls.seat_of(user);
        let channel = seats.next().filter(|_| seats.next().is_none())?;
        let may_connect = world.channel(channel).map(|(space, known)| {
            let rights = known.my_permissions.unwrap_or(space.my_permissions);
            rights.contains(Permissions::CONNECT)
        });
        let can_connect = here == Some(channel) || may_connect?;
        Some(Self {
            channel,
            can_connect,
        })
    }
}

/// The way to the screen that somebody shares, for their profile.
#[component]
pub(crate) fn SharedScreen(
    user: UserId,
    /// Closes the profile.
    onact: Callback<()>,
) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let look = use_look();
    let mut place = use_place();
    let known: Known = use_context();
    let is_watched = use_call(move |session| session.watches(user));
    let here = move |session: &Session| {
        let room = session.room().filter(|_| session.trouble().is_none());
        room.map(|room| room.id)
    };
    let shared = use_view(move |world| {
        let here = here(&phone.session().read());
        Shared::of(world, user, here)
    })
    .flatten();
    let Some(Shared {
        channel,
        can_connect,
    }) = shared
    else {
        return rsx! {};
    };

    if is_watched {
        return rsx! {
            button {
                r#type: "button",
                class: "w-full mt-3 py-2 touch:min-h-10 rounded-lg text-[13px] font-semibold text-txt-secondary hover:text-txt-primary bg-transparent hover:bg-tint/[0.04] transition-colors",
                onclick: move |_| phone.watch_share(user, false),
                {texts.get("voice:stream.stopWatching")}
            }
        };
    }
    rsx! {
        button {
            r#type: "button",
            disabled: !can_connect,
            title: if can_connect { None } else { Some(texts.get("voice:connectLocked")) },
            class: "w-full mt-3 py-2 touch:min-h-10 flex items-center justify-center gap-1.5 rounded-lg text-[13px] font-semibold text-white bg-accent-primary hover:bg-accent-primary/80 disabled:cursor-not-allowed disabled:opacity-50 transition-colors",
            onclick: move |_| {
                if !can_connect {
                    return;
                }
                onact.call(());
                let screen = TileKey { user, is_screen: true };
                if here(&phone.session().peek()) == Some(channel) {
                    look.look_at(screen);
                } else {
                    look.look_at_first(screen);
                    phone.join(channel);
                }
                phone.watch_share(user, true);
                let there = known.peek().as_ref().and_then(|world| place_of(world, channel));
                if let Some(there) = there {
                    place.set(there);
                }
            },
            Icon { shape: EYE, size: 16, class: "shrink-0" }
            {texts.get("voice:stream.watch")}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_client::world::fixtures::{BOB, ME, VOICE, channel, hear, with, world};

    use super::*;

    /// The world of the tests, in which Bob is in the voice channel, sharing or not, and this
    /// account has these rights there.
    fn world_with(is_sharing: bool, rights: Permissions) -> World {
        let mut world = world();
        let voice = with(
            channel(VOICE, "voice", 1, Some("40")),
            json!({ "myPermissions": rights.bits().to_string() }),
        );
        hear(
            &mut world,
            json!({ "type": "channel_updated", "channel": voice, "spaceId": "10" }),
        );
        hear(
            &mut world,
            json!({
                "type": "voice_status_update", "channelId": VOICE, "userId": BOB,
                "isMuted": false, "isDeafened": false, "isCameraOn": false,
                "isScreenSharing": is_sharing,
            }),
        );
        world
    }

    #[test]
    fn who_shares_a_screen_can_be_watched_from_their_profile() {
        let world = world_with(true, Permissions::CONNECT);

        let shared = Shared {
            channel: VOICE,
            can_connect: true,
        };
        assert_eq!(Shared::of(&world, BOB, None), Some(shared));
    }

    #[test]
    fn nobody_watches_who_shares_nothing_or_themselves() {
        let world = world_with(false, Permissions::CONNECT);

        assert_eq!(Shared::of(&world, BOB, None), None);
        assert_eq!(
            Shared::of(&world_with(true, Permissions::CONNECT), ME, None),
            None
        );
    }

    #[test]
    fn a_locked_channel_is_watched_only_by_who_is_in_it() {
        let world = world_with(true, Permissions::empty());
        let can_connect = |here| Shared::of(&world, BOB, here).map(|shared| shared.can_connect);

        assert_eq!(can_connect(None), Some(false));
        assert_eq!(can_connect(Some(VOICE)), Some(true));
    }
}
