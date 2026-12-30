use dioxus::prelude::*;

use crate::parts::{Icon, Toggle, shapes::LOCK};

/// Whether everybody sees a channel or a category. That is one permission of everybody.
#[component]
pub(crate) fn Privacy(
    label: String,
    description: String,
    /// What follows from it being private.
    note: String,
    is_private: bool,
    /// It is not known yet, or being saved.
    is_busy: bool,
    onchange: Callback<bool>,
) -> Element {
    rsx! {
        div { class: "pt-2 border-t border-border-soft",
            div { class: "flex items-center justify-between",
                div {
                    div { class: "text-sm font-medium text-txt-primary", {label.clone()} }
                    div { class: "text-xs text-txt-tertiary mt-0.5", {description} }
                }
                div { class: "flex-shrink-0 ml-4",
                    Toggle {
                        is_on: is_private,
                        is_off_limits: is_busy,
                        name: label,
                        onchange,
                    }
                }
            }
        }
        if is_private {
            div { class: "flex items-start gap-2 p-2 bg-surface-input/50 rounded text-xs text-txt-tertiary",
                Icon {
                    shape: LOCK,
                    size: 16,
                    class: "flex-shrink-0 mt-0.5 text-txt-secondary",
                }
                span { {note} }
            }
        }
    }
}
