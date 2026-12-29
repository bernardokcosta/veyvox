use dioxus::prelude::*;
use veyvox_call::session::Session;

use super::{call::Crossing, shapes};
use crate::{
    calls::{use_call, use_phone},
    games::use_arcade,
    parts::Drawn,
    texts::use_texts,
};

const CONTROL: &str = "w-10 h-10 rounded-full flex items-center justify-center";

/// What stays within reach while a game has the whole screen: the microphone, the controls of
/// the call, and the way out of the game. No game can leave them out.
#[component]
pub(crate) fn GameControls() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let arcade = use_arcade();
    let is_muted = use_call(Session::is_muted);
    rsx! {
        div {
            class: "fixed left-1/2 -translate-x-1/2 z-[20] flex gap-1 rounded-full bg-black/40 text-white opacity-80",
            style: "top:calc(0.25rem + var(--safe-top))",
            button {
                r#type: "button",
                class: "{CONTROL}",
                class: if is_muted { "text-accent-rose" },
                "aria-label": texts
                    .get(if is_muted { "voice:controls.unmute" } else { "voice:controls.mute" }),
                onclick: move |_| phone.act(Session::toggle_mute),
                Crossing { shape: shapes::VOICE, is_off: is_muted, size: 20 }
            }
            button {
                r#type: "button",
                class: CONTROL,
                "aria-label": texts.get("voice:games.showCallControls"),
                onclick: move |_| arcade.suspend(true),
                Drawn { shape: shapes::SMALLER, size: 20, line: 1.75 }
            }
            button {
                r#type: "button",
                class: CONTROL,
                "aria-label": texts.get("voice:games.leaveRoom"),
                onclick: move |_| arcade.quit(),
                Drawn { shape: shapes::CLOSE, size: 20, line: 1.75 }
            }
        }
    }
}
