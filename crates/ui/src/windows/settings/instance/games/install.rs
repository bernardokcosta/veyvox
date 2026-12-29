//! Installing a game: first the server reads what it is, then an admin agrees to it.

use dioxus::prelude::*;
use reqwest::Url;
use veyvox_protocol::games::{
    Decisions, InstallPreview, InstallRequest, InstalledGame, OptionalPermission,
};

use super::{
    Alert,
    access::{DirectSwitch, Permissions},
};
use crate::{
    account::use_api,
    layers::{Confirm, Danger},
    parts::{Spinner, Tone, use_toasts},
    texts::use_texts,
};

use super::super::parts::Line;

const WARNING: &str = "M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008H12v-.008z";

fn is_address(text: &str) -> bool {
    Url::parse(text).is_ok_and(|address| matches!(address.scheme(), "http" | "https"))
}

/// A manifest that somebody was shown.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    manifest_url: String,
    preview: InstallPreview,
}

impl Shown {
    fn offers_direct(&self) -> bool {
        let optional = &self.preview.optional_permissions;
        optional.contains(&OptionalPermission::RealtimeDirect)
    }

    /// Installs exactly this manifest. What nobody was asked about is not decided.
    fn agreed(&self, is_direct: bool) -> InstallRequest {
        let mut decisions = Decisions::new();
        if self.offers_direct() {
            decisions.insert(OptionalPermission::RealtimeDirect, is_direct);
        }
        InstallRequest {
            manifest_url: self.manifest_url.clone(),
            manifest_hash: Some(self.preview.manifest_hash.clone()),
            optional_permissions: decisions,
        }
    }
}

