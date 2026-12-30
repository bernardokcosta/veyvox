use dioxus::prelude::*;

use super::shapes;
use crate::parts::Drawn;

/// Something in a list that leads to another screen.
#[component]
pub(super) fn Row(
    shape: &'static str,
    label: String,
    /// Whether something is waiting there.
    #[props(default)]
    has_news: bool,
    onopen: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-3 px-4 py-3.5 hover:bg-interactive-hover text-left transition-colors",
            onclick: move |_| onopen.call(()),
            Drawn {
                shape,
                size: 20,
                line: 1.5,
                class: "text-txt-secondary flex-shrink-0",
            }
            span { class: "text-sm text-txt-primary flex-1 min-w-0", {label} }
            if has_news {
                span { class: "w-1.5 h-1.5 rounded-full bg-accent-amber flex-shrink-0" }
            }
            Drawn { shape: shapes::OPEN, size: 16, class: "text-txt-tertiary flex-shrink-0" }
        }
    }
}
