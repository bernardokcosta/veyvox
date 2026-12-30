use dioxus::prelude::*;
use veyvox_locale::Piece;

use super::page::{Page, Switch};
use crate::{
    account::use_api,
    app::{choose_server, use_stage},
    host::use_host,
    system::{Autostart, UpdateState, UpdateWay},
    texts::{Texts, use_texts},
    watched::use_watched,
};

const MEGABYTE: u64 = 1024 * 1024;

/// How the app is on this computer.
#[component]
pub(super) fn Desktop() -> Element {
    let texts = use_texts();
    rsx! {
        Page { title: texts.get("settings:desktop.title"),
            div { class: "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5 space-y-3",
                Start {}
                Version {}
                div { class: "border-t border-tint/[0.04]" }
                Server {}
            }
        }
    }
}

/// The server that the app is at, and how to choose another one.
#[component]
pub(super) fn Server() -> Element {
    let texts = use_texts();
    let api = use_api();
    let stage = use_stage();
    let server = api.read().as_ref().map(|api| api.origin().to_string());
    rsx! {
        div { class: "flex items-center justify-between",
            div { class: "min-w-0",
                div { class: "text-sm text-txt-primary font-medium truncate", {server.unwrap_or_default()} }
                div { class: "text-xs text-txt-tertiary mt-0.5",
                    {texts.get("settings:desktop.instance.current")}
                }
            }
            button {
                r#type: "button",
                class: "px-3 py-1.5 text-sm text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] rounded-lg transition-colors touch:min-h-10",
                onclick: move |_| choose_server(stage),
                {texts.get("settings:desktop.instance.change")}
            }
        }
    }
}

/// Whether the app starts with the computer. Nothing where it cannot.
#[component]
fn Start() -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut autostart = use_signal(|| None::<Autostart>);
    let mut is_busy = use_signal(|| false);
    let asked = host.clone();
    use_future(move || {
        let answer = asked.autostart();
        async move { autostart.set(answer.await) }
    });
    let change = use_callback(move |next: Autostart| {
        is_busy.set(true);
        let answer = host.set_autostart(next);
        spawn(async move {
            autostart.set(answer.await);
            is_busy.set(false);
        });
    });
    let Some(now) = autostart() else {
        return rsx! {};
    };
    rsx! {
        Switch {
            label: texts.get("settings:desktop.autoLaunch.openAtLogin.label"),
            hint: texts.get("settings:desktop.autoLaunch.openAtLogin.description"),
            is_on: now.is_on,
            is_off_limits: is_busy(),
            onchange: move |is_on| change.call(Autostart { is_on, ..now }),
        }
        Switch {
            label: texts.get("settings:desktop.autoLaunch.startMinimized.label"),
            hint: texts.get("settings:desktop.autoLaunch.startMinimized.description"),
            is_on: now.is_hidden,
            is_off_limits: is_busy() || !now.is_on,
            onchange: move |is_hidden| change.call(Autostart { is_hidden, ..now }),
        }
    }
}

/// What a button about an update does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Opens the page with the new versions.
    Download,
    /// Ends the app and starts the new one.
    Restart,
}

/// What there is to say about an update, and to do.
#[derive(Debug, Clone, PartialEq, Eq)]
struct News {
    key: &'static str,
    /// What the text is about, besides its numbers.
    version: Option<String>,
    color: &'static str,
    step: Option<Step>,
}

impl News {
    fn of(way: UpdateWay, state: &UpdateState) -> Self {
        const PLAIN: &str = "text-txt-tertiary";
        let say = |key, version: Option<&String>, color, step| Self {
            key,
            version: version.cloned(),
            color,
            step,
        };
        if way == UpdateWay::Elsewhere {
            return say("settings:desktop.updates.external", None, PLAIN, None);
        }
        match state {
            UpdateState::Unknown => say("settings:desktop.updates.idle", None, PLAIN, None),
            UpdateState::Checking => say("settings:desktop.updates.checking", None, PLAIN, None),
            UpdateState::Newest => say(
                "settings:desktop.updates.upToDate",
                None,
                "text-accent-mint",
                None,
            ),
            UpdateState::Loading {
                version,
                bytes_per_second,
                ..
            } => {
                let key = if *bytes_per_second > 0 {
                    "settings:desktop.updates.downloadingWithRate"
                } else {
                    "settings:desktop.updates.downloading"
                };
                say(key, Some(version), PLAIN, None)
            }
            UpdateState::Ready { version } if way == UpdateWay::Own => say(
                "settings:desktop.updates.readyToInstall",
                Some(version),
                PLAIN,
                Some(Step::Restart),
            ),
            UpdateState::Available { version } | UpdateState::Ready { version } => say(
                "settings:desktop.updates.available",
                Some(version),
                PLAIN,
                Some(Step::Download),
            ),
            UpdateState::Failed {
                version: Some(version),
            } => say(
                "settings:desktop.updates.installFailed",
                Some(version),
                "text-accent-rose",
                Some(Step::Download),
            ),
            UpdateState::Failed { version: None } => say(
                "settings:desktop.updates.checkFailed",
                None,
                "text-accent-rose",
                None,
            ),
        }
    }
}

/// How fast something is loaded: megabytes with one decimal, or kilobytes.
fn rate(texts: Texts, bytes_per_second: u64) -> String {
    let (key, value) = if bytes_per_second >= MEGABYTE {
        let tenths = u32::try_from(bytes_per_second * 10 / MEGABYTE).unwrap_or(u32::MAX);
        (
            "settings:desktop.updates.rateMegabytes",
            texts.tenths(f64::from(tenths) / 10.0),
        )
    } else {
        let kilobytes = (bytes_per_second + 512) / 1024;
        (
            "settings:desktop.updates.rateKilobytes",
            texts.number(kilobytes),
        )
    };
    texts.fill(key, &[("value", &value)])
}

