//! What the call is called, and the buttons that both the bar and the screen of it have.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, SpaceId};

use super::shapes;
use crate::{
    account::use_view,
    calls::use_call,
    texts::{Texts, use_texts},
    wording::conversation_name,
};

/// What there is to know about the place of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) id: ConversationId,
    pub(super) name: String,
    /// Not for a direct call.
    pub(super) space: Option<(SpaceId, String)>,
}

impl Place {
    fn of(world: &World, id: ConversationId, texts: Texts) -> Self {
        if let Some((space, channel)) = world.channel(id) {
            return Self {
                id,
                name: channel.name.clone(),
                space: Some((space.space.id, space.space.name.clone())),
            };
        }
        let conversation = world.conversation(id);
        let name = conversation.map(|it| conversation_name(world, it, texts));
        Self {
            id,
            name: name.unwrap_or_else(|| texts.get("voice:status.dmCall")),
            space: None,
        }
    }
}

/// Where the call is that this client is in, or that rings at the others.
pub(super) fn use_place_of_call() -> Option<Place> {
    let texts = use_texts();
    let id = use_call(|session| {
        let room = session.room().map(|room| room.id);
        room.or_else(|| session.ringing().map(|ring| ring.id))
    });
    let id = use_memo(use_reactive!(|id| id));
    use_view(move |world| Some(Place::of(world, id()?, texts))).flatten()
}

/// An icon of lines for something that can be off, and then is crossed out.
#[component]
pub(super) fn Crossing(shape: &'static str, is_off: bool, size: u32) -> Element {
    rsx! {
        svg {
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.5",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            path { d: shape }
            if is_off {
                path { d: shapes::CROSS }
            }
        }
    }
}
