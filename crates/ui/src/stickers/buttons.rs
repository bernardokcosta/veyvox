use dioxus::prelude::*;

use super::NameField;
use crate::{parts::Drawn, texts::use_texts};

pub(crate) const CROSS: &str = "m6 6 12 12M6 18 18 6";
pub(crate) const PLUS: &str = "M12 5v14M5 12h14";
pub(crate) const PENCIL: &str = "M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5ZM15 5l4 4";
/// A frame with a landscape and a sun in it.
pub(crate) const PICTURE: &str = "M8 3h8a5 5 0 0 1 5 5v8a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5V8a5 5 0 0 1 5-5zM3 16l5-5 5 5 3-3 5 5M14 8.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0";
pub(crate) const HEART: &str = "M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z";
const LOUPE: &str = "M3 11a8 8 0 1 0 16 0a8 8 0 1 0-16 0M21 21l-4.35-4.35";
const CLEAR: &str = "M18 6 6 18M6 6l12 12";
/// More of a search is not needed to find a name.
const LONGEST_SEARCH: usize = 100;

/// Leaves a form.
#[component]
pub(crate) fn CloseButton(
    name: String,
    #[props(default)] is_off: bool,
    onclick: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            disabled: is_off,
            class: "sticker-icon-button",
            "aria-label": "{name}",
            onclick: move |_| {
                if !is_off {
                    onclick.call(());
                }
            },
            Drawn { shape: CROSS, size: 18, line: 1.7 }
        }
    }
}

/// The glass in front of a search.
#[component]
pub(crate) fn Loupe(size: u32, class: String) -> Element {
    rsx! {
        Drawn { shape: LOUPE, size, class }
    }
}

/// Looks for stickers by their name.
#[component]
pub(crate) fn Search(words: Signal<String>) -> Element {
    let texts = use_texts();
    let mut words = words;
    rsx! {
        div { class: "relative mx-4 mb-3 flex shrink-0 items-center",
            Loupe { size: 14, class: "pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-txt-tertiary" }
            NameField {
                value: words(),
                most: LONGEST_SEARCH,
                label: texts.get("chat:stickers.search"),
                class: "input-search w-full pl-8 pr-8 text-xs",
                onchange: move |text| words.set(text),
            }
            if !words.read().is_empty() {
                button {
                    r#type: "button",
                    "aria-label": texts.get("common:actions.clear"),
                    class: "absolute right-1.5 flex h-6 w-6 items-center justify-center rounded-md text-txt-tertiary hover:bg-interactive-hover hover:text-txt-primary touch-hit",
                    onclick: move |_| words.set(String::new()),
                    Drawn { shape: CLEAR, size: 12 }
                }
            }
        }
    }
}
