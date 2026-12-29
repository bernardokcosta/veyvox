use dioxus::prelude::*;

use super::{shapes, use_pocket};
use crate::{parts::Drawn, texts::use_texts};

/// The top of a screen: how to go back, what it is called, and what can be done there.
#[component]
pub(crate) fn Header(
    title: String,
    /// The buttons at the right.
    #[props(default = VNode::empty())]
    children: Element,
) -> Element {
    rsx! {
        header { class: "h-12 flex items-center gap-2 px-3 border-b border-border-soft bg-surface-base flex-shrink-0",
            BackButton {}
            h1 { class: "text-sm font-semibold text-txt-primary flex-1 truncate", {title} }
            {children}
        }
    }
}

#[component]
pub(super) fn BackButton() -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    rsx! {
        button {
            r#type: "button",
            class: "w-8 h-8 touch:w-10 touch:h-10 flex-shrink-0 flex items-center justify-center text-txt-secondary hover:text-txt-primary",
            "aria-label": texts.get("common:actions.back"),
            onclick: move |_| {
                pocket.back();
            },
            Drawn { shape: shapes::BACK, size: 20 }
        }
    }
}
