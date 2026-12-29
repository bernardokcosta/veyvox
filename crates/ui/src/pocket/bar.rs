use dioxus::prelude::*;
use veyvox_call::session::{Connection, Session};

use super::{
    Step,
    call::{Crossing, use_place_of_call},
    shapes, use_pocket,
};
use crate::{
    calls::{use_call, use_people_of_call, use_phone},
    parts::Drawn,
    texts::use_texts,
};

const ROUND: &str =
    "w-8 h-8 touch:w-10 touch:h-10 rounded-full flex items-center justify-center transition-colors";
const USUAL: &str = "text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover";
const OFF: &str = "bg-accent-rose/20 text-accent-rose";

const fn colors(is_special: bool, special: &'static str) -> &'static str {
    if is_special { special } else { USUAL }
}

/// The call that somebody is in, above the tabs.
#[component]
pub(super) fn CallBar() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let pocket = use_pocket();
    let people = use_people_of_call();
    let place = use_place_of_call();
    let (connection, has_trouble, is_muted, is_deafened) = use_call(|session: &Session| {
        (
            session.connection(),
            session.trouble().is_some(),
            session.is_muted(),
            session.is_deafened(),
        )
    });
    let Some(place) = place else {
        return rsx! {};
    };
    let (color, circle, state) = if connection == Connection::Reconnecting {
        (
            "text-accent-amber",
            "bg-accent-amber/20",
            Some(texts.get("voice:status.reconnecting")),
        )
    } else if has_trouble {
        (
            "text-accent-rose",
            "bg-accent-rose/20",
            Some(texts.get("voice:status.disconnected")),
        )
    } else {
        let count = people.read().len() as u64;
        let count = (count > 0).then(|| texts.count("spaces:main.voice.participants", count));
        ("text-accent-mint", "bg-accent-mint/20", count)
    };
    rsx! {
        div { class: "glass-bubble mx-2 mb-1 rounded-2xl flex items-center gap-2 px-3 py-2 flex-shrink-0",
            button {
                r#type: "button",
                class: "flex-1 flex items-center gap-2 min-w-0 text-left",
                onclick: move |_| pocket.open(Step::Call),
                div { class: "w-8 h-8 rounded-full flex items-center justify-center flex-shrink-0 {circle} {color}",
                    Drawn { shape: shapes::SPEAKER, size: 16, line: 1.5 }
                }
                div { class: "min-w-0",
                    p { class: "text-xs font-medium truncate {color}", {place.name} }
                    if let Some(state) = state {
                        p { class: "text-[10px] text-txt-tertiary", {state} }
                    }
                }
            }
            if has_trouble {
                button {
                    r#type: "button",
                    class: "px-2 h-8 touch:h-10 rounded-full text-[11px] font-medium text-accent-primary hover:bg-interactive-hover transition-colors flex-shrink-0",
                    onclick: move |_| phone.act(Session::retry),
                    {texts.get("voice:status.retry")}
                }
            }
            div { class: "flex items-center gap-1 flex-shrink-0",
                button {
                    r#type: "button",
                    class: "{ROUND} {colors(is_muted, OFF)}",
                    "aria-label": texts
                        .get(if is_muted { "voice:controls.unmute" } else { "voice:controls.mute" }),
                    onclick: move |_| phone.act(Session::toggle_mute),
                    Crossing { shape: shapes::VOICE, is_off: is_muted, size: 16 }
                }
                button {
                    r#type: "button",
                    class: "{ROUND} {colors(is_deafened, OFF)}",
                    "aria-label": texts
                        .get(
                            if is_deafened { "voice:controls.undeafen" } else { "voice:controls.deafen" },
                        ),
                    onclick: move |_| phone.act(Session::toggle_deafen),
                    Crossing { shape: shapes::SPEAKER, is_off: is_deafened, size: 16 }
                }
                button {
                    r#type: "button",
                    class: "{ROUND} bg-accent-rose/20 text-accent-rose hover:bg-accent-rose/30",
                    "aria-label": texts.get("voice:mobileCall.disconnect"),
                    onclick: move |_| phone.act(Session::leave),
                    Drawn { shape: shapes::LEAVE, size: 16 }
                }
            }
        }
    }
}
