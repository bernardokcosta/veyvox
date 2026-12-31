//! What somebody is told about when it happens: a notification of the system, a sound, or
//! nothing.
//!
//! Everything that happens goes through [`Alert::of`], which knows the settings of spaces
//! and channels, who is not to be disturbed, and what somebody sees anyway. It only decides:
//! [`Alert::raise`] is the one place that does something about it.

mod asking;
mod opened;
mod pressed;
mod withdrawn;
mod words;

pub(crate) use self::{
    asking::use_question_about_notices,
    opened::{Opened, use_opened},
    pressed::{Pressed, use_pressed},
    withdrawn::use_withdrawal,
};
use veyvox_call::engine::Cue;
use veyvox_client::{session::Update, world::World};
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::{CallStatus, Message, MessageKind, ServerEvent, SystemEvent};

use crate::{
    calls::Phone,
    host::Host,
    settings::Settings,
    system::{About, Notice},
    texts::Texts,
};

/// Right after the start nothing is told: what comes then was there before.
const QUIET_MS: i64 = 1000;

/// What somebody looks at while something happens.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Scene {
    /// Whether the window is the one they use.
    pub(crate) has_attention: bool,
    /// The conversation in it.
    pub(crate) open: Option<ConversationId>,
    /// When everything was there for the first time.
    pub(crate) since_ms: Option<i64>,
    pub(crate) now_ms: i64,
}

/// How somebody is told about something that happened.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Alert {
    pub(crate) notice: Option<Notice>,
    /// Nothing for a call: that rings for as long as it does.
    pub(crate) cue: Option<Cue>,
}

impl Alert {
    /// How to tell about an update that `world` does not know yet, if it is worth it.
    pub(crate) fn of(
        update: &Update,
        world: &World,
        scene: Scene,
        settings: &Settings,
        texts: Texts,
    ) -> Option<Self> {
        let Update::Event(event) = update else {
            return None;
        };
        if scene.now_ms - scene.since_ms? < QUIET_MS || world.is_not_to_be_disturbed() {
            return None;
        }

        let mut alert = match &**event {
            ServerEvent::MessageCreated { message } | ServerEvent::DmMessageCreated { message } => {
                Self::of_message(message, world, scene, settings, texts)
            }
            ServerEvent::FriendRequestReceived { request } => {
                let user = request.user.as_ref()?;
                Self::with(words::friend_request(user, texts))
            }
            // One that is ringing already is not taken over by another.
            ServerEvent::DmCallIncoming {
                dm_channel_id,
                caller_name,
                ..
            } if world.calls().ringing().is_none() => {
                Self::with(words::call(*dm_channel_id, caller_name, texts))
            }
            _ => return None,
        };
        if scene.has_attention || settings.without_notices {
            alert.notice = None;
        }
        Some(alert).filter(|alert| *alert != Self::default())
    }

    fn with(notice: Notice) -> Self {
        Self {
            notice: Some(notice),
            cue: None,
        }
    }

    fn of_message(
        message: &Message,
        world: &World,
        scene: Scene,
        settings: &Settings,
        texts: Texts,
    ) -> Self {
        let is_seen = scene.has_attention && scene.open == Some(message.place.channel_id);
        let alerts = |every| !is_seen && world.alerts(message, every, scene.now_ms);
        // The call that rings has a notice of its own.
        let has_notice = alerts(false) && !is_ringing(message);
        Self {
            notice: has_notice.then(|| Notice {
                title: words::title(world, message, texts),
                text: words::text(world, message, texts),
                about: About::Message {
                    conversation: message.place.channel_id,
                    space: world
                        .channel(message.place.channel_id)
                        .map(|(it, _)| it.space.id),
                    id: message.id,
                    is_mention: world.is_meant(message),
                },
            }),
            cue: alerts(settings.every_message_sounds).then_some(Cue::Message),
        }
    }

    /// Tells.
    pub(crate) fn raise(self, host: &dyn Host, phone: &Phone) {
        if let Some(notice) = self.notice {
            host.notify(notice);
        }
        if let Some(cue) = self.cue {
            phone.cue(cue);
        }
    }
}

/// Whether this is the line that a call leaves while it rings.
fn is_ringing(message: &Message) -> bool {
    message.kind == MessageKind::System
        && matches!(
            event_of(message),
            Some(SystemEvent::CallHistory { status, .. }) if status == CallStatus::Ringing
        )
}

fn event_of(message: &Message) -> Option<SystemEvent> {
    serde_json::from_str(message.content.as_deref()?).ok()
}

#[cfg(test)]
pub(crate) mod tests;
