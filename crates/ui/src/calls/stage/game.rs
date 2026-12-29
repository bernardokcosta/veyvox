use dioxus::prelude::*;

use super::super::{tiles::RoomKey, use_look};
use crate::games::{GameTile, Seat, use_arcade};

/// A game that is played in the call, and the way into it.
#[component]
pub(super) fn Game(room: ReadSignal<RoomKey>) -> Element {
    let look = use_look();
    let arcade = use_arcade();
    let mut focus = look.focus;
    let shown = use_memo(move || {
        let rooms = arcade.rooms();
        let rooms = rooms.read();
        let key = room();
        let mut rooms = rooms.iter();
        let room = rooms.find(|it| RoomKey::of(&it.game_id, &it.room_id) == key)?;
        let seat = arcade.seat();
        let seat = seat.read();
        let is_joined = seat.as_ref().is_some_and(|seat| seat.is_in(room));
        Some((room.clone(), arcade.game(&room.game_id), is_joined))
    });
    let Some((room, game, is_joined)) = shown() else {
        // It is the one of this client, which has not reached the list yet.
        return rsx! {};
    };
    let joined = room.clone();
    rsx! {
        GameTile {
            room,
            game,
            is_joined,
            onjoin: move |()| {
                focus.set(None);
                if let Some(channel) = arcade.channel() {
                    arcade.sit(Seat::in_room(channel, &joined));
                }
            },
            onreturn: move |()| {
                focus.set(None);
                arcade.set_large(true);
            },
            onleave: move |()| arcade.leave(),
        }
    }
}
