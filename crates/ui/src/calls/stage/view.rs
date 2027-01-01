//! How the call looks here: where the tiles are, and which of them are left out.

use dioxus::prelude::*;
use veyvox_call::session::Session;

use super::super::{Layout, use_call, use_look, use_phone};
use crate::{
    layers::{Align, At, Floating, Handle, Side, use_layers},
    parts::{HeaderButton, Icon},
    texts::use_texts,
};

const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";
const LINE: &str = "w-full min-h-9 px-2.5 py-1.5 flex items-center gap-3 rounded-lg text-left text-sm transition-colors touch:min-h-10";

impl Layout {
    const ALL: [Self; 3] = [Self::Grid, Self::Stage, Self::StageSide];

    const fn text(self) -> &'static str {
        match self {
            Self::Grid => "voice:layout.grid",
            Self::Stage => "voice:layout.stage",
            Self::StageSide => "voice:layout.stageSide",
        }
    }

    const fn shape(self) -> &'static str {
        match self {
            Self::Grid => "M3 4h8v7H3V4zm10 0h8v7h-8V4zM3 13h8v7H3v-7zm10 0h8v7h-8v-7z",
            Self::Stage => "M3 4h18v10H3V4zm0 12h5v4H3v-4zm6.5 0h5v4h-5v-4zm6.5 0h5v4h-5v-4z",
            Self::StageSide => {
                "M3 4h12v16H3V4zm14 0h4v4.5h-4V4zm0 5.75h4v4.5h-4v-4.5zm0 5.75h4V20h-4v-4.5z"
            }
        }
    }
}

/// Opens everything that is chosen about how the call looks. `onopen` hears whether that is
/// there: the header stays with it.
#[component]
pub(super) fn ViewButton(onopen: Callback<bool>) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let look = use_look();
    let layers = use_layers();
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let is_sharing = use_call(Session::is_sharing);
    let choices = phone.choices();
    let (chosen, view, only_pictures, is_remembered) = {
        let choices = choices.read();
        (
            choices.layout,
            choices.own_view,
            choices.only_pictures,
            choices.remembers_own_view,
        )
    };
    // A choice about a share that is not there hides nothing.
    let hides_something = only_pictures || view.hides_tile || view.hides_screen && is_sharing;
    let mut show = move |next: Option<Handle>| {
        onopen.call(next.is_some());
        open.set(next);
    };
    let mut choose = move |layout| {
        let mut focus = look.focus;
        phone.choose(|choices| choices.layout = layout);
        // One large tile covers every layout.
        focus.set(None);
        show(None);
    };
    rsx! {
        HeaderButton {
            shape: chosen.shape(),
            size: 20,
            name: texts.get("voice:layout.title"),
            is_open: open.read().is_some(),
            onmounted: move |handle| button.set(Some(handle)),
            onclick: move |()| {
                layers.press_opener(button.peek().as_ref());
                let next = button().filter(|_| open.peek().is_none());
                show(next);
            },
            if hides_something {
                span { class: "absolute top-1 right-1 w-1.5 h-1.5 rounded-full bg-accent-primary" }
            }
        }
        if let Some(at) = open() {
            Floating {
                at: At::Element(at),
                side: Side::Below,
                align: Align::End,
                gap: 8.0,
                ondismiss: move |()| show(None),
                div {
                    role: "dialog",
                    "aria-label": texts.get("voice:layout.title"),
                    // The more opaque one: what is below may be a white page that somebody shares.
                    class: "glass-modal rounded-xl w-[280px] divide-y divide-tint/[0.06]",
                    div {
                        role: "radiogroup",
                        "aria-label": texts.get("voice:layout.title"),
                        class: "p-1.5",
                        for layout in Layout::ALL {
                            button {
                                key: "{layout.text()}",
                                r#type: "button",
                                role: "radio",
                                "aria-checked": "{layout == chosen}",
                                class: "{LINE}",
                                class: if layout == chosen { "bg-accent-primary/15 text-txt-primary font-semibold" } else { "text-txt-secondary hover:bg-interactive-hover hover:text-txt-primary" },
                                onclick: move |_| choose(layout),
                                Icon { shape: layout.shape(), size: 18, class: "flex-shrink-0" }
                                span { class: "flex-1 min-w-0", {texts.get(layout.text())} }
                                if layout == chosen {
                                    Icon { shape: TICK, size: 16, class: "flex-shrink-0 text-accent-primary" }
                                }
                            }
                        }
                    }
                    div { class: "p-1.5",
                        Choice {
                            label: texts.get("voice:controls.hideNonVideo"),
                            is_on: only_pictures,
                            onchange: move |is_on| phone.choose(|it| it.only_pictures = is_on),
                        }
                    }
                    div { class: "p-1.5",
                        div { class: "px-2.5 pt-1.5 pb-1",
                            div { class: "text-sm font-semibold text-txt-primary", {texts.get("voice:ownView.title")} }
                            div { class: "mt-0.5 text-xs text-txt-tertiary", {texts.get("voice:ownView.localOnly")} }
                        }
                        Choice {
                            label: texts.get("voice:ownView.hideTile"),
                            is_on: view.hides_tile,
                            onchange: move |is_on| phone.choose(|it| it.own_view.hides_tile = is_on),
                        }
                        if is_sharing {
                            Choice {
                                label: texts.get("voice:ownView.hideScreen"),
                                is_on: view.hides_screen,
                                onchange: move |is_on| phone.choose(|it| it.own_view.hides_screen = is_on),
                            }
                        }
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
fn Choice(label: String, is_on: bool, onchange: Callback<bool>) -> Element {
    rsx! {
        button {
            r#type: "button",
            role: "checkbox",
            "aria-checked": "{is_on}",
            class: "{LINE} text-txt-primary hover:bg-interactive-hover",
            onclick: move |_| onchange.call(!is_on),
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
