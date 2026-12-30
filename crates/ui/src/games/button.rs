use dioxus::prelude::*;

use super::arcade::use_arcade;
use crate::{
    parts::{Icon, shapes::GAMEPAD},
    texts::use_texts,
    windows::{Window, use_windows},
};

/// Opens what can be played in the call. Nothing where nothing can.
#[component]
pub(crate) fn GamesButton(class: String, #[props(default = 22)] size: u32) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let arcade = use_arcade();
    let is_connected = use_memo(move || arcade.is_connected())();
    let is_played =
        use_memo(move || !arcade.rooms().read().is_empty() || arcade.seat().read().is_some())();
    let Some(channel) = use_memo(move || arcade.channel())() else {
        return rsx! {};
    };
    let title = texts.get("voice:games.title");
    rsx! {
        button {
            r#type: "button",
            disabled: !is_connected,
            class: "{class} relative disabled:opacity-40",
            title: "{title}",
            "aria-label": title,
            onclick: move |_| {
                if is_connected {
                    windows.open(Window::Games(channel));
                }
            },
            Icon { shape: GAMEPAD, size }
            if is_played {
                span { class: "absolute right-0 top-0 w-2 h-2 rounded-full bg-accent-mint" }
            }
        }
    }
}
