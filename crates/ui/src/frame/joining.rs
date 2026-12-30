//! What a click on a voice channel does: it joins, or asks first, as somebody chose.

use std::time::Duration;

use dioxus::{core::Task, prelude::*};
use veyvox_client::time::sleep;
use veyvox_domain::ids::{ConversationId, SpaceId};

use crate::{
    account::use_view,
    calls::{CLICK_DELAY, Phone, use_call, use_phone},
    layers::{Confirm, Danger},
    place::{Place, use_place},
    texts::use_texts,
};

/// Decides what follows from clicks on the voice channels of a space.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Joining {
    space: SpaceId,
    phone: Phone,
    place: Signal<Place>,
    /// A click that can still become a double click.
    clicked: Signal<Option<(ConversationId, Task)>>,
    asked: Signal<Option<ConversationId>>,
}

pub(super) fn use_joining_provider(space: SpaceId) -> Joining {
    let phone = use_phone();
    let place = use_place();
    use_context_provider(|| Joining {
        space,
        phone,
        place,
        clicked: Signal::new(None),
        asked: Signal::new(None),
    })
}

pub(super) fn use_joining() -> Joining {
    use_context()
}

impl Joining {
    /// Joins, and shows the call. One that goes on already is only shown.
    fn join(mut self, id: ConversationId) {
        if !self.is_in(id) {
            self.phone.join(id);
        }
        self.place.set(Place::Space(self.space, Some(id)));
    }

    /// Whether the call of this channel goes on, or is about to.
    fn is_in(self, id: ConversationId) -> bool {
        let session = self.phone.session();
        let session = session.peek();
        session.room().is_some_and(|room| room.id == id) && session.trouble().is_none()
    }

    /// A voice channel was clicked. The second click of a double click joins at once, so the
    /// first has to wait for it before it asks.
    pub(super) fn click(mut self, id: ConversationId) {
        let before = self.clicked.take();
        if let Some((_, waiting)) = before {
            waiting.cancel();
        }
        let is_double = before.is_some_and(|(clicked, _)| clicked == id);
        let (asks, delay) = {
            let choices = self.phone.choices();
            let choices = choices.peek();
            (choices.asks_to_join, choices.click_delay)
        };
        if !asks || is_double || self.is_in(id) {
            self.join(id);
            return;
        }
        let delay = delay.clamp(*CLICK_DELAY.start(), *CLICK_DELAY.end());
        let waiting = spawn(async move {
            sleep(Duration::from_millis(delay.into())).await;
            self.clicked.set(None);
            self.asked.set(Some(id));
        });
        self.clicked.set(Some((id, waiting)));
    }
}

/// Asks whether somebody wants to join the channel they clicked, and says what they leave.
#[component]
pub(super) fn AskToJoin(joining: Joining) -> Element {
    let texts = use_texts();
    let mut asked = joining.asked;
    let name = use_view(move |world| {
        let (_, channel) = world.channel(asked()?)?;
        Some(channel.name.clone())
    });
    let room = use_call(veyvox_call::session::Session::room);
    let (Some(id), Some(name)) = (asked(), name.flatten()) else {
        return rsx! {};
    };
    let happens = match room {
        Some(room) if room.is_direct => "voice:joinConfirm.leaveCall",
        Some(room) if room.id != id => "voice:joinConfirm.leaveCurrentChannel",
        _ => "voice:joinConfirm.description",
    };
    rsx! {
        Confirm {
            title: texts.fill("voice:joinConfirm.title", &[("channel", &name)]),
            label: texts.get("voice:joinConfirm.confirm"),
            danger: Danger::None,
            onconfirm: move |()| {
                asked.set(None);
                joining.join(id);
            },
            onclose: move |()| asked.set(None),
            {texts.get(happens)}
        }
    }
}
