//! Notifications for people whose client is closed (Web Push).
//!
//! What happens is put into a queue, so that nothing waits for it. One task after the
//! other decides whom it concerns, by the same rule as the clients, and a few more send
//! it to the push services of their browsers.

mod alerts;
mod crypto;
mod outbox;
mod send;
mod subscriptions;
mod text;

use std::{
    collections::HashSet,
    sync::{Arc, OnceLock, Weak},
    time::Duration,
};

use serde_json::json;
use tokio::sync::mpsc;
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{Message, MessageKind};

pub(crate) use self::subscriptions::forget_everybody;
use self::{
    crypto::ServerKeys,
    outbox::{Delivery, Notification, Outbox},
};
use crate::{App, app::Parts, limits::Limit};

/// How much that happened waits to be looked at.
const MAX_HAPPENED: usize = 1000;

const DAY: Duration = Duration::from_hours(24);
const IN_A_SPACE: Delivery = Delivery {
    lifetime: DAY,
    is_urgent: false,
    replaces: true,
};
const DIRECT: Delivery = Delivery {
    is_urgent: true,
    ..IN_A_SPACE
};
const FRIEND: Delivery = Delivery {
    lifetime: Duration::from_hours(7 * 24),
    is_urgent: false,
    replaces: false,
};
/// A little shorter than it rings.
const RING: Delivery = Delivery {
    lifetime: Duration::from_secs(45),
    is_urgent: true,
    replaces: true,
};

/// Something people may want to be told.
#[derive(Debug)]
pub(crate) enum Happened {
    Message(Box<Message>),
    FriendRequest {
        to: UserId,
        from: UserId,
    },
    Call {
        id: ConversationId,
        caller: UserId,
        /// Who need not be told.
        declined: HashSet<UserId>,
        /// Whether it is over and nobody answered.
        is_missed: bool,
    },
}

/// What pushing needs.
pub(crate) struct Push {
    happened: mpsc::Sender<Happened>,
    outbox: Outbox,
    keys: OnceLock<ServerKeys>,
    /// Browsers somebody registers.
    registrations: Limit<UserId>,
}

impl Push {
    pub(crate) fn new() -> (Self, mpsc::Receiver<Happened>) {
        let (happened, queue) = mpsc::channel(MAX_HAPPENED);
        let push = Self {
            happened,
            outbox: Outbox::default(),
            keys: OnceLock::new(),
            registrations: Limit::new(20, 1.0 / 3.0),
        };
        (push, queue)
    }
}

/// Looks at what happened, one thing after another, as long as the app exists.
pub(crate) async fn look_at(parts: Weak<Parts>, mut queue: mpsc::Receiver<Happened>) {
    while let Some(happened) = queue.recv().await {
        let Some(app) = parts.upgrade().map(App::from) else {
            return;
        };
        if let Err(failure) = app.notify(happened).await {
            tracing::error!(%failure, "nobody can be notified");
        }
    }
}

impl App {
    /// Notifies whoever wants to know about a new message.
    pub fn push_message(&self, message: &Message) {
        // Lines of the system are for whoever looks at the conversation.
        if message.kind == MessageKind::User {
            self.push_later(|| Happened::Message(Box::new(message.clone())));
        }
    }

    /// Notifies whoever is called.
    pub fn push_incoming_call(&self, id: ConversationId, caller: UserId) {
        self.push_later(|| Happened::Call {
            id,
            caller,
            declined: HashSet::new(),
            is_missed: false,
        });
    }

    /// Notifies whoever was called and neither answered nor declined. That takes the
    /// place of the notification of the call.
    pub fn push_missed_call(&self, id: ConversationId, caller: UserId, declined: &HashSet<UserId>) {
        self.push_later(|| Happened::Call {
            id,
            caller,
            declined: declined.clone(),
            is_missed: true,
        });
    }

    /// Notifies somebody who is asked to be friends.
    pub fn push_friend_request(&self, to: UserId, from: UserId) {
        self.push_later(|| Happened::FriendRequest { to, from });
    }

    fn push_later(&self, happened: impl FnOnce() -> Happened) {
        if !self.settings.web_push {
            return;
        }
        if self.push.happened.try_send(happened()).is_err() {
            tracing::warn!("too much happens to notify everybody");
        }
    }

    async fn notify(&self, happened: Happened) -> crate::Result<()> {
        let app = self.clone();
        let found = self
            .store
            .read(move |connection| {
                let Some((people, notification)) = app.alert(connection, happened)? else {
                    return Ok(None);
                };
                let browsers = subscriptions::browsers_of(connection, &people)?;
                Ok::<_, crate::Failure>(Some((browsers, notification)))
            })
            .await?;

        if let Some((browsers, notification)) = found {
            self.push.outbox.put(browsers, &Arc::new(notification));
            self.send_waiting();
        }
        Ok(())
    }
}

/// About a call. One that is over has the same tag, so that it replaces the other.
fn about_call(id: ConversationId, caller: &str, is_missed: bool) -> Notification {
    let tag = format!("call:{id}");
    let kind = if is_missed {
        "missed_call"
    } else {
        "incoming_call"
    };
    Notification {
        json: json!({ "v": 1, "kind": kind, "tag": tag, "channelId": id, "callerName": caller })
            .to_string(),
        tag,
        delivery: if is_missed { IN_A_SPACE } else { RING },
    }
}
