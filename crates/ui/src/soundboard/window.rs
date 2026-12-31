//! All sounds of the call's space, in a window.

use dioxus::prelude::*;
use veyvox_call::session::Connection;

use super::{button::use_hall, library::SoundLibrary};
use crate::{
    calls::use_call,
    layers::{Above, Kind, Sheet},
    layout::use_layout,
    parts::{Icon, shapes},
    texts::use_texts,
};

#[component]
pub(crate) fn SoundboardWindow(onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let is_connected = use_call(|session| session.connection() == Connection::Connected);
    let hall = use_hall().filter(|_| is_connected);
    let first = use_hook(|| hall);
    // It belongs to the call in which it was opened.
    use_effect(use_reactive!(|hall| {
        if hall.is_none() || hall != first {
            onclose.call(());
        }
    }));
    let Some(hall) = hall else {
        return rsx! {};
    };
    if use_layout().is_pocket() {
        return rsx! {
            Sheet {
                name: texts.get("voice:soundboard.title"),
                class: "glass-modal",
                onclose,
                top: rsx! {
                    div { class: "px-4 pt-2 pb-3",
                        h2 { class: "text-xl font-semibold text-txt-primary", {texts.get("voice:soundboard.title")} }
                        p { class: "mt-0.5 text-sm text-txt-tertiary", {texts.get("voice:soundboard.description")} }
                    }
                },
                div { class: "h-[calc(75*var(--app-vh))] px-4 pb-4 flex flex-col",
                    SoundLibrary { space: hall.space, hall }
                }
            }
        };
    }
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: onclose,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| onclose.call(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": texts.get("voice:soundboard.title"),
                    // As high for every view, so that a search does not change its size.
                    class: "relative max-w-5xl w-full mx-4 p-4 h-[calc(100vh-2rem-var(--titlebar-inset))] max-h-[792px] flex flex-col glass-modal rounded-lg animate-slide-up",
                    div { class: "flex justify-between items-start mb-3 gap-3",
                        div { class: "min-w-0",
                            h2 { class: "text-xl font-semibold text-txt-primary", {texts.get("voice:soundboard.title")} }
                            p { class: "mt-0.5 text-sm text-txt-tertiary", {texts.get("voice:soundboard.description")} }
                        }
                        button {
                            r#type: "button",
                            "aria-label": texts.get("common:actions.close"),
                            class: "w-9 h-9 shrink-0 rounded-full flex items-center justify-center text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover transition-colors touch:w-10 touch:h-10",
                            onclick: move |_| onclose.call(()),
                            Icon { shape: shapes::CLOSE, size: 18 }
                        }
                    }
                    SoundLibrary { space: hall.space, hall }
                }
            }
        }
    }
}
