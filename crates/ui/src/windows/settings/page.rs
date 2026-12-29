//! What the pages for the account and for this device have in common.

use dioxus::prelude::*;

use crate::parts::Toggle;

/// A page under its name.
#[component]
pub(super) fn Page(title: String, children: Element) -> Element {
    rsx! {
        div { class: "space-y-5",
            h2 { class: "text-lg font-semibold text-txt-primary mb-6", {title} }
            {children}
        }
    }
}

/// Something that is on or off, with a sentence about it. It is in the middle of both.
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
        div { class: "flex items-center justify-between py-1",
            div { class: "flex-1 min-w-0 mr-4",
                div { class: "text-sm {color}", {label.clone()} }
                div { class: "text-xs text-txt-tertiary mt-0.5", {hint} }
            }
            Toggle { is_on, is_off_limits, name: label, onchange }
        }
    }
}
