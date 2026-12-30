//! Notifications, while the page is open and while it is closed.
//!
//! They come from a program of their own, `push-sw.js`, which also shows what the server
//! sends to a closed page: so one thing is shown once. See `docs/systems/push.md`.

use std::{cell::RefCell, rc::Rc, time::Duration};

use dioxus::prelude::*;
use futures_util::future::LocalBoxFuture;
use serde_json::json;
use veyvox_client::{api::PushAddress, time::timeout};
use veyvox_ui::{About, Call, Goal, Notice, Notices, Push, PushWords, Wait, Which};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::{
    MessageEvent, Notification, NotificationOptions, NotificationPermission, PushSubscription,
    PushSubscriptionOptionsInit, Response, ServiceWorkerRegistration, ServiceWorkerState, Window,
    js_sys::{Array, JSON, Reflect, Uint8Array},
};

use super::{Listener, begin, done, news::News, workers};

const WORKER: &str = "/push-sw.js";
/// No page is there: it answers nothing that a page asks for.
const SCOPE: &str = "/__push/";
/// Where the worker looks for its words.
const WORDS: (&str, &str) = ("veyvox-notification-strings", "/__push/strings.json");
const ICON: &str = "/icons/icon-192.png";
/// How long the worker may take to start.
const PATIENCE: Duration = Duration::from_secs(15);

type Registration = Rc<RefCell<Option<ServiceWorkerRegistration>>>;

/// The notifications of this page.
pub(super) struct Notifier {
    window: Window,
    news: Rc<News>,
    worker: Registration,
}

impl Notifier {
    pub(super) fn new(window: Window, news: Rc<News>) -> Self {
        Self {
            window,
            news,
            worker: Rc::default(),
        }
    }

    /// Hears of clicks on what the worker shows.
    pub(super) fn listen(&self) -> Result<(), JsValue> {
        let Some(workers) = workers::container(&self.window) else {
            return Ok(());
        };
        let news = Rc::clone(&self.news);
        Listener::new(&workers, "message", move |event: MessageEvent| {
            let message = event.data();
            if text(&message, "type").as_deref() == Some("veyvox-notification-click")
                && let Ok(data) = Reflect::get(&message, &"data".into())
                && let Some(goal) = goal(&data)
            {
                news.tell(Call::Open(goal));
            }
        })?
        .forever();
        Ok(())
    }

    /// Whether they are shown.
    pub(super) fn state(&self) -> Notices {
        let has_some = Reflect::has(&self.window, &"Notification".into()).unwrap_or(false);
        if has_some && self.window.is_secure_context() {
            return match Notification::permission() {
                NotificationPermission::Granted => Notices::Ready,
                NotificationPermission::Denied => Notices::Blocked,
                _ => Notices::Unasked,
            };
        }
        if self.needs_home_screen() {
            Notices::NeedsHomeScreen
        } else if self.window.is_secure_context() {
            Notices::Missing
        } else {
            Notices::NeedsHttps
        }
    }

    /// Phones and tablets by Apple have them only for a page on the home screen.
    fn needs_home_screen(&self) -> bool {
        let navigator = self.window.navigator();
        let agent = navigator.user_agent().unwrap_or_default();
        let is_ipad = agent.contains("Macintosh") && navigator.max_touch_points() > 1;
        let is_there = self.window.match_media("(display-mode: standalone)");
        let is_there = is_there.ok().flatten().is_some_and(|it| it.matches());
        (is_ipad
            || ["iPhone", "iPad", "iPod"]
                .iter()
                .any(|it| agent.contains(it)))
            && !is_there
    }

    pub(super) fn ask(&self) -> Wait<Notices> {
        let asked = (self.state() == Notices::Unasked).then(Notification::request_permission);
        let this = Self::new(self.window.clone(), Rc::clone(&self.news));
        Box::pin(async move {
            if let Some(Ok(asked)) = asked {
                // Whoever closes the question did not answer it.
                let _ = done(asked).await;
            }
            this.state()
        })
    }

    pub(super) fn show(&self, notice: &Notice) {
        if self.state() != Notices::Ready {
            return;
        }
        if let Err(error) = self.try_to_show(notice) {
            // Chrome on phones shows only those of a worker, which may not have started yet.
            tracing::debug!(?error, "a notification is not shown");
        }
    }

