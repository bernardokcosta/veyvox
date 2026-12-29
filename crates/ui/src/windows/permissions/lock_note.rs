use dioxus::prelude::*;

use crate::parts::{Icon, shapes::LOCK};

/// Why something cannot be changed.
#[component]
pub(crate) fn LockNote(children: Element) -> Element {
    rsx! {
        div { class: "flex items-start gap-2 px-3 py-2 rounded-lg bg-tint/[0.03] text-[13px] text-txt-secondary",
            Icon {
                shape: LOCK,
                size: 14,
                class: "flex-shrink-0 mt-[3px] text-txt-tertiary",
            }
            div { {children} }
        }
    }
}

/// Stands next to a permission that nobody can give who does not have it.
#[component]
pub(super) fn UnheldLock(title: String) -> Element {
    rsx! {
        span { title,
            Icon { shape: LOCK, size: 12, class: "text-txt-tertiary" }
        }
    }
}
