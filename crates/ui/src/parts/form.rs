//! What the pages of settings are made of.

use dioxus::prelude::*;

use super::Toggle;
use crate::{texts::use_texts, windows::Pinned};

/// Some settings that belong together, in a box under their name.
#[component]
pub(crate) fn Group(title: String, children: Element) -> Element {
    rsx! {
        div {
            div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5",
                {title}
            }
            div { class: "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5", {children} }
        }
    }
}

/// Something that is on or off, with what it is on the left.
#[component]
pub(crate) fn SwitchRow(
    label: String,
    #[props(default, into)] hint: Option<String>,
    is_on: bool,
    #[props(default)] is_off_limits: bool,
    onchange: Callback<bool>,
) -> Element {
    rsx! {
        div { class: "flex items-start justify-between gap-3",
            div { class: "min-w-0",
                div { class: "text-sm text-txt-primary", {label.clone()} }
                if let Some(hint) = hint {
                    p { class: "text-xs text-txt-tertiary mt-0.5", {hint} }
                }
            }
            Toggle { is_on, is_off_limits, name: label, onchange }
        }
    }
}

/// One of several things, of which one is chosen.
#[component]
pub(crate) fn Radio(is_on: bool, #[props(default)] class: String) -> Element {
    rsx! {
        span {
            role: "radio",
            "aria-checked": "{is_on}",
            class: "w-[13px] h-[13px] rounded-full border tick flex items-center justify-center flex-shrink-0 {class}",
            class: if is_on { "tick-on" },
            if is_on {
                span { class: "w-[7px] h-[7px] rounded-full bg-accent-primary" }
            }
        }
    }
}

/// Something was changed and not saved yet. Stays at the bottom of the page.
#[component]
pub(crate) fn SaveBar(
    is_busy: bool,
    #[props(default)] is_off_limits: bool,
    onsave: Callback<()>,
    onreset: Callback<()>,
) -> Element {
    let texts = use_texts();
    rsx! {
        Pinned {
            div { class: "glass-bubble rounded-full px-4 py-2 flex items-center gap-2 animate-slide-up pointer-events-auto",
                button {
                    r#type: "button",
                    class: "px-3 py-1 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors touch:min-h-10",
                    onclick: move |_| onreset.call(()),
                    {texts.get("common:actions.reset")}
                }
                button {
                    r#type: "button",
                    class: "px-3 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50 touch:min-h-10",
                    disabled: is_busy || is_off_limits,
                    onclick: move |_| onsave.call(()),
                    if is_busy {
                        {texts.get("common:states.saving")}
                    } else {
                        {texts.get("common:actions.save")}
                    }
                }
            }
        }
    }
}