    fn try_to_show(&self, notice: &Notice) -> Result<(), JsValue> {
        let options = NotificationOptions::new();
        options.set_body(&notice.text);
        options.set_icon(ICON);
        options.set_tag(&tag(notice.about));
        options.set_require_interaction(matches!(notice.about, About::Call(_)));
        // Not every browser has it, and so `web-sys` does not.
        Reflect::set(&options, &"renotify".into(), &true.into())?;
        if let Some(worker) = &*self.worker.borrow() {
            options.set_data(&data(notice.about)?);
            let shown = worker.show_notification_with_options(&notice.title, &options)?;
            begin(async move {
                let _ = done(shown).await;
            });
            return Ok(());
        }
        let shown = Notification::new_with_options(&notice.title, &options)?;
        let (news, window) = (Rc::clone(&self.news), self.window.clone());
        let (goal, own) = (notice.about.goal(), shown.clone());
        let clicked = Closure::once_into_js(move || {
            let _ = window.focus();
            own.close();
            if let Some(goal) = goal {
                news.tell(Call::Open(goal));
            }
        });
        shown.set_onclick(Some(clicked.unchecked_ref()));
        Ok(())
    }

    /// Takes away those that the worker shows. Whatever this page showed itself goes with it.
    pub(super) fn withdraw(&self, which: Which) {
        let Some(worker) = self.worker.borrow().clone() else {
            return;
        };
        begin(async move {
            let gone = close(&worker, |data| read(data).is_some_and(|about| which(about))).await;
            if let Err(error) = gone {
                tracing::debug!(?error, "notifications stay");
            }
        });
    }

    /// How a server reaches this browser. `None` if it has no way for that.
    pub(super) fn push(&self) -> Option<Rc<dyn Push>> {
        let has_notices = Reflect::has(&self.window, &"Notification".into()).unwrap_or(false);
        workers::container(&self.window)?;
        let subscriber = Subscriber {
            window: self.window.clone(),
            worker: Rc::clone(&self.worker),
        };
        has_notices.then(|| Rc::new(subscriber) as Rc<dyn Push>)
    }
}

/// What comes before the person in the tag of their request.
const FRIEND: &str = "friend:";

/// Closes these of the notifications of a worker.
async fn close(
    worker: &ServiceWorkerRegistration,
    is_one: impl Fn(&JsValue) -> bool,
) -> Result<(), JsValue> {
    let shown: Array = done(worker.get_notifications()?).await?.dyn_into()?;
    for shown in shown.iter() {
        let shown: Notification = shown.unchecked_into();
        if is_one(&shown.data()) {
            shown.close();
        }
    }
    Ok(())
}

/// One takes the place of another with the same.
fn tag(about: About) -> String {
    match about {
        About::Message { conversation, .. } => format!("msg:{conversation}"),
        About::Call(id) => format!("call:{id}"),
        About::Friend(id) => format!("{FRIEND}{id}"),
        About::Update => "update".to_owned(),
        About::Test => "msg:test".to_owned(),
    }
}

/// What the worker knows of a notification: the same as if the server had sent it.
fn data(about: About) -> Result<JsValue, JsValue> {
    let data = match about {
        About::Message {
            conversation,
            space,
            id,
            is_mention,
        } => json!({
            "kind": "message",
            "id": id.to_string(),
            "channelId": conversation.to_string(),
            "spaceId": space.map(|it| it.to_string()),
            "isMention": is_mention,
        }),
        About::Call(id) => json!({ "kind": "incoming_call", "channelId": id.to_string() }),
        About::Friend(id) => json!({ "kind": "friend_request", "tag": format!("{FRIEND}{id}") }),
        About::Update | About::Test => json!({}),
    };
    JSON::parse(&data.to_string())
}

fn text(value: &JsValue, name: &str) -> Option<String> {
    Reflect::get(value, &name.into()).ok()?.as_string()
}

/// What a notification of the worker is about. `None` for something this page does not know.
fn read(data: &JsValue) -> Option<About> {
    let conversation = || text(data, "channelId")?.parse().ok();
    match text(data, "kind")?.as_str() {
        "message" => Some(About::Message {
            conversation: conversation()?,
            space: text(data, "spaceId").and_then(|it| it.parse().ok()),
            id: text(data, "id")?.parse().ok()?,
            is_mention: is_mention(data),
        }),
        "incoming_call" => Some(About::Call(conversation()?)),
        "friend_request" => {
            let tag = text(data, "tag")?;
            Some(About::Friend(tag.strip_prefix(FRIEND)?.parse().ok()?))
        }
        _ => None,
    }
}

/// The server does not say it.
fn is_mention(data: &JsValue) -> bool {
    let said = Reflect::get(data, &"isMention".into());
    said.is_ok_and(|said| said.is_truthy())
}

/// Where a click on a notification leads.
fn goal(data: &JsValue) -> Option<Goal> {
    if text(data, "kind").as_deref() == Some("friend_request") {
        return Some(Goal::Friends);
    }
    let conversation = text(data, "channelId")?.parse().ok()?;
    Some(Goal::Conversation(conversation))
}

struct Subscriber {
    window: Window,
    worker: Registration,
}

