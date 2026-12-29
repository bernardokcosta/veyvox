use std::rc::Rc;

use dioxus::prelude::*;

use crate::{
    host::use_host,
    parts::{Group, Toggle},
    push::{Reach, has_notices, use_notifying},
    settings::{change, use_settings},
    system::{About, Notice, Notices},
    texts::use_texts,
};

/// Whether this device shows notifications. What there is one for is a setting of each
/// space and channel.
#[component]
pub(super) fn Notifications() -> Element {
    let texts = use_texts();
    let host = use_host();
    let settings = use_settings();
    let notifying = use_notifying();
    let mut notices = notifying.notices;
    let mut is_busy = use_signal(|| false);
    let is_on = has_notices(notices(), &settings.read());
    let problem = match notices() {
        Notices::Missing => Some("unsupported"),
        Notices::NeedsHttps => Some("needsHttps"),
        Notices::NeedsHomeScreen => Some("homeScreen"),
        Notices::Blocked => Some("blocked"),
        Notices::Unasked | Notices::Ready => None,
    };
    // Whether something arrives while the app is closed.
    let reach = match (notifying.reach)() {
        _ if !is_on => None,
        Reach::Off => None,
        Reach::Active => Some("active"),
        Reach::Disabled => Some("disabled"),
        Reach::Failed => Some("failed"),
    };
    let color = if problem.is_none() && reach == Some("active") {
        "text-txt-secondary"
    } else {
        "text-accent-amber"
    };
    let say = |what: &str| texts.get(&format!("settings:notifications.{what}"));
    let reaches_closed = use_hook(|| host.push().is_some());
    let testing = Rc::clone(&host);
    let onchange = use_callback(move |is_on: bool| {
        let host = Rc::clone(&host);
        is_busy.set(true);
        spawn(async move {
            let mut now = *notices.peek();
            if is_on && now == Notices::Unasked {
                now = host.ask_for_notices().await;
                notices.set(now);
            }
            let is_on = is_on && now == Notices::Ready;
            change(&*host, settings, |settings| {
                settings.without_notices = !is_on;
            });
            is_busy.set(false);
        });
    });
    rsx! {
        div {
            Group { title: texts.get("settings:nav.tabs.notifications"),
                div { class: "flex items-center gap-4",
                    div { class: "flex-1 min-w-0",
                        div { class: "text-sm text-txt-primary", {say("label")} }
                        div { class: "text-xs text-txt-tertiary mt-0.5", {say("hint")} }
                    }
                    Toggle {
                        is_on,
                        is_off_limits: problem.is_some() || is_busy(),
                        name: say("label"),
                        onchange,
                    }
                }
                if let Some(news) = problem.or(reach) {
                    p { role: "status", class: "text-xs mt-3 {color}", {say(news)} }
                }
                if reaches_closed && problem.is_none() {
                    p { class: "text-xs text-txt-tertiary mt-3", {say("privacy")} }
                }
                if is_on {
                    button {
                        r#type: "button",
                        class: "mt-3 px-3 py-1.5 touch:min-h-10 text-xs font-medium rounded-lg bg-interactive-hover hover:bg-interactive-selected text-txt-primary transition-colors",
                        onclick: move |_| {
                            testing
                                .notify(Notice {
                                    title: "Veyvox".to_owned(),
                                    text: texts.get("mobile:android.testBody"),
                                    about: About::Test,
                                });
                        },
                        {texts.get("mobile:android.test")}
                    }
                }
            }
        }
    }
}
