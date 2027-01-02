use dioxus::prelude::*;
use jiff::Timestamp;
use veyvox_locale::DateStyle;
use veyvox_protocol::admin::{
    Channel, Release, Unknown, UpdateFailure, UpdateState, UpdateStatus, Updater, UpdaterState,
};

use super::super::page::{Switch, Title};
use super::parts::{ActButton, BOX, CopyButton, Label, Look, QUIET, Words, Wrong};
use crate::{
    host::{now_ms, use_host},
    parts::Spinner,
    texts::{Texts, use_texts},
    updates::{is_updating, use_updates},
};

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

const fn failure_name(reason: UpdateFailure) -> &'static str {
    match reason {
        UpdateFailure::NoAnswer => "admin:updates.failed.noAnswer",
        UpdateFailure::Backup => "admin:updates.failed.backup",
        UpdateFailure::Download => "admin:updates.failed.download",
        UpdateFailure::Unhealthy => "admin:updates.failed.unhealthy",
        UpdateFailure::Pinned => "admin:updates.failed.pinned",
        UpdateFailure::Other => "admin:updates.failed.other",
    }
}

/// Which version the server runs, and how it gets to a newer one.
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
            div { class: "space-y-5",
                Title { title }
                Wrong { text: failure }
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
    let automatic = if status.updater.state == UpdaterState::Missing {
        "errors:updater_missing"
    } else {
        "admin:updates.automatic.hint"
    };
    let commit = status.current.commit.as_ref();
    let commit = commit.map(|it| texts.fill("admin:updates.running.commit", &[("commit", it)]));
    rsx! {
        div { class: "space-y-5",
            Title { title, hint: texts.get("admin:updates.description") }
            if let Some(failure) = failure {
                Wrong { text: failure }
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
                _ if is_updating(&status) => rsx! {
                    Installing { updater: status.updater.clone() }
                },
                Some(release) if status.state == UpdateState::UpdateAvailable => rsx! {
                    Available {
                        release,
                        channel: status.channel,
                        updater: status.updater.clone(),
                    }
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
                    disabled: is_checking() || !status.check_enabled || is_updating(&status),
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
            if status.check_enabled {
                div { class: BOX,
                    Switch {
                        label: texts.get("admin:updates.automatic.label"),
                        hint: texts.get(automatic),
                        is_on: status.automatic,
                        onchange: move |is_on| {
                            spawn(updates.set_automatic(is_on));
                        },
                    }
                }
            }
        }
    }
}

/// An update on its way.
#[component]
fn Installing(updater: Updater) -> Element {
    let texts = use_texts();
    let version = updater.version.unwrap_or_default();
    rsx! {
        div {
            role: "status",
            class: "note note-news flex items-start gap-3",
            Spinner { size: 20, class: "shrink-0 text-accent-primary" }
            div { class: "min-w-0",
                div { class: "text-sm text-txt-primary font-medium",
                    {texts.fill("admin:updates.install.running", &[("version", &version)])}
                }
                div { class: "text-xs text-txt-tertiary mt-0.5 leading-relaxed",
                    {texts.get("admin:updates.install.runningHint")}
                }
            }
        }
    }
}

/// Why the last update did not work.
#[component]
fn Failed(reason: UpdateFailure) -> Element {
    let texts = use_texts();
    rsx! {
        div { role: "alert", class: "note note-danger",
            div { class: "font-medium", {texts.get("admin:updates.failed.title")} }
            div { class: "text-xs mt-0.5 leading-relaxed",
                Words { pieces: texts.pieces(failure_name(reason), &[]) }
            }
        }
    }
}

/// Why there is nothing to do.
#[component]
fn Nothing(status: UpdateStatus) -> Element {
    let texts = use_texts();
    if status.state == UpdateState::UpToDate {
        return rsx! {
            div { class: "text-sm text-txt-positive", {texts.get("admin:updates.upToDate")} }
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
        Some(Unknown::Unparseable) => (
            "admin:updates.unreachable.title",
            "admin:updates.unparseable.description",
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
fn Available(release: Release, channel: Channel, updater: Updater) -> Element {
    let texts = use_texts();
    let host = use_host();
    let version = texts.fill(
        "admin:updates.available.version",
        &[("version", &release.version)],
    );
    let date = Some(released(texts, &release.published_at)).filter(|date| !date.is_empty());
    let date = date.map(|date| texts.fill("admin:updates.available.released", &[("date", &date)]));
    let address = release.url;
    // About another version it says nothing any more.
    let reason = updater
        .reason
        .filter(|_| updater.version.as_deref() == Some(release.version.as_str()));
    rsx! {
        if let Some(reason) = reason {
            Failed { reason }
        }
        div {
            Label { text: texts.get("admin:updates.available.label") }
            div { class: "note note-news space-y-3",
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
                if updater.state == UpdaterState::Missing {
                    OnItsMachine { channel }
                } else {
                    Install {}
                }
            }
        }
    }
}

/// Updates the server from here.
#[component]
fn Install() -> Element {
    let texts = use_texts();
    let updates = use_updates();
    let mut is_starting = use_signal(|| false);
    rsx! {
        div { class: "space-y-3",
            p { class: "text-xs text-txt-tertiary leading-relaxed",
                {texts.get("admin:updates.install.hint")}
            }
            ActButton {
                look: Look::Main,
                text: texts.get("admin:updates.install.action"),
                is_off_limits: is_starting(),
                onclick: move |()| {
                    is_starting.set(true);
                    spawn(async move {
                        updates.start().await;
                        is_starting.set(false);
                    });
                },
            }
        }
    }
}

/// What to run on the machine of a server that has no updater.
#[component]
fn OnItsMachine(channel: Channel) -> Element {
    let texts = use_texts();
    let mut is_manual = use_signal(|| false);
    rsx! {
        p { class: "text-xs text-txt-secondary leading-relaxed",
            {texts.get("admin:updates.missing")}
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
                class: "flex items-center gap-1 -ml-1 px-1 py-0.5 rounded-lg text-xs text-txt-secondary hover:text-txt-primary transition-colors touch:min-h-10",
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
    rsx! {
        div { class: "flex items-stretch gap-2",
            code { class: "flex-1 min-w-0 panel font-mono text-xs text-txt-primary overflow-x-auto whitespace-pre select-all",
                {text}
            }
            CopyButton { text }
        }
    }
}