/// Which version this is, and what is known about a newer one.
#[component]
pub(super) fn Version() -> Element {
    let texts = use_texts();
    let host = use_host();
    let state = use_watched(|| host.updates());
    let way = host.update_way();
    let version = host.version();
    let state = state();
    let page = state.page();
    let (percent, speed) = match &state {
        UpdateState::Loading {
            percent,
            bytes_per_second,
            ..
        } => (Some((*percent).min(100)), rate(texts, *bytes_per_second)),
        _ => (None, String::new()),
    };
    let news = way.map(|way| News::of(way, &state));
    let detail = news.as_ref().map(|news| {
        let version = news.version.clone().unwrap_or_default();
        let percent = texts.number(percent.unwrap_or_default().into());
        let values: [veyvox_locale::Value<'_>; 3] = [
            ("version", &version),
            ("percent", &percent),
            ("rate", &speed),
        ];
        texts.fill(news.key, &values)
    });
    let is_checking = state == UpdateState::Checking;
    let is_busy = is_checking || percent.is_some();
    let can_check = way.is_some_and(|way| way != UpdateWay::Elsewhere);
    let checking = host.clone();
    rsx! {
        div { class: "space-y-2.5",
            div { class: "flex items-center justify-between py-1",
                div { class: "flex-1 mr-4 min-w-0",
                    div { class: "text-sm text-txt-primary",
                        {texts.fill("settings:desktop.updates.versionLabel", &[("version", &version)])}
                    }
                    if let (Some(news), Some(detail)) = (&news, detail) {
                        div { class: "text-xs mt-0.5 {news.color}", {detail} }
                    }
                }
                div { class: "flex items-center gap-2 shrink-0",
                    if let Some(step) = news.as_ref().and_then(|news| news.step) {
                        button {
                            r#type: "button",
                            class: "px-3 py-1.5 text-sm font-medium text-white bg-accent-primary hover:bg-accent-primary/80 rounded-lg transition-colors touch:min-h-10",
                            onclick: move |_| match step {
                                Step::Download => host.open_link(&page),
                                Step::Restart => host.install_update(),
                            },
                            match step {
                                Step::Download => texts.get("settings:desktop.updates.download"),
                                Step::Restart => texts.get("settings:desktop.updates.restart"),
                            }
                        }
                    }
                    if can_check {
                        button {
                            r#type: "button",
                            class: "px-3 py-1.5 text-sm text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] rounded-lg transition-colors disabled:opacity-50 touch:min-h-10",
                            disabled: is_busy,
                            onclick: move |_| checking.check_for_update(),
                            if is_checking {
                                {texts.get("settings:desktop.updates.checkingShort")}
                            } else {
                                {texts.get("settings:desktop.updates.checkNow")}
                            }
                        }
                    }
                }
            }
            if let Some(percent) = percent {
                div {
                    role: "progressbar",
                    "aria-valuenow": "{percent}",
                    "aria-valuemin": "0",
                    "aria-valuemax": "100",
                    class: "h-1 rounded-full bg-tint/[0.06] overflow-hidden",
                    div {
                        class: "h-full bg-accent-primary transition-[width] duration-300",
                        style: "width:{percent}%",
                    }
                }
            }
            match way {
                Some(UpdateWay::ByHand) => rsx! {
                    p { class: "text-xs text-txt-tertiary leading-relaxed",
                        {texts.get("settings:desktop.updates.manualNote")}
                    }
                },
                Some(UpdateWay::Elsewhere) => rsx! {
                    p { class: "text-xs text-txt-tertiary leading-relaxed",
                        for piece in texts.pieces("settings:desktop.updates.externalNote", &[]) {
                            match piece {
                                Piece::Text(text) => rsx! {
                                    {text}
                                },
                                Piece::Tagged(_, text) => rsx! {
                                    code { {text} }
                                },
                                Piece::Break => rsx! {
                                    br {}
                                },
                            }
                        }
                    }
                },
                Some(UpdateWay::Own) | None => rsx! {},
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version() -> String {
        "2.0.0".to_owned()
    }

    #[test]
    fn a_new_version_is_installed_by_the_app_or_loaded_by_hand() {
        let ready = UpdateState::Ready { version: version() };

        let own = News::of(UpdateWay::Own, &ready);
        let by_hand = News::of(UpdateWay::ByHand, &ready);

        assert_eq!(own.step, Some(Step::Restart));
        assert_eq!(by_hand.step, Some(Step::Download));
    }

    #[test]
    fn whoever_updates_elsewhere_is_only_told_so() {
        let available = UpdateState::Available { version: version() };
        let news = News::of(UpdateWay::Elsewhere, &available);

        assert_eq!(news.key, "settings:desktop.updates.external");
        assert_eq!(news.step, None);
    }

    #[test]
    fn a_version_that_did_not_install_can_be_loaded_by_hand() {
        let failed = |version| News::of(UpdateWay::Own, &UpdateState::Failed { version });

        assert_eq!(failed(Some(version())).step, Some(Step::Download));
        assert_eq!(failed(None).step, None);
    }

    #[test]
    fn the_speed_is_only_said_when_it_is_known() {
        let loading = |bytes_per_second| {
            let state = UpdateState::Loading {
                version: version(),
                percent: 40,
                bytes_per_second,
            };
            News::of(UpdateWay::Own, &state).key
        };
        assert_eq!(loading(0), "settings:desktop.updates.downloading");
        assert_eq!(loading(1), "settings:desktop.updates.downloadingWithRate");
    }
}