#[component]
pub(super) fn Install(ondone: Callback<InstalledGame>) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    let mut address = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_reading = use_signal(|| false);
    let mut is_installing = use_signal(|| false);
    let mut is_direct = use_signal(|| false);
    let mut shown = use_signal(|| None::<Shown>);
    let is_busy = is_reading() || is_installing();

    let read = use_callback(move |()| {
        let manifest_url = address.peek().trim().to_owned();
        let api = account.peek().clone().filter(|_| !*is_reading.peek());
        let Some(api) = api.filter(|_| !manifest_url.is_empty()) else {
            return;
        };
        if !is_address(&manifest_url) {
            problem.set(Some(texts.get("admin:games.add.invalidUrl")));
            return;
        }
        is_reading.set(true);
        problem.set(None);
        spawn(async move {
            match api.preview_game(&manifest_url).await {
                Ok(preview) => {
                    is_direct.set(false);
                    shown.set(Some(Shown {
                        manifest_url,
                        preview,
                    }));
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_reading.set(false);
        });
    });
    let install = move |()| {
        let (Some(api), Some(agreed)) = (account.peek().clone(), shown.peek().clone()) else {
            return;
        };
        is_installing.set(true);
        spawn(async move {
            match api.install_game(&agreed.agreed(is_direct())).await {
                Ok(game) => {
                    address.set(String::new());
                    toasts.show(
                        Tone::Success,
                        texts.fill("admin:games.add.installedToast", &[("name", &game.name)]),
                    );
                    ondone.call(game);
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_installing.set(false);
            shown.set(None);
        });
    };
    let label = texts.get("admin:games.add.manifestLabel");
    let button = if is_installing() {
        "admin:games.add.installing"
    } else {
        "admin:games.add.submit"
    };
    rsx! {
        div { class: "rounded-xl bg-tint/[0.025] border border-tint/[0.06] p-4 space-y-3",
            div { class: "text-sm font-medium text-txt-primary", {texts.get("admin:games.add.title")} }
            div { class: "space-y-1.5",
                div { class: "block text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider",
                    {label.clone()}
                }
                div { class: "flex flex-wrap gap-2",
                    Line {
                        value: address(),
                        name: label,
                        placeholder: texts.get("admin:games.add.manifestPlaceholder"),
                        is_wrong: problem().is_some(),
                        is_off_limits: is_busy,
                        class: "input-standard flex-1 min-w-0",
                        onchange: move |text| {
                            address.set(text);
                            problem.set(None);
                        },
                        onenter: read,
                    }
                    button {
                        r#type: "button",
                        class: "inline-flex items-center justify-center gap-2 px-4 py-2 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-medium transition-colors disabled:opacity-50 shrink-0 touch:min-h-10",
                        disabled: is_busy || address.read().trim().is_empty(),
                        onclick: move |_| read.call(()),
                        if is_busy {
                            Spinner { size: 14 }
                        }
                        span { {texts.get(button)} }
                    }
                }
            }
            if let Some(text) = problem() {
                Alert { text }
            }
            div { class: "rounded-lg bg-accent-amber/10 border border-accent-amber/20 px-3 py-2 text-xs text-txt-secondary flex items-start gap-2",
                svg {
                    class: "w-4 h-4 text-accent-amber flex-shrink-0 mt-0.5",
                    width: "16",
                    height: "16",
                    view_box: "0 0 24 24",
                    fill: "none",
                    stroke: "currentColor",
                    stroke_width: "1.75",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                    path { d: WARNING }
                }
                span { {texts.get("admin:games.add.trustNotice")} }
            }
            if let Some(manifest) = shown() {
                Agree {
                    manifest,
                    is_direct: is_direct(),
                    is_busy: is_installing(),
                    ondirect: move |is_on| is_direct.set(is_on),
                    onconfirm: install,
                    onclose: move |()| shown.set(None),
                }
            }
        }
    }
}

/// What the game is and asks for.
#[component]
fn Agree(
    manifest: Shown,
    is_direct: bool,
    is_busy: bool,
    ondirect: Callback<bool>,
    onconfirm: Callback<()>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let offers_direct = manifest.offers_direct();
    let game = manifest.preview;
    let signed = if game.signed {
        "admin:games.install.signed"
    } else {
        "admin:games.install.unsigned"
    };
    rsx! {
        Confirm {
            title: texts.fill(
                "admin:games.install.title",
                &[("name", &game.name), ("version", &game.version)],
            ),
            label: texts.get("admin:games.add.submit"),
            danger: Danger::None,
            is_busy,
            onconfirm,
            onclose,
            div { class: "space-y-3",
                div { {texts.fill("admin:games.list.byAuthor", &[("author", &game.author)])} }
                if game.permissions.is_empty() {
                    div { {texts.get("admin:games.install.nothing")} }
                } else {
                    div { class: "space-y-1",
                        div { {texts.get("admin:games.install.asks")} }
                        Permissions { permissions: game.permissions }
                    }
                }
                if offers_direct {
                    DirectSwitch {
                        name: game.name,
                        is_allowed: is_direct,
                        is_off_limits: is_busy,
                        onchange: ondirect,
                    }
                }
                div { {texts.get(signed)} }
                div { class: "text-xs text-txt-tertiary", {texts.get("admin:games.add.trustNotice")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("https://example.com/game/manifest.json", true)]
    #[case("http://192.0.2.1:8080/manifest.json", true)]
    #[case::elsewhere("file:///manifest.json", false)]
    #[case::no_scheme("example.com/manifest.json", false)]
    #[case::nothing("https://", false)]
    fn only_a_web_address_is_sent(#[case] text: &str, #[case] expected: bool) {
        assert_eq!(is_address(text), expected);
    }

    #[test]
    fn only_what_somebody_was_asked_about_is_decided() {
        let shown = |optional: BTreeSet<OptionalPermission>| Shown {
            manifest_url: "https://example.com/manifest.json".to_owned(),
            preview: InstallPreview {
                id: "dice".to_owned(),
                name: "Dice".to_owned(),
                version: "1.0.0".to_owned(),
                description: String::new(),
                author: "Alice".to_owned(),
                permissions: BTreeSet::new(),
                optional_permissions: optional,
                signed: true,
                manifest_hash: "abc".to_owned(),
            },
        };
        let direct = OptionalPermission::RealtimeDirect;

        let plain = shown(BTreeSet::new()).agreed(true);
        assert_eq!(plain.optional_permissions, Decisions::new());
        assert_eq!(plain.manifest_hash.as_deref(), Some("abc"));

        let asked = shown(BTreeSet::from([direct])).agreed(false);
        assert_eq!(
            asked.optional_permissions,
            Decisions::from([(direct, false)])
        );
    }
}
