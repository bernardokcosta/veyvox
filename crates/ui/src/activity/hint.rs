//! Saying that a player could tell what it plays.

use std::sync::atomic::{AtomicBool, Ordering};

use dioxus::prelude::*;

use super::use_activities;
use crate::{
    host::use_host,
    parts::{Check, Drawn},
    settings::{load, save},
    texts::use_texts,
};

/// Whether somebody does not want to hear of it again on this device.
const NAME: &str = "music-hint";
/// Once is enough until the app starts again, whoever signs in.
static IS_SAID: AtomicBool = AtomicBool::new(false);

/// Says how to let others see what `NetEase` Cloud Music plays, once it plays and keeps that
/// to itself.
#[component]
pub(crate) fn MusicHint() -> Element {
    const MUSIC: &str = "M9 18V6l10-2v12M9 18a3 3 0 1 1-3-3h3m10 1a3 3 0 1 1-3-3h3";
    const CLOSE: &str = "M6 18 18 6M6 6l12 12";
    let texts = use_texts();
    let host = use_host();
    let activities = use_activities();
    let mut is_shown = use_signal(|| false);
    let mut never_again = use_signal(|| false);
    let kept = host.clone();
    use_future(move || {
        let is_unwanted = load::<bool>(&*kept, NAME).unwrap_or_default();
        async move {
            let Some(detector) = activities.detector().filter(|_| !is_unwanted) else {
                return;
            };
            let mut hides = detector.hides_music();
            let hides = hides.wait_for(|hides| *hides).await.is_ok();
            if hides && !IS_SAID.swap(true, Ordering::Relaxed) {
                is_shown.set(true);
            }
        }
    });

    if !is_shown() {
        return rsx! {};
    }
    let dismiss = use_callback(move |()| {
        if never_again() {
            save(&*host, NAME, &true);
        }
        is_shown.set(false);
    });
    rsx! {
        div { class: "fixed top-[calc(1rem+var(--titlebar-inset))] right-4 z-[300] w-[380px] max-w-[calc(100vw-2rem)] animate-slide-up",
            div { class: "glass-bubble rounded-2xl p-4",
                div { class: "flex items-start gap-3",
                    div { class: "shrink-0 mt-0.5 w-8 h-8 rounded-full flex items-center justify-center bg-accent-sky/15 text-accent-sky",
                        Drawn { shape: MUSIC, size: 16 }
                    }
                    div { class: "flex-1 min-w-0",
                        p { class: "text-sm font-semibold text-txt-primary", {texts.get("desktop:mediaSetup.neteaseSmtc.title")} }
                        p { class: "text-xs text-txt-secondary mt-1 leading-relaxed", {texts.get("desktop:mediaSetup.neteaseSmtc.body")} }
                    }
                    button {
                        r#type: "button",
                        class: "shrink-0 -mt-1 -mr-1 p-1.5 rounded-lg text-txt-tertiary hover:text-txt-secondary hover:bg-tint/[0.06] transition-colors touch-hit",
                        "aria-label": texts.get("desktop:mediaSetup.neteaseSmtc.dismiss"),
                        onclick: move |_| dismiss.call(()),
                        Drawn { shape: CLOSE, size: 16 }
                    }
                }
                div { class: "flex items-center gap-3 mt-3.5 pl-11",
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 text-xs font-medium rounded-lg bg-accent-primary hover:bg-accent-primary/80 text-white transition-colors touch:min-h-10",
                        onclick: move |_| dismiss.call(()),
                        {texts.get("desktop:mediaSetup.neteaseSmtc.gotIt")}
                    }
                    label {
                        class: "flex items-center gap-1.5 text-xs text-txt-tertiary cursor-pointer select-none",
                        onclick: move |_| never_again.toggle(),
                        Check {
                            is_on: never_again(),
                            name: texts.get("desktop:mediaSetup.neteaseSmtc.dontRemind"),
                            size: 13,
                            onchange: move |is_on| never_again.set(is_on),
                        }
                        {texts.get("desktop:mediaSetup.neteaseSmtc.dontRemind")}
                    }
                }
            }
        }
    }
}
