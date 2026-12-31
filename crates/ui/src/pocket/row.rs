use dioxus::prelude::*;

use super::shapes;
use crate::parts::{Drawn, shortened};

/// Rows that belong together, in a box under their name.
#[component]
pub(super) fn Rows(#[props(default, into)] title: Option<String>, children: Element) -> Element {
    rsx! {
        div { class: "px-4 mb-5",
            if let Some(title) = title {
                div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider px-1 mb-1.5",
                    {title}
                }
            }
            div { class: "card overflow-hidden", {children} }
        }
    }
}

/// Something in a list that leads to another screen.
#[component]
pub(super) fn Row(
    shape: &'static str,
    label: String,
    /// Whether something is waiting there.
    #[props(default)]
    has_news: bool,
    /// How many wait there for an answer.
    #[props(default)]
    waiting: u32,
    onopen: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-3 px-3.5 py-2.5 min-h-[52px] hover:bg-interactive-hover text-left transition-colors",
            onclick: move |_| onopen.call(()),
            div { class: "w-8 h-8 rounded-lg bg-accent-primary/15 text-accent-primary flex items-center justify-center flex-shrink-0",
                Drawn { shape, size: 18, line: 1.6 }
            }
            span { class: "text-sm text-txt-primary flex-1 min-w-0", {label} }
            if waiting > 0 {
                span { class: "min-w-[20px] px-1.5 py-1 rounded-full bg-notification text-surface-base text-[11px] font-bold leading-none text-center flex-shrink-0",
                    {shortened(waiting)}
                }
            }
            if has_news {
                span { class: "w-1.5 h-1.5 rounded-full bg-accent-amber flex-shrink-0" }
            }
            Drawn { shape: shapes::OPEN, size: 16, class: "text-txt-tertiary flex-shrink-0" }
        }
    }
}
