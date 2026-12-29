//! How a phone shares its screen: there is one button, and the system asks what it shall be.
//! That answer is the confirmation, so that others see it at once.

use dioxus::prelude::*;
use veyvox_call::session::Session;

use crate::{
    calls::{QualityControls, use_call, use_phone},
    layers::Sheet,
    parts::Drawn,
    texts::use_texts,
};

const PHONE: &str = "M9 2.5h6a2.5 2.5 0 012.5 2.5v14a2.5 2.5 0 01-2.5 2.5H9A2.5 2.5 0 016.5 19V5A2.5 2.5 0 019 2.5z M12 15.5v-6m-2.5 2.5L12 9.5l2.5 2.5";
const MORE: &str = "M6 9l6 6 6-6";

#[component]
pub(super) fn ShareSheet(onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let mut has_settings = use_signal(|| false);
    use_hook(|| phone.ask_for_devices());
    // Whoever closes this does not want it any more.
    use_drop(move || {
        if phone.session().peek().is_share_starting() {
            phone.act(Session::stop_sharing);
        }
    });
    let (is_starting, is_sharing, has_call) = use_call(|session: &Session| {
        (
            session.is_share_starting(),
            session.is_sharing(),
            session.room().is_some(),
        )
    });
    use_effect(use_reactive!(|(is_sharing, has_call)| {
        if is_sharing || !has_call {
            onclose.call(());
        }
    }));
    let is_possible = phone.devices().read().shares_screen != Some(false);
    let (hint, impossible) = if cfg!(target_os = "android") {
        (
            "voice:screenPicker.phoneHint",
            "voice:screenPicker.unsupportedAndroid",
        )
    } else {
        (
            "voice:screenPicker.chooseHint",
            "voice:screenPicker.unsupported",
        )
    };
    rsx! {
        Sheet {
            name: texts.get("voice:screenPicker.title"),
            class: "glass-modal mx-auto w-full max-w-lg",
            onclose,
            top: rsx! {
                div { class: "flex items-center gap-3.5 px-5 pt-3 pb-1",
                    span { class: "w-11 h-11 flex-shrink-0 rounded-full bg-accent-primary/20 text-accent-primary flex items-center justify-center",
                        Drawn { shape: PHONE, size: 22, line: 1.75 }
                    }
                    h2 { class: "min-w-0 text-lg font-bold leading-tight text-txt-primary",
                        {texts.get("voice:screenPicker.title")}
                    }
                }
            },
            div { class: "px-5 pt-2 pb-4",
                if is_possible {
                    p { class: "text-sm leading-relaxed text-txt-secondary", {texts.get(hint)} }
                    button {
                        r#type: "button",
                        "aria-expanded": "{has_settings()}",
                        class: "mt-4 w-full min-h-[48px] px-4 rounded-xl bg-tint/[0.05] flex items-center justify-between gap-3 text-left text-sm font-medium text-txt-primary",
                        onclick: move |_| has_settings.toggle(),
                        {texts.get("voice:streamSettings.title")}
                        span {
                            class: "flex-shrink-0 text-txt-tertiary transition-transform",
                            class: if has_settings() { "rotate-180" },
                            Drawn { shape: MORE, size: 18 }
                        }
                    }
                    if has_settings() {
                        div { class: "mt-2 rounded-xl bg-tint/[0.03] p-4", QualityControls {} }
                    }
                } else {
                    p { role: "alert", class: "text-sm leading-relaxed text-txt-danger",
                        {texts.get(impossible)}
                    }
                }
            }
            div { class: "flex flex-col px-5 pb-4 pt-1",
                if is_possible {
                    button {
                        r#type: "button",
                        disabled: is_starting,
                        "aria-busy": "{is_starting}",
                        class: "min-h-[52px] px-4 mb-2 rounded-full bg-accent-primary text-white text-base font-semibold transition-opacity disabled:opacity-60",
                        onclick: move |_| {
                            if !is_starting {
                                // Both at once: a browser asks only while a tap is fresh.
                                phone.act(|session, now| {
                                    session.stage_screen(None, now);
                                    session.start_sharing(now);
                                });
                            }
                        },
                        {
                            texts
                                .get(
                                    if is_starting { "common:states.loading" } else { "voice:screenPicker.start" },
                                )
                        }
                    }
                }
                button {
                    r#type: "button",
                    class: "min-h-[44px] px-4 rounded-full text-sm font-medium text-txt-secondary",
                    onclick: move |_| onclose.call(()),
                    {texts.get("common:actions.cancel")}
                }
            }
        }
    }
}
