use dioxus::prelude::*;

use super::{Above, Kind};
use crate::{
    layout::use_layout,
    parts::{Icon, shapes::CLOSE},
    texts::use_texts,
};

/// How wide a dialog is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Width {
    Narrow,
    #[default]
    Normal,
    Wide,
    Roomy,
    Wider,
}

impl Width {
    const fn class(self) -> &'static str {
        match self {
            Self::Narrow => "max-w-sm",
            Self::Normal => "max-w-md",
            Self::Wide => "max-w-lg",
            Self::Roomy => "max-w-xl",
            Self::Wider => "max-w-2xl",
        }
    }
}

/// Where a dialog is on a phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum OnPhone {
    /// At the lower edge, as high as what is in it.
    #[default]
    Sheet,
    /// Everywhere.
    Full,
}

impl OnPhone {
    /// Of the whole layer, and of the dialog itself.
    const fn classes(self) -> (&'static str, &'static str) {
        match self {
            Self::Sheet => (
                "items-end",
                "relative w-full max-h-[calc(85*var(--app-vh))] flex flex-col glass-modal rounded-t-2xl animate-slide-up",
            ),
            Self::Full => ("", "relative w-full h-full flex flex-col bg-surface-base"),
        }
    }

    const fn style(self) -> &'static str {
        match self {
            Self::Sheet => "padding-bottom:var(--safe-bottom)",
            Self::Full => "padding-top:var(--safe-top);padding-bottom:var(--safe-bottom)",
        }
    }
}

/// A question or a form in the middle of the window. Nothing else can be used meanwhile.
#[component]
pub(crate) fn Dialog(
    #[props(default, into)] title: Option<String>,
    #[props(default)] width: Width,
    #[props(default)] on_phone: OnPhone,
    /// What is in it scrolls by itself, and has the look of the settings.
    #[props(default)]
    is_bare: bool,
    onclose: Callback<()>,
    children: Element,
) -> Element {
    let texts = use_texts();
    let is_pocket = use_layout().is_pocket();
    let name = title.clone();
    let (place, look) = if is_pocket {
        let (place, look) = on_phone.classes();
        (place, look.to_owned())
    } else {
        let corners = if is_bare { "rounded-xl" } else { "rounded-lg" };
        let look = format!(
            "relative {} w-full mx-4 max-h-[calc(100vh-2rem-var(--titlebar-inset))] flex flex-col glass-modal {corners} animate-slide-up",
            width.class()
        );
        ("items-center", look)
    };
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: onclose,
            div {
                class: "fixed inset-0 z-[200] flex justify-center animate-fade-in {place}",
                // The keyboard of a phone covers nothing of it.
                style: "bottom:var(--keyboard)",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| onclose.call(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": name,
                    class: "{look}",
                    style: if is_pocket { on_phone.style() },
                    if let Some(title) = title {
                        div { class: "flex items-center justify-between px-4 pt-4 flex-shrink-0",
                            h2 { class: "text-xl font-bold text-txt-primary min-w-0", {title} }
                            button {
                                r#type: "button",
                                class: "text-txt-tertiary hover:text-txt-primary transition-colors p-1 touch-hit",
                                "aria-label": texts.get("common:actions.close"),
                                onclick: move |_| onclose.call(()),
                                Icon { shape: CLOSE }
                            }
                        }
                    }
                    div {
                        class: "flex-1 min-h-0",
                        class: if is_bare { "flex flex-col" } else { "p-4 overflow-y-auto scrollbar-thin" },
                        {children}
                    }
                }
            }
        }
    }
}

/// How much is at stake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Danger {
    /// It cannot be undone.
    #[default]
    High,
    /// It has consequences.
    Some,
    None,
}

impl Danger {
    const fn class(self) -> &'static str {
        match self {
            Self::High => "bg-accent-rose hover:bg-accent-rose/80",
            Self::Some => "bg-accent-amber hover:bg-accent-amber/80",
            Self::None => "bg-accent-primary hover:bg-accent-primary-hover",
        }
    }
}

/// Asks once more before something is done.
#[component]
pub(crate) fn Confirm(
    title: String,
    /// What the button says that does it.
    #[props(default, into)]
    label: Option<String>,
    #[props(default)] danger: Danger,
    #[props(default)] is_busy: bool,
    onconfirm: Callback<()>,
    onclose: Callback<()>,
    /// What happens then.
    children: Element,
) -> Element {
    let texts = use_texts();
    let name = title.clone();
    let close = use_callback(move |()| {
        if !is_busy {
            onclose.call(());
        }
    });
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: close,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| close.call(()),
                }
                div {
                    role: "alertdialog",
                    "aria-modal": "true",
                    "aria-label": name,
                    class: "relative max-w-[440px] w-full mx-4 glass-modal rounded-xl animate-slide-up p-5",
                    h3 { class: "text-lg font-semibold text-txt-primary mb-2", {title} }
                    div { class: "text-sm text-txt-secondary mb-5 leading-relaxed", {children} }
                    div { class: "flex gap-3",
                        button {
                            r#type: "button",
                            class: "flex-1 py-2.5 text-sm font-medium text-txt-secondary bg-interactive-hover hover:bg-interactive-selected rounded-lg transition-colors disabled:opacity-50 touch:min-h-10",
                            disabled: is_busy,
                            onclick: move |_| close.call(()),
                            {texts.get("common:actions.cancel")}
                        }
                        button {
                            r#type: "button",
                            class: "flex-1 py-2.5 {danger.class()} text-white text-sm font-medium rounded-lg transition-colors disabled:opacity-50 touch:min-h-10",
                            disabled: is_busy,
                            onclick: move |_| onconfirm.call(()),
                            if is_busy {
                                {texts.get("common:states.pleaseWait")}
                            } else {
                                {label.unwrap_or_else(|| texts.get("common:actions.confirm"))}
                            }
                        }
                    }
                }
            }
        }
    }
}
