use dioxus::prelude::*;
use veyvox_client::world::outbox::UploadId;

use super::{State, Transfer, use_transfers};
use crate::{parts::Icon, texts::use_texts};

/// In a box of 10.
const PAUSED: &str = "M2.5 1.5h1a.5.5 0 0 1 .5.5v6a.5.5 0 0 1-.5.5h-1A.5.5 0 0 1 2 8V2a.5.5 0 0 1 .5-.5ZM6.5 1.5h1a.5.5 0 0 1 .5.5v6a.5.5 0 0 1-.5.5h-1A.5.5 0 0 1 6 8V2a.5.5 0 0 1 .5-.5Z";
const PLAY: &str = "M7 4.5v15l12-7.5z";
const PAUSE: &str = "M6.5 5h4v14h-4zM13.5 5h4v14h-4z";
const CROSS: &str = "M18.4 4L12 10.4L5.6 4L4 5.6L10.4 12L4 18.4L5.6 20L12 13.6L18.4 20L20 18.4L13.6 12L20 5.6L18.4 4Z";

/// How far a file for a message is, over the whole box it is in, which clips it.
#[component]
pub(crate) fn Progress(transfer: Transfer, onabort: Callback<UploadId>) -> Element {
    let texts = use_texts();
    let transfers = use_transfers();
    let percent = texts.percent(transfer.percent());
    let ring = if transfer.state == State::Paused {
        "rgba(180,180,190,.5)"
    } else {
        "rgba(180,220,200,.85)"
    };
    let hint = match &transfer.state {
        State::Failed(reason) => Some(reason.text(transfer.way, texts)),
        State::Paused => {
            let values: [(&str, &dyn std::fmt::Display); 1] = [("percent", &percent)];
            Some(texts.fill("chat:attachment.progress.pausedTitle", &values))
        }
        _ => None,
    };
    let is_failed = matches!(transfer.state, State::Failed(_));
    let ring = (!is_failed).then(|| {
        let at = transfer.percent();
        format!("background:conic-gradient({ring} {at}%, rgba(255,255,255,.15) {at}%)")
    });
    let id = transfer.id;
    rsx! {
        div {
            class: "absolute inset-0 flex flex-col items-center justify-center gap-2 backdrop-blur-[2px]",
            class: if is_failed { "bg-accent-rose/20" } else { "bg-black/50" },
            div {
                class: "w-9 h-9 rounded-full flex items-center justify-center",
                class: if is_failed { "bg-accent-rose/30" },
                style: ring,
                title: hint,
                div { class: "w-7 h-7 rounded-full bg-surface-overlay text-[10px] text-txt-primary flex items-center justify-center font-medium",
                    match transfer.state {
                        State::Paused => rsx! {
                            Icon { shape: PAUSED, size: 10, of: 10 }
                        },
                        State::Failed(_) => rsx! { "!" },
                        _ => rsx! {
                            {percent}
                        },
                    }
                }
            }
            div { class: "text-[10px] text-txt-primary text-center leading-tight px-1",
                div { class: "truncate max-w-[120px]", {transfer.name.clone()} }
                div { class: "opacity-60",
                    {texts.bytes(transfer.moved)}
                    " / "
                    {texts.bytes(transfer.size)}
                }
            }
            if !matches!(transfer.state, State::Done | State::Aborted) {
                div { class: "absolute top-1 right-1 flex gap-1",
                    if transfer.state == State::Paused || is_failed {
                        Chip {
                            shape: PLAY,
                            name: texts.get(if is_failed { "common:actions.retry" } else { "common:actions.resume" }),
                            onclick: move |()| transfers.resume(id),
                        }
                    }
                    if transfer.state == State::Active {
                        Chip {
                            shape: PAUSE,
                            name: texts.get("common:actions.pause"),
                            onclick: move |()| transfers.pause(id),
                        }
                    }
                    Chip {
                        shape: CROSS,
                        name: texts.get("common:actions.abort"),
                        onclick: move |()| onabort.call(id),
                    }
                }
            }
        }
    }
}

#[component]
fn Chip(shape: &'static str, name: String, onclick: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "bg-black/60 hover:bg-black/80 text-white w-5 h-5 rounded flex items-center justify-center touch:w-9 touch:h-9",
            "aria-label": "{name}",
            title: "{name}",
            onclick: move |_| onclick.call(()),
            Icon { shape, size: 10 }
        }
    }
}
