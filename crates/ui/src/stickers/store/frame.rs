use dioxus::prelude::*;

use crate::{
    layers::{Above, Kind},
    parts::Drawn,
    stickers::CROSS,
    texts::use_texts,
};

/// A window in the middle, as large as what is in it says.
#[component]
pub(super) fn Frame(
    name: String,
    class: &'static str,
    /// It waits for something, and cannot be left.
    #[props(default)]
    is_busy: bool,
    onclose: Callback<()>,
    children: Element,
) -> Element {
    let close = use_callback(move |()| {
        if !is_busy {
            onclose.call(());
        }
    });
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: close,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| close.call(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": "{name}",
                    class: "relative w-full mx-4 glass-modal rounded-xl shadow-2xl flex flex-col animate-slide-up {class}",
                    {children}
                }
            }
        }
    }
}

/// Closes a window.
#[component]
pub(super) fn Leave(
    #[props(default = 18)] size: u32,
    #[props(default)] is_off: bool,
    onclick: Callback<()>,
) -> Element {
    let texts = use_texts();
    rsx! {
        button {
            r#type: "button",
            disabled: is_off,
            "aria-label": texts.get("common:actions.close"),
            class: "p-1.5 rounded-lg text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover transition-colors touch-hit",
            onclick: move |_| {
                if !is_off {
                    onclick.call(());
                }
            },
            Drawn { shape: CROSS, size }
        }
    }
}
