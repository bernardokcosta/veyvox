//! The app on an Android phone: what it may do there, its version and its server.

use std::rc::Rc;

use dioxus::prelude::*;

use super::{
    desktop::{Server, Version},
    page::Page,
};
use crate::{
    host::use_host,
    push::{Reach, use_notifying},
    system::{About, Allowed, Notice, Permit},
    texts::use_texts,
    watched::use_watched,
};

const BUTTON: &str = "px-3 py-1.5 touch:min-h-10 text-xs font-medium rounded-lg bg-interactive-hover hover:bg-interactive-selected text-txt-primary transition-colors shrink-0";

/// What Android lets the app do. The microphone and the camera have no button: Android asks
/// when they are used for the first time.
#[component]
pub(super) fn Android() -> Element {
    let texts = use_texts();
    let host = use_host();
    let window = use_watched(|| host.window());
    let mut permits = use_signal(|| host.permits());
    let looker = Rc::clone(&host);
    use_effect(move || {
        // They may come from the settings of the phone.
        window.read();
        permits.set(looker.permits());
    });
    let asker = Rc::clone(&host);
    let ask = use_callback(move |permit: Permit| {
        let host = Rc::clone(&asker);
        spawn(async move {
            host.allow(permit).await;
            permits.set(host.permits());
        });
    });
    let Some(now) = permits() else {
        return rsx! {};
    };
    let say = |what: &str| texts.get(&format!("mobile:android.{what}"));
    let tester = Rc::clone(&host);
    rsx! {
        Page { title: texts.get("settings:nav.tabs.android"),
            div {
                Row {
                    label: say("notifications"),
                    hint: texts.get("settings:notifications.hint"),
                    state: now.notices,
                    if now.notices == Allowed::Yes {
                        button {
                            r#type: "button",
                            class: BUTTON,
                            onclick: move |_| {
                                tester
                                    .notify(Notice {
                                        title: "Veyvox".to_owned(),
                                        text: texts.get("mobile:android.testBody"),
                                        about: About::Test,
                                    });
                            },
                            {say("test")}
                        }
                    } else if now.notices.can_be_asked() {
                        button {
                            r#type: "button",
                            class: BUTTON,
                            onclick: move |_| ask.call(Permit::Notices),
                            {say("enable")}
                        }
                    }
                }
                if now.notices == Allowed::Yes {
                    WhileClosed {}
                }
                Row {
                    label: texts.get("voice:connectionInfo.source.microphone"),
                    hint: say("onUse"),
                    state: now.microphone,
                }
                Row {
                    label: texts.get("settings:voice.video.camera.label"),
                    hint: say("onUse"),
                    state: now.camera,
                }
                if let Some(bluetooth) = now.bluetooth {
                    Row {
                        label: say("bluetooth"),
                        hint: say("bluetoothHint"),
                        state: bluetooth,
                        if bluetooth.can_be_asked() {
                            button {
                                r#type: "button",
                                class: BUTTON,
                                onclick: move |_| ask.call(Permit::Bluetooth),
                                {say("allow")}
                            }
                        }
                    }
                }
                button {
                    r#type: "button",
                    class: "{BUTTON} w-full mt-2 py-2.5",
                    onclick: move |_| host.open_settings(),
                    {say("openSettings")}
                }
            }
            div { class: "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5 space-y-3",
                Version {}
                div { class: "border-t border-tint/[0.04]" }
                Server {}
            }
        }
    }
}

/// Whether notifications also arrive while the app is closed, and who carries them.
#[component]
fn WhileClosed() -> Element {
    let texts = use_texts();
    let reach = use_notifying().reach;
    let (color, news) = match reach() {
        Reach::Off => return rsx! {},
        Reach::Active => ("text-txt-secondary", "settings:notifications.active"),
        Reach::Disabled => ("text-accent-amber", "settings:notifications.disabled"),
        Reach::Failed => ("text-accent-amber", "native:android.pushFailed"),
    };
    rsx! {
        div { class: "pb-2 text-xs",
            p { role: "status", class: color, {texts.get(news)} }
            if reach() == Reach::Active {
                p { class: "text-txt-tertiary mt-1", {texts.get("native:android.pushPrivacy")} }
            }
        }
    }
}

#[component]
fn Row(label: String, hint: String, state: Allowed, children: Element) -> Element {
    let texts = use_texts();
    let (color, word) = match state {
        Allowed::Yes => ("text-accent-mint", "common:states.on"),
        Allowed::OnlyInSettings => ("text-accent-amber", "mobile:android.blocked"),
        Allowed::NotAsked | Allowed::No => ("text-txt-secondary", "common:states.off"),
    };
    rsx! {
        div { class: "flex items-center gap-3 py-2",
            div { class: "flex-1 min-w-0",
                div { class: "text-sm text-txt-primary", {label} }
                div { class: "text-xs text-txt-tertiary mt-0.5", {hint} }
                div { class: "text-xs mt-1 {color}", {texts.get(word)} }
            }
            {children}
        }
    }
}
