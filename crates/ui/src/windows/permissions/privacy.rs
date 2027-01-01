use dioxus::prelude::*;

use crate::parts::{Icon, SwitchRow, shapes::LOCK};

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
        div { class: "card p-4 space-y-3",
            SwitchRow {
                label,
                hint: description,
                is_on: is_private,
                is_off_limits: is_busy,
                onchange,
            }
            if is_private {
                div { class: "panel flex items-start gap-2 text-xs text-txt-tertiary",
                    Icon {
                        shape: LOCK,
                        size: 16,
                        class: "flex-shrink-0 text-txt-secondary",
                    }
                    span { {note} }
                }
            }
        }
    }
}
