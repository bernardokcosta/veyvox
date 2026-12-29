//! How a form ends, and how one of several things is chosen in it.

use dioxus::prelude::*;

use super::BACK;
use crate::{
    parts::{Drawn, Radio, Spinner},
    texts::use_texts,
    windows::Pinned,
};

const BUBBLE: &str = "glass-bubble rounded-full py-2 flex items-center pointer-events-auto";
const QUIET: &str =
    "px-3 py-1 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors touch:min-h-10";
const MAIN: &str = "px-3 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50 touch:min-h-10";

/// The buttons at the end of a form.
#[component]
pub(crate) fn Actions(
    /// What the button says that does it.
    submit: String,
    #[props(default)] is_off: bool,
    onsubmit: Callback<()>,
    oncancel: Callback<()>,
    /// Before the others.
    #[props(default = rsx! {})]
    children: Element,
) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex justify-center pt-3 pb-1",
            div { class: "{BUBBLE} px-3 gap-3",
                {children}
                button {
                    r#type: "button",
                    class: "{QUIET}",
                    onclick: move |_| oncancel.call(()),
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    class: "{MAIN}",
                    disabled: is_off,
                    onclick: move |_| onsubmit.call(()),
                    {submit}
                }
            }
        }
    }
}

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
pub(crate) fn BackPill(label: String, onpress: Callback<()>) -> Element {
    rsx! {
        div { class: "flex pb-3",
            button {
                r#type: "button",
                class: "glass-bubble rounded-full px-3 py-1.5 flex items-center gap-1 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors touch:min-h-10",
                onclick: move |_| onpress.call(()),
                Drawn { shape: BACK, size: 16 }
                {label}
            }
        }
    }
}

/// One of several things, with what it means.
#[component]
pub(crate) fn ChoiceRow(
    label: String,
    hint: String,
    is_on: bool,
    #[props(default)] is_off: bool,
    /// Without room between the two texts.
    #[props(default)]
    is_dense: bool,
    onchoose: Callback<()>,
) -> Element {
    let color = match (is_on, is_off) {
        (true, _) => "bg-interactive-selected",
        (false, true) => "",
        (false, false) => "hover:bg-interactive-hover",
    };
    rsx! {
        button {
            r#type: "button",
            class: "w-full text-left flex items-start gap-3 p-2.5 rounded transition-colors {color}",
            class: if is_off { "cursor-default" },
            disabled: is_off,
            onclick: move |_| onchoose.call(()),
            Radio { is_on, class: "mt-0.5" }
            div {
                div { class: "text-sm font-medium text-txt-primary", {label} }
                div {
                    class: "text-xs text-txt-tertiary",
                    class: if !is_dense { "mt-0.5" },
                    {hint}
                }
            }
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
