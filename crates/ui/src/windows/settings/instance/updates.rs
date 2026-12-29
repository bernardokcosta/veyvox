use std::time::Duration;

use dioxus::prelude::*;
use jiff::Timestamp;
use veyvox_client::time::sleep;
use veyvox_locale::DateStyle;
use veyvox_protocol::admin::{Channel, Release, Unknown, UpdateState, UpdateStatus};

use super::parts::{Label, QUIET, Words};
use crate::{
    host::{now_ms, use_host},
    texts::{Texts, use_texts},
    updates::use_updates,
};

const COPIED_FOR: Duration = Duration::from_secs(2);
const BOX: &str = "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5";

/// One on each line, because together they are wider than the page.
const PREBUILT: &str = "git pull\ndocker compose pull veyvox\ndocker compose up -d veyvox";
const FROM_SOURCE: &str = "git pull\ndocker compose up -d --build veyvox";

/// When a release was published. What is no date is shown as it is.
fn released(texts: Texts, published_at: &str) -> String {
    published_at.parse::<Timestamp>().map_or_else(
        |_| published_at.to_owned(),
        |at| texts.date(at.as_millisecond(), DateStyle::Long),
    )
}

const fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::Prebuilt => "admin:updates.running.channel.prebuilt",
        Channel::Source => "admin:updates.running.channel.source",
        Channel::Unknown => "admin:updates.running.channel.unknown",
    }
}

/// Which version the server runs, and how to get to a newer one. There is no button that does
/// it: a container that can replace itself is root on its host.
#[component]
pub(super) fn Updates() -> Element {
    let texts = use_texts();
    let updates = use_updates();
    let mut is_checking = use_signal(|| false);
    // Only if nothing asked before: somebody was made an admin a moment ago.
    use_future(move || async move {
        if updates.status().is_none() {
            updates.load(false).await;
        }
    });
    use_effect(move || updates.see());

    let title = texts.get("admin:updates.title");
    let failure = updates.failure().map(|failure| texts.failure(&failure));
    let Some(status) = updates.status() else {
        let Some(failure) = failure else {
            return rsx! {
                div { class: "text-sm text-txt-tertiary", {texts.get("admin:updates.loading")} }
            };
        };
        return rsx! {
            div { class: "space-y-4",
                h2 { class: "text-lg font-semibold text-txt-primary", {title} }
                Trouble { text: failure }
                button {
                    r#type: "button",
                    class: QUIET,
                    onclick: move |_| {
                        spawn(updates.load(false));
                    },
                    {texts.get("common:actions.tryAgain")}
                }
            }
        };
    };
    let checked = match status.checked_at {
        _ if !status.check_enabled => texts.get("admin:updates.noLookups"),
        Some(at) => texts.fill(
            "admin:updates.lastChecked",
            &[("when", &texts.ago(at, now_ms()))],
        ),
        None => String::new(),
    };
    let commit = status.current.commit.as_ref();
    let commit = commit.map(|it| texts.fill("admin:updates.running.commit", &[("commit", it)]));
    rsx! {
        div { class: "space-y-5",
            div {
                h2 { class: "text-lg font-semibold text-txt-primary", {title} }
                div { class: "text-xs text-txt-tertiary mt-1", {texts.get("admin:updates.description")} }
            }
            if let Some(failure) = failure {
                Trouble { text: failure }
            }
            div {
                Label { text: texts.get("admin:updates.running.label") }
                div { class: BOX,
                    div { class: "text-sm text-txt-primary font-medium",
                        {texts.get("common:appName")}
                        " {status.current.version}"
                    }
                    div { class: "text-xs text-txt-tertiary mt-0.5",
                        {commit}
                        {texts.get(channel_name(status.channel))}
                    }
                }
            }
            match status.latest.clone() {
                Some(release) if status.state == UpdateState::UpdateAvailable => rsx! {
                    Available { release, channel: status.channel }
                },
                _ => rsx! {
                    div { class: BOX, Nothing { status: status.clone() } }
                },
            }
            div { class: "flex items-center justify-between",
                div { class: "text-xs text-txt-tertiary", {checked} }
                button {
                    r#type: "button",
                    class: QUIET,
                    disabled: is_checking() || !status.check_enabled,
                    onclick: move |_| {
                        is_checking.set(true);
                        spawn(async move {
                            updates.load(true).await;
                            is_checking.set(false);
                        });
                    },
                    if is_checking() {
                        {texts.get("admin:updates.checking")}
                    } else {
                        {texts.get("admin:updates.checkAgain")}
                    }
                }
            }
        }
    }
}

#[component]
fn Trouble(text: String) -> Element {
    rsx! {
        div {
            role: "alert",
            class: "rounded-lg bg-accent-rose/10 border border-accent-rose/20 p-3.5 text-sm text-txt-secondary",
            {text}
        }
    }
}

