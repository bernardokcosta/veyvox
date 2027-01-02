//! Saying that there is a new version of this app. Of the server's own versions,
//! [`updates`](crate::updates) tells.

use std::rc::Rc;

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use veyvox_locale::Value;

use crate::{
    host::{Host, use_host},
    parts::{Drawn, Tone, use_toasts},
    settings::{load, save},
    system::{About, Notice, UpdateState, UpdateWay},
    texts::{Texts, use_texts},
    watched::use_watched,
    windows::rate,
};

/// Kept on this device, whoever is signed in.
const NAME: &str = "update-state";

/// What somebody does not want to hear of again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Dismissed {
    /// The version. A later one is news again.
    dismissed_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It is installed with a click.
    Ready,
    /// It has to be loaded by hand.
    Available,
    /// The app could not install it.
    Failed,
}

/// Something to tell about a version.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Prompt {
    kind: Kind,
    version: String,
}

impl Prompt {
    /// `None` while there is nothing to decide. A search that failed is none: nobody asked,
    /// and it is repeated.
    fn of(way: Option<UpdateWay>, state: &UpdateState, dismissed: &Dismissed) -> Option<Self> {
        let way = way.filter(|way| *way != UpdateWay::Elsewhere)?;
        let (kind, version) = match state {
            UpdateState::Ready { version } if way == UpdateWay::Own => (Kind::Ready, version),
            UpdateState::Ready { version } | UpdateState::Available { version } => {
                (Kind::Available, version)
            }
            UpdateState::Failed { version } => (Kind::Failed, version.as_ref()?),
            UpdateState::Unknown
            | UpdateState::Checking
            | UpdateState::Newest
            | UpdateState::Loading { .. } => return None,
        };
        let is_wanted = dismissed.dismissed_version.as_ref() != Some(version);
        is_wanted.then(|| Self {
            kind,
            version: version.clone(),
        })
    }

