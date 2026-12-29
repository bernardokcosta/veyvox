use dioxus::prelude::*;

use crate::parts::Icon;

const CROWN: &str = "M2.5 7.5l4.8 3.9L12 4l4.7 7.4 4.8-3.9-2 11H4.5l-2-11zM5 20.5h14V22H5v-1.5z";

/// Beside whoever owns something.
#[component]
pub(crate) fn Crown(
    /// What the owner is called.
    name: String,
    #[props(default)] is_faint: bool,
) -> Element {
    rsx! {
        span {
            role: "img",
            "aria-label": "{name}",
            title: "{name}",
            class: "inline-flex shrink-0 text-accent-amber",
            class: if is_faint { "opacity-faint" },
            Icon { shape: CROWN, size: 14 }
        }
    }
}
