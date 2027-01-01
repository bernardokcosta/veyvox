//! How a form ends.

use dioxus::prelude::*;

use super::BACK;
use crate::{
    parts::{Drawn, Spinner},
    texts::use_texts,
    windows::Pinned,
};

const BUBBLE: &str = "glass-bubble rounded-full py-2 flex items-center pointer-events-auto";
const QUIET: &str =
    "px-3 py-1 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors touch:min-h-10";
const MAIN: &str = "px-3 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50 touch:min-h-10";

/// Saves or drops what was changed. Stays at the bottom of the page.
#[component]
pub(crate) fn SavePill(
    /// Without changes, only what else there is can be pressed.
    #[props(default = true)]
    is_changed: bool,
    is_busy: bool,
    #[props(default)] is_off: bool,
    onsave: Callback<()>,
    ondiscard: Callback<()>,
    /// What the button says that drops it.
    #[props(default, into)]
    discard: Option<String>,
    /// Why somebody should think before.
    #[props(!optional, default)]
    note: Option<Element>,
    /// What else can be done.
    #[props(default)]
    children: Option<Element>,
) -> Element {
    let texts = use_texts();
    let pill = rsx! {
        div { class: "{BUBBLE} px-4 gap-2 animate-slide-up",
            if is_changed {
                button {
                    r#type: "button",
                    class: "{QUIET}",
                    onclick: move |_| ondiscard.call(()),
                    {discard.unwrap_or_else(|| texts.get("spaces:settings.discardChanges"))}
                }
                button {
                    r#type: "button",
                    class: "{MAIN}",
                    disabled: is_busy || is_off,
                    onclick: move |_| onsave.call(()),
                    if is_busy {
                        {texts.get("common:states.saving")}
                    } else {
                        {texts.get("common:actions.save")}
                    }
                }
            }
            if let Some(children) = children {
                if is_changed {
                    div { class: "w-px h-5 bg-tint/10" }
                }
                {children}
            }
        }
    };
    rsx! {
        Pinned {
            if let Some(note) = note {
                div { class: "glass-bubble rounded-lg mt-3 mb-1 p-2 space-y-2 pointer-events-auto",
                    {note}
                    div { class: "flex justify-center", {pill} }
                }
            } else {
                {pill}
            }
        }
    }
}

/// Goes back to where this page was opened.
#[component]
pub(crate) fn BackButton(label: String, onpress: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "btn btn-small btn-quiet",
            onclick: move |_| onpress.call(()),
            Drawn { shape: BACK, size: 14 }
            {label}
        }
    }
}

/// Covers something that is on its way.
#[component]
pub(super) fn Covered() -> Element {
    rsx! {
        div { class: "absolute inset-0 bg-black/50 flex items-center justify-center text-white",
            Spinner { size: 20 }
        }
    }
}
