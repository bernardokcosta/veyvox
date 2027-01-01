//! One of a few things, each with a picture.

use dioxus::prelude::*;

use crate::parts::{Drawn, Group};

/// Something to choose.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Choosable<T: 'static> {
    pub(crate) id: T,
    pub(crate) label: String,
    /// Made of lines.
    pub(crate) shape: &'static str,
    /// What it means.
    pub(crate) hint: String,
}

/// Tiles next to each other, and below them what the chosen one means.
#[component]
pub(crate) fn Tiles<T: Copy + PartialEq + 'static>(
    title: String,
    choices: Vec<Choosable<T>>,
    chosen: T,
    #[props(default)] is_off: bool,
    onchoose: Callback<T>,
) -> Element {
    let columns = if choices.len() == 2 {
        "grid-cols-2"
    } else {
        "grid-cols-3"
    };
    let hint = choices.iter().find(|choice| choice.id == chosen);
    let hint = hint.map(|choice| choice.hint.clone());
    rsx! {
        Group { title: title.clone(),
            div {
                role: "radiogroup",
                "aria-label": title,
                class: "grid {columns} gap-2",
                for choice in choices {
                    button {
                        key: "{choice.label}",
                        r#type: "button",
                        role: "radio",
                        "aria-checked": "{chosen == choice.id}",
                        class: "choice",
                        class: if chosen == choice.id { "choice-on" } else { "choice-off" },
                        disabled: is_off,
                        onclick: move |_| onchoose.call(choice.id),
                        Drawn { shape: choice.shape, size: 20, line: 1.6 }
                        {choice.label}
                    }
                }
            }
            p { "aria-live": "polite", class: "text-xs text-txt-tertiary mt-2.5", {hint} }
        }
    }
}

/// Changes between the forms of one window.
#[component]
pub(crate) fn Ways<T: Copy + PartialEq + 'static>(
    /// With what they are called, and their pictures.
    ways: Vec<(T, String, &'static str)>,
    chosen: T,
    onchoose: Callback<T>,
) -> Element {
    rsx! {
        div { class: "px-4 pt-3 flex-shrink-0",
            div { class: "panel p-1 grid grid-cols-2 gap-1",
                for (own , label , shape) in ways {
                    button {
                        key: "{label}",
                        r#type: "button",
                        class: "page-tab min-w-0",
                        class: if chosen == own { "page-tab-on" } else { "page-tab-off" },
                        "aria-pressed": "{chosen == own}",
                        onclick: move |_| onchoose.call(own),
                        Drawn { shape, size: 16 }
                        span { class: "truncate", {label} }
                    }
                }
            }
        }
    }
}
