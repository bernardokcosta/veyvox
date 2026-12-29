//! Hides the own tiles, only here.

use dioxus::prelude::*;
use veyvox_call::session::Session;

use super::{
    super::{use_call, use_phone},
    watchers::EYE,
};
use crate::{
    layers::{Align, At, Floating, Handle, Side, use_layers},
    parts::Icon,
    texts::use_texts,
};

const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";

/// `onopen` hears whether the menu is there: the bar stays with it.
#[component]
pub(super) fn OwnViewButton(class: String, active: String, onopen: Callback<bool>) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let layers = use_layers();
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let is_sharing = use_call(Session::is_sharing);
    let choices = phone.choices();
    let (view, is_remembered) = {
        let choices = choices.read();
        (choices.own_view, choices.remembers_own_view)
    };
    // A choice about a share that is not there hides nothing.
    let hides_something = view.hides_tile || view.hides_screen && is_sharing;
    let mut show = move |next: Option<Handle>| {
        onopen.call(next.is_some());
        open.set(next);
    };
    rsx! {
        button {
            r#type: "button",
            class: if hides_something { active } else { class },
            title: texts.get("voice:ownView.title"),
            "aria-haspopup": "dialog",
            "aria-expanded": "{open.read().is_some()}",
            onmounted: move |event| button.set(Some(Handle(event.data()))),
            onmousedown: move |event| {
                event.stop_propagation();
                layers.press_opener(button.peek().as_ref());
            },
            onclick: move |_| {
                let next = button().filter(|_| open.peek().is_none());
                show(next);
            },
            svg {
                width: "20",
                height: "20",
                view_box: "0 0 24 24",
                fill: "currentColor",
                "aria-hidden": "true",
                path { d: EYE }
                if hides_something {
                    path {
                        d: "M3 3L21 21",
                        stroke: "currentColor",
                        stroke_width: "2.5",
                        stroke_linecap: "round",
                    }
                }
            }
        }
        if let Some(at) = open() {
            Floating {
                at: At::Element(at),
                side: Side::Above,
                align: Align::Center,
                gap: 12.0,
                ondismiss: move |()| show(None),
                div {
                    role: "dialog",
                    "aria-label": texts.get("voice:ownView.title"),
                    class: "w-[270px] glass rounded-lg overflow-hidden",
                    div { class: "px-3 py-2 border-b border-border-hard",
                        div { class: "text-[14px] font-bold text-txt-primary", {texts.get("voice:ownView.title")} }
                        div { class: "mt-0.5 text-xs text-txt-secondary", {texts.get("voice:ownView.localOnly")} }
                    }
                    div { class: "p-1.5",
                        Choice {
                            label: texts.get("voice:ownView.hideTile"),
                            is_on: view.hides_tile,
                            onchange: move |is_on| phone.choose(|it| it.own_view.hides_tile = is_on),
                        }
                        Choice {
                            label: texts.get("voice:ownView.hideScreen"),
                            is_on: view.hides_screen,
                            why_not: (!is_sharing).then(|| texts.get("voice:ownView.notSharing")),
                            onchange: move |is_on| phone.choose(|it| it.own_view.hides_screen = is_on),
                        }
                    }
                    div { class: "p-1.5 border-t border-border-hard",
                        Choice {
                            label: texts.get("voice:ownView.remember"),
                            is_on: is_remembered,
                            onchange: move |is_on| phone.choose(|it| it.remembers_own_view = is_on),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Choice(
    label: String,
    is_on: bool,
    /// Why it cannot be chosen, if it cannot.
    #[props(default)]
    why_not: Option<String>,
    onchange: Callback<bool>,
) -> Element {
    let is_off_limits = why_not.is_some();
    rsx! {
        button {
            r#type: "button",
            role: "checkbox",
            "aria-checked": "{is_on}",
            disabled: is_off_limits,
            title: why_not,
            class: "w-full flex items-center gap-3 px-2 py-2 rounded text-left text-sm text-txt-primary transition-colors enabled:hover:bg-interactive-hover disabled:opacity-40 disabled:cursor-not-allowed touch:min-h-10",
            onclick: move |_| {
                if !is_off_limits {
                    onchange.call(!is_on);
                }
            },
            span { class: "flex-1 min-w-0", {label} }
            span {
                class: "w-4 h-4 flex-shrink-0 rounded border flex items-center justify-center transition-colors",
                class: if is_on { "bg-accent-primary border-accent-primary" } else { "border-txt-tertiary" },
                if is_on {
                    Icon { shape: TICK, size: 10, class: "text-white" }
                }
            }
        }
    }
}
