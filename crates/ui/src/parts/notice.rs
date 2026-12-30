use dioxus::prelude::*;

/// What went wrong, above a form.
#[component]
pub(crate) fn Problem(text: String) -> Element {
    rsx! {
        div {
            role: "alert",
            class: "mb-4 p-3 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-sm",
            {text}
        }
    }
}

/// Why somebody has to wait before they try again.
#[component]
pub(crate) fn Waiting(title: String, text: String) -> Element {
    rsx! {
        div { class: "mb-4 p-3 bg-accent-amber/10 border border-accent-amber/30 rounded text-sm",
            p { class: "font-medium text-accent-amber", {title} }
            p { class: "text-txt-secondary mt-0.5", {text} }
        }
    }
}
