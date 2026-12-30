//! Whether there is a newer version of the server, for its admins: asked for while they are
//! signed in, said once, and marked until they looked.

use std::time::Duration;

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use veyvox_client::api::Failure;
use veyvox_client::time::sleep;
use veyvox_protocol::admin::{UpdateState, UpdateStatus};

use crate::{
    account::{Account, Line, use_api, use_view},
    own::{Own, use_own},
    parts::{Tone, use_toasts},
    pocket::{Step, use_pocket},
    texts::use_texts,
    windows::{InstanceSection, SettingsTab, Window, use_windows},
};

const NAME: &str = "update-notice";
/// How long the server itself keeps what it found.
const AGAIN: Duration = Duration::from_hours(6);

/// What an admin was told already. Kept on this device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Told {
    /// The version whose page they opened.
    seen_version: Option<String>,
    /// The version there was a short message about.
    toast_shown_for: Option<String>,
}

/// The version an admin should hear about. A release alone is not enough: the server cannot
/// always say whether what it runs is older.
fn pending(status: &UpdateStatus) -> Option<&str> {
    if status.state != UpdateState::UpdateAvailable {
        return None;
    }
    status.latest.as_ref().map(|it| it.version.as_str())
}

/// The version, if it is another than the one somebody was told about.
fn news(status: Option<&UpdateStatus>, told: Option<&String>) -> Option<String> {
    let version = pending(status?)?;
    (told.map(String::as_str) != Some(version)).then(|| version.to_owned())
}

/// What is known about updates of the server.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Updates {
    status: Signal<Option<UpdateStatus>>,
    /// Why the last question had no answer. What was known before stays.
    failure: Signal<Option<Failure>>,
    told: Signal<Told>,
    /// The number of the last question. Only its answer counts.
    turn: Signal<u32>,
    is_admin: Memo<bool>,
    own: Signal<Own>,
    account: Account,
}

impl Updates {
    pub(crate) fn status(self) -> Option<UpdateStatus> {
        self.status.read().clone()
    }

    pub(crate) fn failure(self) -> Option<Failure> {
        self.failure.read().clone()
    }

    /// Whether something waits on the page about updates.
    pub(crate) fn has_news(self) -> bool {
        let told = self.told.read();
        (self.is_admin)() && news(self.status.read().as_ref(), told.seen_version.as_ref()).is_some()
    }

    /// Asks the server. `again` lets it look even if it did a moment ago.
    pub(crate) async fn load(mut self, again: bool) {
        let Some(api) = self.account.peek().clone() else {
            return;
        };
        let turn = *self.turn.peek() + 1;
        self.turn.set(turn);
        self.failure.set(None);
        let answer = api.update_status(again).await;
        if *self.turn.peek() != turn {
            return;
        }
        match answer {
            Ok(status) => self.status.set(Some(status)),
            Err(failure) => self.failure.set(Some(failure)),
        }
    }

    /// Somebody looks at the page about updates.
    pub(crate) fn see(self) {
        let version = news(
            self.status.read().as_ref(),
            self.told.peek().seen_version.as_ref(),
        );
        if version.is_some() {
            self.tell(|told| told.seen_version = version);
        }
    }

    fn tell(mut self, change: impl FnOnce(&mut Told)) {
        self.told.with_mut(change);
        self.own.peek().save(NAME, &*self.told.peek());
    }
}

pub(crate) fn use_updates() -> Updates {
    use_context()
}

/// Asks about updates for as long as an admin is signed in, for everything below.
pub(crate) fn use_updates_provider() {
    let own = use_own();
    let account = use_api();
    let me = use_view(|world| world.me().is_admin).unwrap_or_default();
    let is_admin = use_memo(use_reactive!(|me| me));
    let updates = use_context_provider(|| Updates {
        status: Signal::new(None),
        failure: Signal::new(None),
        told: Signal::new(own.load(NAME).unwrap_or_default()),
        turn: Signal::new(0),
        is_admin,
        own: Signal::new(own),
        account,
    });
    let line: Signal<Line> = use_context();
    // A server that was updated had to start anew, so every new connection is a reason to ask.
    use_resource(move || {
        let may_ask = is_admin() && line() == Line::Up;
        async move {
            if !may_ask {
                return;
            }
            loop {
                updates.load(false).await;
                sleep(AGAIN).await;
            }
        }
    });
}

/// Tells an admin once about each new version. Draws nothing itself.
#[component]
pub(crate) fn UpdateNotice() -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let windows = use_windows();
    let updates = use_updates();
    let pocket = use_pocket();
    let mut shown = use_signal(|| None);
    use_effect(move || {
        if !(updates.is_admin)() {
            return;
        }
        let told = updates.told.peek().toast_shown_for.clone();
        let Some(version) = news(updates.status.read().as_ref(), told.as_ref()) else {
            return;
        };
        let text = texts.fill("admin:updates.badge.toast", &[("version", &version)]);
        updates.tell(|told| told.toast_shown_for = Some(version));
        let id = toasts.keep(
            Tone::Info,
            text,
            texts.get("admin:updates.badge.toastAction"),
            Callback::new(move |()| {
                if pocket.is_used() {
                    pocket.open(Step::Instance(InstanceSection::Updates));
                } else {
                    windows.open(Window::Settings(SettingsTab::Instance));
                }
            }),
        );
        shown.set(Some(id));
    });
    // It opens a window of this account, so it goes with it.
    use_drop(move || {
        if let Some(id) = *shown.peek() {
            toasts.hide(id);
        }
    });
    rsx! {}
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_protocol::admin::{Build, Channel, Release, Unknown};

    use super::*;

    fn status(state: UpdateState, latest: Option<&str>) -> UpdateStatus {
        UpdateStatus {
            current: Build {
                version: "1.2.1".to_owned(),
                commit: None,
            },
            latest: latest.map(|version| Release {
                version: version.to_owned(),
                url: "https://example.com/release".to_owned(),
                published_at: String::new(),
            }),
            state,
            checked_at: Some(1),
            check_enabled: true,
            reason: latest.is_none().then_some(Unknown::Unreachable),
            channel: Channel::Prebuilt,
        }
    }

    #[rstest]
    #[case::newer(UpdateState::UpdateAvailable, Some("1.3.0"), Some("1.3.0"))]
    #[case::the_same(UpdateState::UpToDate, Some("1.2.1"), None)]
    #[case::cannot_be_compared(UpdateState::Unknown, Some("1.3.0"), None)]
    #[case::not_found(UpdateState::Unknown, None, None)]
    fn only_a_version_that_is_known_to_be_newer_is_news(
        #[case] state: UpdateState,
        #[case] latest: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let status = status(state, latest);
        assert_eq!(news(Some(&status), None).as_deref(), expected);
    }

    #[test]
    fn a_version_is_news_until_somebody_was_told_about_it() {
        let status = status(UpdateState::UpdateAvailable, Some("1.3.0"));
        let is_news = |told: &str| news(Some(&status), Some(&told.to_owned())).is_some();

        assert!(!is_news("1.3.0"));
        assert!(is_news("1.2.9"));
        assert_eq!(news(None, None), None);
    }

    #[test]
    fn what_was_kept_can_be_from_another_version() {
        let told: Told =
            serde_json::from_str(r#"{"seenVersion":"1.3.0","more":1}"#).unwrap_or_default();
        assert_eq!(told.seen_version.as_deref(), Some("1.3.0"));
        assert_eq!(told.toast_shown_for, None);
    }
}
