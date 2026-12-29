use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::VoiceGame;

use super::arcade::use_arcade;
use crate::{
    account::use_view,
    calls::{use_look, use_phone},
    parts::{Icon, shapes::GAMEPAD},
    place::{place_of, use_place},
    texts::use_texts,
};

/// What somebody plays in a call.
#[derive(Debug, Clone, PartialEq)]
struct Played {
    channel: ConversationId,
    game: VoiceGame,
    can_connect: bool,
}

impl Played {
    /// Nothing for oneself, and nothing if it is not clear in which call they play.
    fn of(world: &World, user: UserId) -> Option<Self> {
        if world.me().id == user {
            return None;
        }
        let calls = world.calls();
        let game = calls.status(user)?.game.clone()?;
        let mut seats = calls.seat_of(user);
        let channel = seats.next().filter(|_| seats.next().is_none())?;
        let (space, known) = world.channel(channel)?;
        let rights = known.my_permissions.unwrap_or(space.my_permissions);
        Some(Self {
            channel,
            game,
            can_connect: rights.contains(Permissions::CONNECT),
        })
    }
}

/// The game somebody plays in a call, and the way into it, for their profile.
#[component]
pub(crate) fn PlayedGame(
    user: UserId,
    /// Closes the profile.
    onact: Callback<()>,
) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let look = use_look();
    let arcade = use_arcade();
    let mut place = use_place();
    let known: crate::account::Known = use_context();
    let played = use_view(move |world| Played::of(world, user)).flatten();
    let Some(Played {
        channel,
        game,
        can_connect,
    }) = played
    else {
        return rsx! {};
    };
    let is_in_room = arcade.seat().read().as_ref().is_some_and(|seat| {
        seat.channel == channel && seat.game_id == game.game_id && seat.room_id == game.room_id
    });
    let label = if is_in_room {
        "voice:games.returnToGame"
    } else {
        "voice:games.joinRoom"
    };
    let name = game.name.clone();
    rsx! {
        div { class: "mt-3",
            div { class: "flex items-center gap-1.5 text-[13px] text-txt-secondary",
                Icon { shape: GAMEPAD, size: 16, class: "shrink-0 text-accent-primary" }
                span { class: "truncate", {texts.fill("voice:badges.inGame", &[("game", &name)])} }
            }
            button {
                r#type: "button",
                disabled: !can_connect,
                title: if can_connect { None } else { Some(texts.get("voice:connectLocked")) },
                class: "w-full mt-2 py-2 touch:min-h-10 rounded-lg text-[13px] font-semibold text-white bg-accent-primary hover:bg-accent-primary/80 disabled:cursor-not-allowed disabled:opacity-50 transition-colors",
                onclick: move |_| {
                    if !can_connect {
                        return;
                    }
                    onact.call(());
                    if is_in_room {
                        arcade.set_large(true);
                    } else {
                        arcade.want(channel, &game);
                    }
                    let is_there = {
                        let session = phone.session();
                        let session = session.peek();
                        session.room().is_some_and(|room| room.id == channel)
                            && session.trouble().is_none()
                    };
                    if !is_there {
                        phone.join(channel);
                    }
                    let mut focus = look.focus;
                    focus.set(None);
                    let there = known.peek().as_ref().and_then(|world| place_of(world, channel));
                    if let Some(there) = there {
                        place.set(there);
                    }
                },
                {texts.get(label)}
            }
        }
    }
}