/// Why there is nothing to do.
#[component]
fn Nothing(status: UpdateStatus) -> Element {
    let texts = use_texts();
    if status.state == UpdateState::UpToDate {
        return rsx! {
            div { class: "text-sm text-accent-mint", {texts.get("admin:updates.upToDate")} }
        };
    }
    let (title, hint) = match status.reason {
        Some(Unknown::Disabled) => (
            "admin:updates.disabled.title",
            "admin:updates.disabled.description",
        ),
        Some(Unknown::RateLimited) => (
            "admin:updates.rateLimited.title",
            "admin:updates.rateLimited.description",
        ),
        _ => (
            "admin:updates.unreachable.title",
            "admin:updates.unreachable.description",
        ),
    };
    rsx! {
        div { class: "text-sm text-txt-primary", {texts.get(title)} }
        div { class: "text-xs text-txt-tertiary mt-0.5 leading-relaxed",
            Words { pieces: texts.pieces(hint, &[]) }
        }
    }
}

#[component]
fn Available(release: Release, channel: Channel) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut is_manual = use_signal(|| false);
    let version = texts.fill(
        "admin:updates.available.version",
        &[("version", &release.version)],
    );
    let date = Some(released(texts, &release.published_at)).filter(|date| !date.is_empty());
    let date = date.map(|date| texts.fill("admin:updates.available.released", &[("date", &date)]));
    let address = release.url;
    rsx! {
        div {
            Label { text: texts.get("admin:updates.available.label") }
            div { class: "rounded-lg bg-accent-primary/[0.06] border border-accent-primary/25 p-3.5 space-y-3",
                div {
                    div { class: "text-sm text-txt-primary font-medium", {version} }
                    div { class: "text-xs text-txt-tertiary mt-0.5 flex flex-wrap",
                        if let Some(date) = date {
                            span { class: "whitespace-pre", {date} }
                        }
                        button {
                            r#type: "button",
                            class: "text-accent-primary hover:underline",
                            onclick: move |_| host.open_link(&address),
                            {texts.get("admin:updates.available.releaseNotes")}
                        }
                    }
                }
                div {
                    div { class: "text-xs text-txt-secondary mb-1.5",
                        {texts.get("admin:updates.available.fromInstallDir")}
                    }
                    Command { text: "./update.sh" }
                    p { class: "text-xs text-txt-tertiary mt-2 leading-relaxed",
                        {texts.get("admin:updates.available.scriptDescription")}
                    }
                }
                div {
                    button {
                        r#type: "button",
                        "aria-expanded": "{is_manual}",
                        class: "flex items-center gap-1 -ml-1 px-1 py-0.5 rounded text-xs text-txt-secondary hover:text-txt-primary transition-colors touch:min-h-10",
                        onclick: move |_| is_manual.toggle(),
                        svg {
                            class: "w-3 h-3 transition-transform",
                            class: if is_manual() { "rotate-90" },
                            width: "12",
                            height: "12",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "2.5",
                            "aria-hidden": "true",
                            path {
                                stroke_linecap: "round",
                                stroke_linejoin: "round",
                                d: "M8.25 4.5l7.5 7.5-7.5 7.5",
                            }
                        }
                        {texts.get("admin:updates.available.noScript")}
                    }
                    if is_manual() {
                        ByHand { channel }
                    }
                }
            }
        }
    }
}

/// The steps for an instance without the script. Where nobody wrote down how it was installed,
/// both ways are there.
#[component]
fn ByHand(channel: Channel) -> Element {
    let texts = use_texts();
    let ways = [
        (
            channel != Channel::Source,
            "admin:updates.available.prebuiltInstall",
            PREBUILT,
        ),
        (
            channel != Channel::Prebuilt,
            "admin:updates.available.sourceInstall",
            FROM_SOURCE,
        ),
    ];
    let words = |key: &str| {
        rsx! {
            p { class: "text-xs text-txt-tertiary leading-relaxed",
                Words { pieces: texts.pieces(key, &[]) }
            }
        }
    };
    rsx! {
        div { class: "mt-2 space-y-2.5",
            {words("admin:updates.available.manualIntro")}
            for (_ , name , commands) in ways.into_iter().filter(|(is_there, ..)| *is_there) {
                div { key: "{name}",
                    div { class: "text-xs text-txt-secondary mb-1.5", {texts.get(name)} }
                    Command { text: commands }
                }
            }
            {words("admin:updates.available.manualWarning")}
        }
    }
}

/// Commands to copy.
#[component]
fn Command(text: &'static str) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut copies = use_signal(|| 0_u32);
    let mut is_copied = use_signal(|| false);
    rsx! {
        div { class: "flex items-stretch gap-2",
            code { class: "flex-1 min-w-0 rounded-lg bg-surface-input px-3 py-2 font-mono text-xs text-txt-primary overflow-x-auto whitespace-pre select-all",
                {text}
            }
            button {
                r#type: "button",
                class: "shrink-0 px-3 py-2 text-xs font-medium rounded-lg text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] transition-colors touch:min-h-10",
                onclick: move |_| {
                    host.copy(text.to_owned());
                    let copy = copies() + 1;
                    copies.set(copy);
                    is_copied.set(true);
                    spawn(async move {
                        sleep(COPIED_FOR).await;
                        if copies() == copy {
                            is_copied.set(false);
                        }
                    });
                },
                {texts.get(if is_copied() { "common:actions.copied" } else { "common:actions.copy" })}
            }
        }
    }
}
