use dioxus::prelude::*;

use crate::layout::use_layout;

/// What is in a bare dialog: what there is to fill in, and the buttons, which stay while the rest
/// is scrolled.
#[component]
pub(crate) fn Pane(
    /// One that is not keeps what was written in it.
    #[props(default = true)]
    is_shown: bool,
    buttons: Element,
    children: Element,
) -> Element {
    let is_pocket = use_layout().is_pocket();
    rsx! {
        div { class: if is_shown { "flex flex-col flex-1 min-h-0" } else { "hidden" },
            div { class: "form-page p-4 space-y-4 overflow-y-auto scrollbar-thin flex-1 min-h-0",
                {children}
            }
            div {
                class: "flex gap-2 px-4 py-3 border-t border-tint/[0.06] flex-shrink-0",
                class: if is_pocket { "[&>*]:flex-1" } else { "justify-end" },
                {buttons}
            }
        }
    }
}