impl Push for Subscriber {
    fn subscribe(&self, key: Vec<u8>) -> Wait<Option<PushAddress>> {
        let (window, kept) = (self.window.clone(), Rc::clone(&self.worker));
        Box::pin(async move {
            let address = subscribe(&window, &kept, &key).await;
            address
                .inspect_err(|error| tracing::warn!(?error, "nothing reaches a closed page"))
                .ok()
        })
    }

    fn unsubscribe(&self) -> Wait<()> {
        let window = self.window.clone();
        let kept = self.worker.borrow_mut().take();
        Box::pin(async move {
            if let Err(error) = unsubscribe(&window, kept).await {
                tracing::warn!(?error, "this browser may still be sent something");
            }
        })
    }

    fn keep_words(&self, words: PushWords) {
        let window = self.window.clone();
        begin(async move {
            if let Err(error) = keep_words(&window, &words).await {
                tracing::debug!(?error, "a closed page tells everything in English");
            }
        });
    }
}

async fn subscribe(
    window: &Window,
    kept: &Registration,
    key: &[u8],
) -> Result<PushAddress, JsValue> {
    let workers = workers::container(window).ok_or("no workers")?;
    let worker = workers::register(&workers, WORKER, SCOPE).await?;
    timeout(PATIENCE, started(&worker))
        .await
        .map_err(|_| "the worker does not start")??;
    // From now on it shows what this page has to tell, also if nothing can be sent to it.
    kept.replace(Some(worker.clone()));

    let manager = worker.push_manager()?;
    let there = done(manager.get_subscription()?).await?;
    let mut subscription = there.dyn_into::<PushSubscription>().ok();
    if let Some(old) = subscription.take_if(|it| !is_made_with(it, key)) {
        done(old.unsubscribe()?).await?;
    }
    let subscription = if let Some(subscription) = subscription {
        subscription
    } else {
        let options = PushSubscriptionOptionsInit::new();
        options.set_user_visible_only(true);
        options.set_application_server_key(&Uint8Array::from(key));
        let asked = manager.subscribe_with_options(&options)?;
        done(asked).await?.dyn_into()?
    };
    let written = String::from(JSON::stringify(&subscription)?);
    serde_json::from_str(&written).map_err(|error| error.to_string().into())
}

/// Waits until a worker can show something.
fn started(worker: &ServiceWorkerRegistration) -> LocalBoxFuture<'_, Result<(), JsValue>> {
    Box::pin(async move {
        while worker.active().is_none() {
            let new = worker.installing().or_else(|| worker.waiting());
            let new = new.ok_or("the worker was refused")?;
            if workers::left(&new, new.state()).await? == ServiceWorkerState::Redundant {
                return Err("the worker was refused".into());
            }
        }
        Ok(())
    })
}

fn is_made_with(subscription: &PushSubscription, key: &[u8]) -> bool {
    let options = subscription.options();
    let used = options.application_server_key().ok().flatten();
    used.is_some_and(|used| Uint8Array::new(&used).to_vec() == key)
}

async fn unsubscribe(
    window: &Window,
    kept: Option<ServiceWorkerRegistration>,
) -> Result<(), JsValue> {
    let Some(workers) = workers::container(window) else {
        return Ok(());
    };
    let worker = if let Some(worker) = kept {
        worker
    } else {
        // It answers with the one for all pages if there is no other.
        let found = done(workers.get_registration_with_document_url(SCOPE)).await?;
        let Ok(worker) = found.dyn_into::<ServiceWorkerRegistration>() else {
            return Ok(());
        };
        if !worker.scope().ends_with(SCOPE) {
            return Ok(());
        }
        worker
    };
    close(&worker, |_| true).await?;
    let subscription = done(worker.push_manager()?.get_subscription()?).await?;
    if let Ok(subscription) = subscription.dyn_into::<PushSubscription>() {
        done(subscription.unsubscribe()?).await?;
    }
    done(worker.unregister()?).await?;
    Ok(())
}

async fn keep_words(window: &Window, words: &PushWords) -> Result<(), JsValue> {
    let words = json!({
        "attachmentOnly": words.attachment_only,
        "sticker": words.sticker,
        "callTitle": words.call_title,
        "callBody": words.call_body,
        "missedCallTitle": words.missed_call_title,
        "friendTitle": words.friend_title,
        "friendBody": words.friend_body,
    });
    let (store, address) = WORDS;
    let store: web_sys::Cache = done(window.caches()?.open(store)).await?.dyn_into()?;
    let answer = Response::new_with_opt_str(Some(&words.to_string()))?;
    answer.headers().set("Content-Type", "application/json")?;
    done(store.put_with_str(address, &answer)).await?;
    Ok(())
}
