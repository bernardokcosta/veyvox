//! The colours of the own profile.

use dioxus::prelude::*;
use veyvox_domain::accounts::is_color;

use super::{Draft, Label};
use crate::{
    parts::{PEOPLE, TextField},
    texts::use_texts,
};

/// The colours to choose from for the profile: seven, each darker, plain and lighter.
const COLORS: [[&str; 7]; 3] = [
    [
        "#047857", "#4338ca", "#7c3aed", "#c2410c", "#be185d", "#0e7490", "#b45309",
    ],
    [
        "#10b981", "#6366f1", "#c084fc", "#f97316", "#ec4899", "#06b6d4", "#f59e0b",
    ],
    [
        "#6ee7b7", "#a5b4fc", "#e9d5ff", "#fdba74", "#f9a8d4", "#67e8f9", "#fcd34d",
    ],
];
/// How long a colour is when it is written: `#7c6cf6`.
const WRITTEN: usize = 7;

/// A round button in a colour. The one that is chosen has a ring.
#[component]
fn Swatch(
    background: String,
    glow: String,
    name: String,
    is_on: bool,
    onclick: Callback<()>,
) -> Element {
    let ring = if is_on {
        format!("border-color:white;box-shadow:0 0 0 2px {glow}40")
    } else {
        "border-color:transparent".to_owned()
    };
    rsx! {
        button {
            r#type: "button",
            class: "w-7 h-7 rounded-full border-2 transition-all hover:scale-110 touch:h-9 touch:w-9",
            style: "background:{background};{ring}",
            title: name.clone(),
            "aria-label": name,
            "aria-pressed": "{is_on}",
            onclick: move |_| onclick.call(()),
        }
    }
}

/// The colours in place of a picture.
#[component]
pub(super) fn NameColors(draft: Signal<Draft>) -> Element {
    let texts = use_texts();
    let mut draft = draft;
    let chosen = draft.read().color.clone();
    rsx! {
        div {
            Label { text: texts.get("settings:account.profile.avatarColor.label") }
            div { class: "flex gap-2",
                for (color , gradient) in PEOPLE {
                    Swatch {
                        key: "{color}",
                        background: gradient.css(),
                        glow: gradient.glow,
                        name: texts.get(&format!("common:colors.{color}")),
                        is_on: chosen.as_deref() == Some(color),
                        onclick: move |()| draft.write().color = Some(color.to_owned()),
                    }
                }
            }
        }
    }
}

/// The colour of the profile, chosen or written.
#[component]
pub(super) fn ProfileColor(draft: Signal<Draft>) -> Element {
    let texts = use_texts();
    let mut draft = draft;
    let chosen = use_memo(move || draft.read().accent.clone());
    // What is written, which is not always a colour.
    let mut written = use_signal(String::new);
    use_effect(move || {
        let chosen = chosen().unwrap_or_default();
        if *written.peek() != chosen {
            written.set(chosen);
        }
    });
    rsx! {
        div {
            Label { text: texts.get("settings:account.profile.bannerColor.label") }
            div { class: "grid grid-cols-7 gap-1.5 mb-2",
                for color in COLORS.into_iter().flatten() {
                    Swatch {
                        key: "{color}",
                        background: color,
                        glow: color,
                        name: color,
                        is_on: chosen().as_deref() == Some(color),
                        onclick: move |()| draft.write().accent = Some(color.to_owned()),
                    }
                }
            }
            div { class: "flex items-center gap-2",
                TextField {
                    text: written(),
                    most: WRITTEN,
                    name: texts.get("settings:account.profile.bannerColor.label"),
                    placeholder: texts.get("settings:account.profile.bannerColor.hexPlaceholder"),
                    class: "input-standard w-24 px-2 py-1.5 text-xs font-mono",
                    onchange: move |text: String| {
                        written.set(text.clone());
                        if is_color(&text) {
                            draft.write().accent = Some(text);
                        }
                    },
                }
                if let Some(color) = chosen() {
                    div {
                        class: "w-6 h-6 rounded-full border border-tint/10 flex-shrink-0",
                        style: "background-color:{color}",
                    }
                    button {
                        r#type: "button",
                        class: "text-xs text-txt-tertiary hover:text-txt-secondary transition-colors",
                        onclick: move |_| {
                            written.set(String::new());
                            draft.write().accent = None;
                        },
                        {texts.get("common:actions.clear")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_to_choose_is_one_that_the_server_takes() {
        assert!(COLORS.into_iter().flatten().all(is_color));
    }
}
