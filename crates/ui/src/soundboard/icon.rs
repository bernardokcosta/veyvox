//! The emoji of a sound, which opens all others.

use dioxus::prelude::*;

use crate::{
    layers::{Handle, use_layers},
    pick::OneEmoji,
    texts::use_texts,
};

#[component]
pub(super) fn IconField(
    emoji: String,
    is_off_limits: bool,
    #[props(default)] is_small: bool,
    onchange: Callback<String>,
) -> Element {
    let texts = use_texts();
    let layers = use_layers();
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let size = if is_small {
        "w-11 h-11 rounded-lg text-2xl"
    } else {
        "w-14 h-14 rounded-xl text-3xl"
    };
    rsx! {
        button {
            r#type: "button",
            disabled: is_off_limits,
            "aria-haspopup": "dialog",
            "aria-expanded": "{open.read().is_some()}",
            title: texts.get("voice:soundboard.emoji"),
            class: "{size} shrink-0 flex items-center justify-center bg-surface-input border border-tint/[0.06] shadow-input leading-none overflow-hidden transition-colors enabled:hover:border-accent-primary/40 disabled:opacity-40",
            onmounted: move |event| button.set(Some(Handle(event.data()))),
            onmousedown: move |event| {
                event.stop_propagation();
                layers.press_opener(button.peek().as_ref());
            },
            onclick: move |_| {
                let next = button().filter(|_| open.peek().is_none());
                open.set(next);
            },
            span { "aria-hidden": "true", {emoji} }
        }
        if let Some(at) = open() {
            OneEmoji {
                at,
                name: texts.get("voice:soundboard.emoji"),
                onpick: move |emoji| {
                    open.set(None);
                    onchange.call(emoji);
                },
                onclose: move |()| open.set(None),
            }
        }
    }
}