    /// For somebody who does something else now.
    fn notice(&self, texts: Texts) -> Notice {
        let version: [Value<'_>; 1] = [("version", &self.version)];
        let (title, text) = if self.kind == Kind::Ready {
            (
                texts.get("native:update.notificationReady"),
                texts.fill("native:update.notificationRestart", &version),
            )
        } else {
            (
                texts.fill("native:update.notificationAvailable", &version),
                texts.get("native:update.notificationDownload"),
            )
        };
        Notice {
            title,
            text,
            about: About::Update,
        }
    }

    fn words(&self, texts: Texts, own: &str) -> (String, String) {
        let version: [Value<'_>; 1] = [("version", &self.version)];
        match self.kind {
            Kind::Failed => (
                texts.get("desktop:update.failed.title"),
                texts.fill("desktop:update.failed.body", &version),
            ),
            Kind::Ready => (
                texts.get("desktop:update.ready.title"),
                texts.fill("desktop:update.ready.body", &version),
            ),
            Kind::Available => (
                texts.fill("desktop:update.available.title", &version),
                // An old app shows the page of its server, which is as new as the new app.
                if self.version == own {
                    texts.get("desktop:update.available.body")
                } else {
                    texts.fill(
                        "desktop:update.available.bodyWithCurrent",
                        &[("currentVersion", &own)],
                    )
                },
            ),
        }
    }
}

/// Installs the new version if that can be done, and else shows where it is.
pub(crate) fn upgrade(host: &dyn Host) {
    let state = host.updates().borrow().clone();
    if matches!(state, UpdateState::Ready { .. }) && host.update_way() == Some(UpdateWay::Own) {
        host.install_update();
    } else {
        host.open_link(&state.page());
    }
}

/// What the start of the app waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Whether there is a new version. It takes a moment, and the app loads behind it.
    Looking,
    /// The new version, which is loaded or installed.
    Busy,
}

impl Phase {
    const fn of(waits: bool, state: &UpdateState) -> Option<Self> {
        match state {
            _ if !waits => None,
            UpdateState::Loading { .. } | UpdateState::Ready { .. } => Some(Self::Busy),
            _ => Some(Self::Looking),
        }
    }
}

/// What the start of the app waits for, if it does.
pub(crate) fn use_opening() -> Memo<Option<Phase>> {
    let host = use_host();
    let waiting = Rc::clone(&host);
    let waits = use_watched(move || waiting.waits_for_update());
    let state = use_watched(move || host.updates());
    use_memo(move || Phase::of(waits(), &state.read()))
}

/// Covers the window while the app looks for a new version, loads and installs it.
#[component]
pub(crate) fn Opening() -> Element {
    let host = use_host();
    let texts = use_texts();
    let watched = Rc::clone(&host);
    let state = use_watched(move || watched.updates());
    let (text, percent) = match &*state.read() {
        UpdateState::Loading {
            version,
            percent,
            bytes_per_second,
        } => {
            let key = if *bytes_per_second > 0 {
                "settings:desktop.updates.downloadingWithRate"
            } else {
                "settings:desktop.updates.downloading"
            };
            let percent = (*percent).min(100);
            let (number, rate) = (texts.number(percent.into()), rate(texts, *bytes_per_second));
            let values: [Value<'_>; 3] =
                [("version", version), ("percent", &number), ("rate", &rate)];
            (texts.fill(key, &values), Some(percent))
        }
        UpdateState::Ready { version } => (
            texts.fill("desktop:update.opening.installing", &[("version", version)]),
            Some(100),
        ),
        _ => (texts.get("settings:desktop.updates.checking"), None),
    };
    // What is being installed cannot be stopped.
    let can_skip = matches!(&*state.read(), UpdateState::Loading { .. });
    rsx! {
        div {
            class: "fixed inset-0 z-[140] flex flex-col items-center justify-center bg-surface-base select-none",
            role: "status",
            div {
                class: "w-16 h-16 rounded-2xl flex items-center justify-center bg-accent-primary",
                img { class: "w-9 h-auto", src: "/icons/logo-mark.png", alt: "" }
            }
            p { class: "mt-6 px-6 text-sm text-txt-secondary text-center tabular-nums", {text} }
            // Its room is there from the start, so that nothing jumps.
            div { class: "mt-4 h-1 w-56",
                if let Some(percent) = percent {
                    div {
                        role: "progressbar",
                        "aria-valuenow": "{percent}",
                        "aria-valuemin": "0",
                        "aria-valuemax": "100",
                        class: "h-full rounded-full bg-tint/[0.08] overflow-hidden",
                        div {
                            class: "h-full bg-accent-primary transition-[width] duration-300",
                            style: "width:{percent}%",
                        }
                    }
                }
            }
            div { class: "mt-6 h-9",
                if can_skip {
                    button {
                        r#type: "button",
                        class: "btn btn-quiet",
                        onclick: move |_| host.open_without_update(),
                        {texts.get("desktop:update.opening.skip")}
                    }
                }
            }
        }
    }
}

/// Tells of a new version until somebody decided about it: in a corner of the window, and as
/// a notification to whoever uses another one.
#[component]
pub(crate) fn UpgradePrompt() -> Element {
    const DOWN: &str = "M12 4v12m0 0 4-4m-4 4-4-4M4 20h16";
    const WARNING: &str = "M12 9v4m0 4h.01M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0Z";
    const CLOSE: &str = "M6 18 18 6M6 6l12 12";
    let host = use_host();
    let texts = use_texts();
    let toasts = use_toasts();
    let mut dismissed = use_signal(|| load::<Dismissed>(&*host, NAME).unwrap_or_default());
    let way = host.update_way();
    let state = use_watched(|| host.updates());
    let prompt = use_memo(move || Prompt::of(way, &state.read(), &dismissed.read()));

    let teller = Rc::clone(&host);
    use_effect(move || {
        // Every kind of news about a version is said once: the memo changes only then.
        if let Some(prompt) = &*prompt.read()
            && !teller.has_attention()
        {
            teller.notify(prompt.notice(texts));
        }
    });

    let Some(shown) = prompt.read().clone() else {
        return rsx! {};
    };
    let (title, body) = shown.words(texts, &host.version());
    let is_ready = shown.kind == Kind::Ready;
    let (color, shape) = if shown.kind == Kind::Failed {
        ("bg-accent-rose/15 text-accent-rose", WARNING)
    } else {
        ("bg-accent-primary/15 text-accent-primary", DOWN)
    };
    let keeper = Rc::clone(&host);
    let later = use_callback(move |()| {
        let version = Dismissed {
            dismissed_version: Some(shown.version.clone()),
        };
        save(&*keeper, NAME, &version);
        dismissed.set(version);
        // It is not lost, and they only know that if somebody says it.
        toasts.show(Tone::Info, texts.get("desktop:update.laterHint"));
    });
    rsx! {
        div { class: "fixed bottom-6 left-6 z-[300] w-[380px] max-w-[calc(100vw-3rem)] animate-slide-up",
            div { class: "glass-bubble rounded-2xl p-4", role: "status",
                div { class: "flex items-start gap-3",
                    div {
                        class: "shrink-0 mt-0.5 w-8 h-8 rounded-full flex items-center justify-center {color}",
                        "aria-hidden": "true",
                        Drawn { shape, size: 16 }
                    }
                    div { class: "flex-1 min-w-0",
                        p { class: "text-sm font-semibold text-txt-primary", {title} }
                        p { class: "text-xs text-txt-secondary mt-1 leading-relaxed", {body} }
                    }
                    button {
                        r#type: "button",
                        class: "shrink-0 -mt-1 -mr-1 p-1.5 rounded-lg text-txt-tertiary hover:text-txt-secondary hover:bg-tint/[0.06] transition-colors touch-hit",
                        "aria-label": texts.get("desktop:update.dismiss"),
                        onclick: move |_| later.call(()),
                        Drawn { shape: CLOSE, size: 16 }
                    }
                }
                div { class: "flex items-center gap-2 mt-3.5 pl-11",
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 text-xs font-medium rounded-lg bg-accent-primary hover:bg-accent-primary/80 text-white transition-colors touch:min-h-10",
                        onclick: move |_| upgrade(&*host),
                        if is_ready {
                            {texts.get("desktop:update.restartNow")}
                        } else {
                            {texts.get("desktop:update.download")}
                        }
                    }
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 text-xs font-medium rounded-lg text-txt-secondary hover:text-txt-primary hover:bg-tint/[0.06] transition-colors touch:min-h-10",
                        onclick: move |_| later.call(()),
                        {texts.get("desktop:update.later")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn version() -> String {
        "2.0.0".to_owned()
    }

    fn kind(way: UpdateWay, state: &UpdateState) -> Option<Kind> {
        Prompt::of(Some(way), state, &Dismissed::default()).map(|prompt| prompt.kind)
    }

    #[rstest]
    #[case::ready(UpdateState::Ready { version: version() }, Some(Kind::Ready))]
    #[case::by_hand(UpdateState::Available { version: version() }, Some(Kind::Available))]
    #[case::not_installed(
        UpdateState::Failed { version: Some(version()) },
        Some(Kind::Failed)
    )]
    #[case::not_found_out(UpdateState::Failed { version: None }, None)]
    #[case::on_its_way(
        UpdateState::Loading { version: version(), percent: 1, bytes_per_second: 1 },
        None
    )]
    #[case::the_newest(UpdateState::Newest, None)]
    #[case::looking(UpdateState::Checking, None)]
    fn somebody_only_hears_what_they_can_decide_about(
        #[case] state: UpdateState,
        #[case] expected: Option<Kind>,
    ) {
        assert_eq!(kind(UpdateWay::Own, &state), expected);
        // Where something else installs it, nobody has to decide anything.
        assert_eq!(kind(UpdateWay::Elsewhere, &state), None);
        assert_eq!(Prompt::of(None, &state, &Dismissed::default()), None);
    }

    #[rstest]
    #[case::looking(true, UpdateState::Checking, Some(Phase::Looking))]
    #[case::loading(
        true,
        UpdateState::Loading { version: version(), percent: 1, bytes_per_second: 1 },
        Some(Phase::Busy)
    )]
    #[case::installing(true, UpdateState::Ready { version: version() }, Some(Phase::Busy))]
    #[case::in_the_background(false, UpdateState::Checking, None)]
    #[case::later(false, UpdateState::Ready { version: version() }, None)]
    fn the_start_is_only_covered_while_it_waits(
        #[case] waits: bool,
        #[case] state: UpdateState,
        #[case] expected: Option<Phase>,
    ) {
        assert_eq!(Phase::of(waits, &state), expected);
    }

    #[test]
    fn no_restart_is_offered_that_would_do_nothing() {
        let ready = UpdateState::Ready { version: version() };
        assert_eq!(kind(UpdateWay::ByHand, &ready), Some(Kind::Available));
    }

    #[test]
    fn later_is_only_about_one_version() {
        let ready = UpdateState::Ready { version: version() };
        let is_said = |dismissed: &str| {
            let dismissed_version = Some(dismissed.to_owned());
            let dismissed = Dismissed { dismissed_version };
            Prompt::of(Some(UpdateWay::Own), &ready, &dismissed).is_some()
        };
        assert!(!is_said("2.0.0"));
        assert!(is_said("1.9.0"));
    }

    #[test]
    fn what_the_old_app_kept_still_counts() {
        let kept: Dismissed = serde_json::from_str(r#"{"dismissedVersion":"2.0.0"}"#).unwrap();
        assert_eq!(kept.dismissed_version, Some(version()));
        let nothing: Dismissed = serde_json::from_str(r#"{"dismissedVersion":null}"#).unwrap();
        assert_eq!(nothing, Dismissed::default());
    }
}
