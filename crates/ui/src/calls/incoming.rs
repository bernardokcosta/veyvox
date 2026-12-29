//! Somebody calls.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_client::world::calls::Ring;

use super::{use_call, use_phone};
use crate::{
    account::use_view,
    desk::Desk,
    games::use_arcade,
    parts::{Avatar, Face, Icon, shapes},
    texts::use_texts,
};

/// How long the server lets it ring. It ends the ring itself: this is for an end that did
/// not arrive.
const RINGS: Duration = Duration::from_secs(60);
const PHONE: &str = "M6.62 10.79c1.44 2.83 3.76 5.14 6.59 6.59l2.2-2.2c.27-.27.67-.36 1.02-.24 1.12.37 2.33.57 3.57.57.55 0 1 .45 1 1V20c0 .55-.45 1-1 1-9.39 0-17-7.61-17-17 0-.55.45-1 1-1h3.5c.55 0 1 .45 1 1 0 1.25.2 2.45.57 3.57.11.35.03.74-.25 1.02l-2.2 2.2z";
const RIPPLE: &str = "background:radial-gradient(circle, rgba(134,239,172,0.18) 0%, rgba(134,239,172,0.06) 35%, rgba(134,239,172,0.02) 55%, transparent 70%)";

/// How large the card is.
struct Style {
    place: &'static str,
    card: &'static str,
    content: &'static str,
    picture: &'static str,
    picture_size: u16,
    words: &'static str,
    name: &'static str,
    status: &'static str,
    buttons: &'static str,
    button: &'static str,
    glow: &'static str,
    icon: u32,
}

const LARGE: Style = Style {
    place: "inset-0 flex items-center justify-center",
    card: "call-refraction w-[340px] animate-fade-in animate-slide-up",
    content: "p-8 flex-col gap-4",
    picture: "animate-call-glow",
    picture_size: 80,
    words: "text-center",
    name: "text-[20px]",
    status: "text-[14px] mt-1",
    buttons: "gap-6 mt-2",
    button: "w-14 h-14 backdrop-blur-sm",
    glow: "enabled:animate-call-button-glow",
    icon: 28,
};

/// Beside a game.
const SMALL: Style = Style {
    place: "right-3 top-14 max-w-[calc(100%-1.5rem)]",
    card: "",
    content: "p-3 gap-3",
    picture: "",
    picture_size: 40,
    words: "min-w-0",
    name: "text-sm truncate",
    status: "text-xs truncate",
    buttons: "gap-2",
    button: "w-10 h-10",
    glow: "",
    icon: 20,
};

/// The call that rings here, over everything else.
#[component]
pub(crate) fn IncomingCall() -> Element {
    let ring = use_view(|world| world.calls().ringing().cloned()).flatten();
    rsx! {
        for ring in ring {
            Card { key: "{ring.conversation_id}", ring }
        }
    }
}

#[component]
fn Card(ring: Ring) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let desk: Desk = use_context();
    let Ring {
        conversation_id: id,
        caller_id,
    } = ring;
    // Not to answer is not to decline: that would end it for the caller, too.
    use_future(move || async move {
        sleep(RINGS).await;
        desk.change(|world| {
            world.ring_ended(id);
            Vec::new()
        });
    });
    let caller = use_view(move |world| Face::of(world, [caller_id]).pop()).flatten();
    let can_answer = use_call(move |session| session.can_answer(id));
    let name = caller
        .as_ref()
        .map_or_else(|| caller_id.to_string(), |it| it.name.clone());
    // Whoever plays goes on: it is small then, and nothing lies over the game.
    let arcade = use_arcade();
    let is_small = use_memo(move || arcade.is_on_screen())();
    let style = if is_small { SMALL } else { LARGE };
    rsx! {
        div { class: "fixed z-[100] {style.place}",
            if !is_small {
                div { class: "absolute inset-0 bg-black/50" }
            }
            div {
                role: "alertdialog",
                "aria-label": "{name}",
                class: "relative glass-modal rounded-lg overflow-hidden {style.card}",
                if !is_small {
                    div { class: "absolute inset-0 overflow-hidden pointer-events-none",
                        for delay in ["0s", "1.3s", "2.6s"] {
                            div {
                                key: "{delay}",
                                class: "absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 w-[180px] h-[180px] rounded-full blur-xl animate-call-ripple",
                                style: "animation-delay:{delay};{RIPPLE}",
                            }
                        }
                    }
                }
                div { class: "relative z-[2] flex items-center {style.content}",
                    div { class: "rounded-full shrink-0 {style.picture}",
                        Avatar {
                            picture: caller.as_ref().and_then(|it| it.picture.clone()),
                            name: "{name}",
                            id: caller_id.to_string(),
                            color: caller.as_ref().and_then(|it| it.color.clone()),
                            size: style.picture_size,
                        }
                    }
                    div { class: style.words,
                        h3 { class: "font-bold text-txt-primary {style.name}", "{name}" }
                        p { class: "text-txt-tertiary {style.status}", {texts.get("voice:incomingCall.status")} }
                    }
                    div { class: "flex items-center shrink-0 {style.buttons}",
                        button {
                            r#type: "button",
                            class: "{style.button} rounded-full bg-accent-rose/20 border border-accent-rose/30 flex items-center justify-center transition-all duration-200 hover:bg-accent-rose/35 group",
                            title: texts.get("common:actions.decline"),
                            onclick: move |_| phone.act(|session, _| session.decline(id)),
                            Icon {
                                shape: shapes::HANG_UP,
                                size: style.icon,
                                class: "text-accent-rose group-hover:scale-110 transition-transform",
                            }
                        }
                        button {
                            r#type: "button",
                            disabled: !can_answer,
                            class: "{style.button} {style.glow} rounded-full bg-status-online/20 border border-status-online/30 flex items-center justify-center transition-all duration-200 enabled:hover:bg-status-online/35 disabled:opacity-50 disabled:cursor-not-allowed group",
                            title: texts.get("common:actions.accept"),
                            onclick: move |_| {
                                if can_answer {
                                    phone.answer(id, false);
                                }
                            },
                            Icon {
                                shape: PHONE,
                                size: style.icon,
                                class: "text-status-online group-hover:scale-110 transition-transform",
                            }
                        }
                    }
                }
            }
        }
    }
}
