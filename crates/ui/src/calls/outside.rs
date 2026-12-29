//! The call while somebody does something else: what the system shows of it, and the camera,
//! which a phone turns off then.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_call::session::{Connection, Room, Session};
use veyvox_client::world::World;
use veyvox_domain::ids::ConversationId;

use super::use_phone;
use crate::{
    account::use_view,
    host::use_host,
    parts::use_toasts,
    system::OngoingCall,
    texts::{Texts, use_texts},
    watched::use_watched,
    wording::conversation_name,
};

/// What of a call is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    id: ConversationId,
    is_direct: bool,
    state: &'static str,
    is_muted: bool,
    can_mute: bool,
}

impl Call {
    /// From the moment somebody calls or joins, through every new connection. One that is only
    /// there to be tried again is over: nothing of it may hold the microphone.
    fn of(session: &Session) -> Option<Self> {
        if session.trouble().is_some() {
            return None;
        }
        let ring = session.ringing().map(|ring| Room {
            id: ring.id,
            is_direct: true,
        });
        let room = session.room().or(ring)?;
        let imposed = session.imposed();
        let is_imposed = imposed.is_muted || imposed.is_deafened;
        Some(Self {
            id: room.id,
            is_direct: room.is_direct,
            state: match session.connection() {
                Connection::Connected => "voice:status.connected",
                Connection::Reconnecting => "voice:status.reconnecting",
                Connection::None | Connection::Connecting => "voice:status.connecting",
            },
            is_muted: session.is_muted() || is_imposed,
            can_mute: !is_imposed,
        })
    }

    fn name(&self, world: &World, texts: Texts) -> Option<String> {
        if self.is_direct {
            let conversation = world.conversation(self.id)?;
            return Some(conversation_name(world, conversation, texts));
        }
        let (_, channel) = world.channel(self.id)?;
        Some(channel.name.clone())
    }
}

/// Lets the system show the call for as long as it goes on.
pub(crate) fn use_shown_call() {
    let host = use_host();
    let texts = use_texts();
    let phone = use_phone();
    let shown = use_view(move |world| {
        let call = Call::of(&phone.session().read())?;
        Some(OngoingCall {
            title: call.name(world, texts).unwrap_or_else(|| {
                texts.get(if call.is_direct {
                    "voice:status.dmCall"
                } else {
                    "voice:status.voiceCall"
                })
            }),
            text: texts.get(call.state),
            is_muted: call.is_muted,
            can_mute: call.can_mute,
            since_ms: world.calls().room(call.id).map(|room| room.since_ms),
        })
    })
    .flatten();
    let teller = Rc::clone(&host);
    use_effect(use_reactive!(|shown| teller.show_call(shown)));
    use_drop(move || host.show_call(None));
}

/// Turns the camera off when somebody leaves the app, where the system would stop it anyway:
/// the others would see a picture that stands still. It is theirs to turn it on again.
pub(crate) fn use_camera_pause() {
    let host = use_host();
    let phone = use_phone();
    let texts = use_texts();
    let toasts = use_toasts();
    let window = use_watched(|| host.window());
    let is_visible = use_memo(move || window.read().is_visible);
    let mut is_paused = use_hook(|| CopyValue::new(false));
    use_effect(move || {
        let is_visible = is_visible();
        if host.keeps_camera() {
            return;
        }
        let is_on = phone.session().peek().is_camera_on();
        if !is_visible && is_on {
            is_paused.set(true);
            phone.act(Session::toggle_camera);
        } else if is_visible && is_paused.replace(false) && phone.session().peek().room().is_some()
        {
            toasts.offer(
                texts.get("mobile:android.cameraPaused"),
                texts.get("voice:controls.cameraOn"),
                Callback::new(move |()| {
                    if !phone.session().peek().is_camera_on() {
                        phone.act(Session::toggle_camera);
                    }
                }),
            );
        }
    });
}
