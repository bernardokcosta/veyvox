use dioxus::prelude::*;
use veyvox_locale::Language;

use super::page::Page;
use crate::{
    host::use_host,
    parts::{Drawn, Group, Select},
    settings::{Scale, Theme, change, use_settings},
    texts::use_texts,
};

const SCREEN: &str = "M4 5h16v11H4V5zm5 15h6m-3-4v4";
const SUN: &str = "M12 8a4 4 0 100 8 4 4 0 000-8zm0-5v2m0 14v2M3 12h2m14 0h2M5.6 5.6L7 7m10 10l1.4 1.4m0-12.8L17 7M7 17l-1.4 1.4";
const MOON: &str = "M20 14.5A8.5 8.5 0 019.5 4 8.5 8.5 0 1020 14.5z";

/// Each with its shape and its name.
const THEMES: [(Theme, &str, &str); 3] = [
    (Theme::Auto, SCREEN, "settings:theme.auto"),
    (Theme::Light, SUN, "settings:theme.light"),
    (Theme::Dark, MOON, "settings:theme.dark"),
];

/// Colours, language and size. All of it belongs to this device, and counts before anybody
/// is signed in.
#[component]
pub(super) fn Appearance() -> Element {
    let texts = use_texts();
    rsx! {
        Page { title: texts.get("settings:appearance.title"),
            Colors {}
            Languages {}
            Size {}
        }
    }
}

#[component]
fn Colors() -> Element {
    let texts = use_texts();
    let host = use_host();
    let settings = use_settings();
    let theme = settings.read().theme;
    let choose = use_callback(move |theme| {
        change(&*host, settings, |settings| settings.theme = theme);
    });
    rsx! {
        Group { title: texts.get("settings:theme.label"),
            p { class: "text-xs text-txt-tertiary mb-2", {texts.get("settings:theme.description")} }
            div { role: "radiogroup", class: "grid grid-cols-3 gap-2",
                for (option , shape , name) in THEMES {
                    button {
                        key: "{name}",
                        r#type: "button",
                        role: "radio",
                        "aria-checked": "{option == theme}",
                        class: "flex flex-col items-center justify-center gap-1.5 min-h-[64px] px-1 py-2 rounded-lg border text-center text-[13px] font-medium transition-colors",
                        class: if option == theme { "border-accent-primary bg-accent-primary/10 text-txt-primary" } else { "border-tint/[0.08] text-txt-secondary hover:bg-interactive-hover" },
                        onclick: move |_| choose.call(option),
                        Drawn { shape, size: 20, line: 1.8 }
                        {texts.get(name)}
                    }
                }
            }
        }
    }
}

#[component]
fn Languages() -> Element {
    let texts = use_texts();
    let host = use_host();
    let settings = use_settings();
    let chosen = settings
        .read()
        .language
        .as_deref()
        .and_then(Language::from_tag);
    // Each is in its own words: whoever cannot read this one still finds theirs.
    let names = Language::ALL
        .iter()
        .map(|language| (Some(*language), language.native_name().to_owned()));
    let automatic = (None, texts.get("common:language.automatic"));
    let choices = std::iter::once(automatic).chain(names).collect();
    rsx! {
        Group { title: texts.get("common:language.label"),
            p { class: "text-xs text-txt-tertiary mb-2", {texts.get("common:language.description")} }
            Select {
                value: chosen,
                choices,
                name: texts.get("common:language.label"),
                onchange: move |language: Option<Language>| {
                    let code = language.map(|language| language.code().to_owned());
                    change(&*host, settings, |settings| settings.language = code);
                },
            }
        }
    }
}

#[component]
fn Size() -> Element {
    let texts = use_texts();
    let host = use_host();
    let settings = use_settings();
    let scale = settings.read().scale;
    let choose = use_callback(move |scale| {
        change(&*host, settings, |settings| settings.scale = scale);
    });
    let choices = Scale::ALL
        .into_iter()
        .map(|scale| (scale, texts.percent(scale.percent().into())))
        .collect();
    rsx! {
        Group { title: texts.get("settings:interfaceScale.label"),
            p { class: "text-xs text-txt-tertiary mb-2",
                {texts.get("settings:interfaceScale.description")}
            }
            div { class: "flex flex-wrap gap-2",
                Select {
                    value: scale,
                    choices,
                    name: texts.get("settings:interfaceScale.label"),
                    class: "input-standard flex-1 min-w-0",
                    onchange: choose,
                }
                button {
                    r#type: "button",
                    class: "px-3 py-2 rounded-md bg-tint/5 hover:bg-tint/10 text-sm text-txt-primary disabled:opacity-50 touch:min-h-10",
                    disabled: scale == Scale::default(),
                    onclick: move |_| choose.call(Scale::default()),
                    {texts.get("settings:interfaceScale.reset")}
                }
            }
        }
    }
}
