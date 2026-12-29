use dioxus::prelude::*;
use veyvox_locale::Piece;

/// A text with words that stand out.
#[component]
pub(crate) fn Rich(
    pieces: Vec<Piece>,
    #[props(default = "font-bold".to_owned())] strong: String,
) -> Element {
    rsx! {
        for (index , piece) in pieces.into_iter().enumerate() {
            match piece {
                Piece::Text(text) => rsx! {
                    span { key: "{index}", {text} }
                },
                Piece::Tagged(_, text) => rsx! {
                    span { key: "{index}", class: "{strong}", {text} }
                },
                Piece::Break => rsx! {
                    br { key: "{index}" }
                },
            }
        }
    }
}

/// What went wrong, between the parts of a window.
#[component]
pub(crate) fn Failed(text: String) -> Element {
    rsx! {
        div {
            role: "alert",
            class: "p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-sm",
            {text}
        }
    }
}

/// The name of a field, above it.
#[component]
pub(crate) fn Label(text: String) -> Element {
    rsx! {
        div { class: "block text-xs font-bold text-txt-secondary uppercase mb-2", {text} }
    }
}

/// The name of a page, or of a large part of it.
#[component]
pub(crate) fn PageTitle(text: String) -> Element {
    rsx! {
        h2 { class: "text-lg font-semibold text-txt-primary", {text} }
    }
}

/// The name of a field on a page.
#[component]
pub(crate) fn FieldLabel(text: String) -> Element {
    rsx! {
        div { class: "block text-xs text-txt-secondary mb-1.5", {text} }
    }
}

/// The name of a part of a page.
#[component]
pub(crate) fn SmallTitle(
    text: String,
    #[props(default = "mb-1.5")] gap: &'static str,
) -> Element {
    rsx! {
        div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider {gap}",
            {text}
        }
    }
}
