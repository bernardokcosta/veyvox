//! Reaching somebody who closed the app: a server sends what happens by way of whoever made
//! their browser or phone. See `docs/systems/push.md`.
//!
//! An app that stays there when its window is closed needs none of this
//! ([`Host::push`] is `None`).

use std::{rc::Rc, time::Duration};

use dioxus::{core::spawn_forever, prelude::*};
use tokio::sync::watch;
use veyvox_client::{api::Api, time::timeout};

use crate::{
    account::use_api,
    calls::use_phone,
    host::{Host, use_host},
    settings::{Settings, use_settings},
    system::{Notices, Push, PushWords},
    texts::{Texts, use_texts},
    watched::use_watched,
};

/// The address that a server knows is kept under this name: whoever signs out has no time to
/// ask the browser for it.
const NAME: &str = "push-address";
/// A browser that cannot reach whoever made it may never answer.
const PATIENCE: Duration = Duration::from_secs(20);

/// Whether the server reaches this device while the app is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Reach {
    /// Nobody wants it, or it cannot be done here.
    #[default]
    Off,
    Active,
    /// Whoever runs the server turned it off.
    Disabled,
    /// The browser or whoever made it refused, or was not there.
    Failed,
}

/// Whether notifications are shown, for as long as somebody is signed in.
#[derive(Clone, Copy)]
pub(crate) struct Notifying {
    /// What the system says about them.
    pub(crate) notices: Signal<Notices>,
    pub(crate) reach: Signal<Reach>,
}

/// Whether this device shows notifications.
pub(crate) fn has_notices(notices: Notices, settings: &Settings) -> bool {
    notices == Notices::Ready && !settings.without_notices
}

/// Whether this device shows notifications, and how to change it.
pub(crate) fn use_notifying() -> Notifying {
    use_context()
}

/// Keeps the server able to reach this device while notifications are on, and ends that when
/// they are turned off.
pub(crate) fn use_notifying_provider() {
    let host = use_host();
    let settings = use_settings();
    let texts = use_texts();
    let phone = use_phone();
    let account = use_api();
    let window = use_watched(|| host.window());
    let mut notices = use_signal(|| host.notices());
    let reach = use_signal(Reach::default);
    use_context_provider(|| Notifying { notices, reach });

    // It can change at any time in the settings of the browser.
    let looker = Rc::clone(&host);
    use_effect(move || {
        window.read();
        let now = looker.notices();
        if *notices.peek() != now {
            notices.set(now);
        }
    });

    let Some(push) = use_hook(|| CopyValue::new(host.push())).peek().clone() else {
        return;
    };
    let is_on = use_memo(move || has_notices(notices(), &settings.read()));
    let words_push = Rc::clone(&push);
    use_effect(move || {
        if is_on() {
            let is_silent = phone.choices().read().effects_volume == 0;
            words_push.keep_words(words(texts, is_silent));
        }
    });

    let wanted = use_hook(|| CopyValue::new(watch::Sender::new(None::<Wanted>)));
    use_effect(move || {
        // A new password starts a new session, which has to register again.
        let api = account.read().clone();
        let is_on = is_on();
        if let Some(api) = api {
            wanted.peek().send_replace(Some(Wanted { api, is_on }));
        }
    });
    use_effect(move || {
        // Such as after a start without a network.
        if window.read().is_in_front && *reach.peek() == Reach::Failed {
            wanted.peek().send_modify(|_| {});
        }
    });
    use_future(move || {
        let (push, host) = (Rc::clone(&push), Rc::clone(&host));
        let wanted = wanted.peek().subscribe();
        follow(push, host, wanted, reach)
    });
}

/// What somebody wants now.
#[derive(Debug, Clone)]
struct Wanted {
    api: Api,
    is_on: bool,
}

/// Does what is wanted, one after the other.
async fn follow(
    push: Rc<dyn Push>,
    host: Rc<dyn Host>,
    mut wanted: watch::Receiver<Option<Wanted>>,
    mut reach: Signal<Reach>,
) {
    loop {
        let now = wanted.borrow_and_update().clone();
        match now {
            None => {}
            Some(Wanted { api, is_on: true }) => {
                // Whoever changes their mind does not wait for it.
                tokio::select! {
                    now = begin(&*push, &*host, &api) => reach.set(now),
                    _ = wanted.changed() => {
                        wanted.mark_changed();
                    }
                }
            }
            Some(Wanted { api, is_on: false }) => {
                reach.set(Reach::Off);
                end(&*push, &*host, Some(&api)).await;
            }
        }
        tokio::select! {
            changed = wanted.changed() => if changed.is_err() {
                break;
            },
            () = push.changed() => wanted.mark_changed(),
        }
    }
}

/// Lets the server reach this device. It can be done again at any time.
async fn begin(push: &dyn Push, host: &dyn Host, api: &Api) -> Reach {
    let key = match api.push_key().await {
        Ok(Some(key)) => key,
        Ok(None) => {
            // Nothing can arrive any more.
            push.unsubscribe().await;
            host.save(NAME, String::new());
            return Reach::Disabled;
        }
        Err(_) => return Reach::Failed,
    };
    let Ok(Some(address)) = timeout(PATIENCE, push.subscribe(key)).await else {
        return Reach::Failed;
    };
    // Before the server knows it: whoever signs out meanwhile has to name it.
    host.save(NAME, address.endpoint.clone());
    match api.register_push(&address).await {
        Ok(()) => Reach::Active,
        Err(_) => Reach::Failed,
    }
}

/// Ends that. The server hears it first, for as long as it knows who says it.
async fn end(push: &dyn Push, host: &dyn Host, api: Option<&Api>) {
    let address = host.load(NAME).filter(|it| !it.is_empty());
    if let Some(address) = address {
        host.save(NAME, String::new());
        if let Some(api) = api {
            // Whoever is not reached learns it when it sends something the next time.
            let _ = api.forget_push(&address).await;
        }
    }
    push.unsubscribe().await;
}

/// Nobody is signed in here any more: nothing of the account is shown from now on.
pub(crate) fn leave(host: &Rc<dyn Host>, api: Option<Api>) {
    if let Some(push) = host.push() {
        let host = Rc::clone(host);
        spawn_forever(async move { end(&*push, &*host, api.as_ref()).await });
    }
}

fn words(texts: Texts, is_silent: bool) -> PushWords {
    // The name is put in later.
    let name: [(&str, &dyn std::fmt::Display); 1] = [("name", &"{{name}}")];
    PushWords {
        is_silent,
        attachment_only: texts.get("chat:notification.attachmentOnly"),
        sticker: texts.get("chat:stickers.sticker"),
        call_title: texts.get("voice:incomingCall.notificationTitle"),
        call_body: texts.fill("voice:incomingCall.notificationBody", &name),
        missed_call_title: texts.get("voice:history.status.missed"),
        friend_title: texts.get("social:notification.requestTitle"),
        friend_body: texts.fill("social:notification.requestBody", &name),
    }
}
