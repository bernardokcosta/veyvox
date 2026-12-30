//! What a bot said only to the reader.
//!
//! The server does not keep it, so nobody can answer it, react to it or change it. It can
//! only be taken away.

use dioxus::prelude::*;
use veyvox_locale::DateStyle;
use veyvox_protocol::commands::EphemeralReply;

use super::{rich::Rich, use_talk};
use crate::{
    desk::use_desk,
    parts::{Avatar, BotBadge, Drawn},
    texts::use_texts,
};

const EYE: &str = "M1 12s4-7 11-7 11 7 11 7-4 7-11 7S1 12 1 12zM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z";

#[component]
pub(super) fn WhisperRow(reply: EphemeralReply) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let place = use_talk().place;
    let EphemeralReply { id, user, .. } = reply;
    let name = user.display_name.unwrap_or(user.username);
    let time = texts.date(reply.created_at, DateStyle::Time);
    let label = texts.fill(
        "chat:ephemeral.rowLabel",
        &[("author", &name), ("time", &time)],
    );
    rsx! {
        div {
            role: "article",
            "aria-label": label,
            class: "relative flex gap-4 px-5 py-[3px] mt-[1.0625rem] bg-accent-primary/[0.06] border-l-2 border-l-accent-primary/50",
            div { class: "w-10 flex-shrink-0 mt-0.5",
                Avatar {
                    picture: user.avatar,
                    name: name.clone(),
                    id: user.id.to_string(),
                    color: user.avatar_color,
                    size: 40,
                }
            }
            div { class: "flex-1 min-w-0",
                div { class: "flex items-baseline gap-2 mb-0.5",
                    span { class: "font-semibold text-[15px] leading-tight text-txt-primary", {name} }
                    BotBadge { class: "ml-1" }
                    span { class: "text-[11px] text-txt-tertiary leading-tight", {time} }
                }
                div { class: "text-txt-message text-[15px] leading-[1.5] break-words whitespace-pre-wrap", dir: "auto",
                    Rich { content: reply.content, place }
                }
                div { class: "flex items-center gap-1.5 mt-1 mb-1 text-[12px] text-txt-tertiary select-none",
                    Drawn { shape: EYE, size: 14 }
                    span { {texts.get("chat:ephemeral.onlyYou")} }
                    span { "aria-hidden": "true", "·" }
                    button {
                        r#type: "button",
                        class: "text-txt-link hover:underline focus:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary/60 rounded-sm",
                        onclick: move |_| {
                            desk.change(|world| {
                                world.dismiss_whisper(place, &id);
                                Vec::new()
                            });
                        },
                        {texts.get("chat:ephemeral.dismiss")}
                    }
                }
            }
        }
    }
}
