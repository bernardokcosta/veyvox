//! What the pages for the account and for this device have in common.

use dioxus::prelude::*;

use crate::parts::Toggle;

/// What a page is called, and what it is about.
#[component]
pub(super) fn Title(title: String, #[props(default, into)] hint: Option<String>) -> Element {
    rsx! {
        div {
            h2 { class: "text-lg font-semibold text-txt-primary", {title} }
            if let Some(hint) = hint {
                p { class: "text-xs text-txt-tertiary mt-1", {hint} }
            }
        }
    }
}

/// A page under its name.
#[component]
pub(super) fn Page(
    title: String,
    #[props(default, into)] hint: Option<String>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "space-y-5",
            Title { title, hint }
            {children}
        }
    }
}

/// Something that is on or off, with a sentence about it.
#[component]
pub(super) fn Switch(
    label: String,
    hint: String,
    is_on: bool,
    #[props(default)] is_off_limits: bool,
    onchange: Callback<bool>,
) -> Element {
    let color = if is_off_limits && !is_on {
        "text-txt-tertiary"
    } else {
        "text-txt-primary"
    };
    rsx! {
        div { class: "flex items-start justify-between gap-4",
            div { class: "flex-1 min-w-0",
                div { class: "text-sm {color}", {label.clone()} }
                div { class: "text-xs text-txt-tertiary mt-0.5", {hint} }
            }
            Toggle { is_on, is_off_limits, name: label, onchange }
        }
    }
}
