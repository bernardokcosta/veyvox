//! Where in the app somebody is.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, SpaceId};

/// What is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The direct conversations, and maybe one of them.
    Home(Option<ConversationId>),
    /// A space, and maybe one of its channels.
    Space(SpaceId, Option<ConversationId>),
}

impl Place {
    /// The space that is open.
    pub(crate) const fn space(self) -> Option<SpaceId> {
        match self {
            Self::Space(id, _) => Some(id),
            Self::Home(_) => None,
        }
    }

    /// The channel or conversation that is open.
    pub(crate) const fn conversation(self) -> Option<ConversationId> {
        match self {
            Self::Space(_, id) | Self::Home(id) => id,
        }
    }
}

/// Where somebody is, to read and to go elsewhere.
pub(crate) fn use_place() -> Signal<Place> {
    use_context()
}

/// Where a conversation is, if it is known.
pub(crate) fn place_of(world: &World, id: ConversationId) -> Option<Place> {
    if let Some((_, channel)) = world.channel(id) {
        return Some(Place::Space(channel.space_id, Some(id)));
    }
    world.conversation(id).map(|_| Place::Home(Some(id)))
}

/// The same as [`settled`] where a space is a page of its own that shows its channels.
pub(crate) fn still_there(world: &World, there: Place) -> Place {
    match there {
        Place::Home(_) => settled(world, there, |_| None),
        Place::Space(id, channel) => match world.space(id) {
            Some(space) => Place::Space(
                id,
                channel.filter(|channel| space.channels.contains_key(channel)),
            ),
            None => Place::Home(None),
        },
    }
}

/// Where somebody ends up who goes `there`: not in a space or conversation that is gone,
/// and in a space at the channel that was open last, or its first.
pub(crate) fn settled(
    world: &World,
    there: Place,
    last: impl Fn(SpaceId) -> Option<ConversationId>,
) -> Place {
    match there {
        Place::Home(None) => there,
        Place::Home(Some(id)) if world.conversation(id).is_some() => there,
        Place::Home(Some(_)) => Place::Home(None),
        Place::Space(id, channel) => {
            let Some(space) = world.space(id) else {
                return Place::Home(None);
            };
            let is_there = |channel: &ConversationId| space.channels.contains_key(channel);
            let first = || {
                let mut sections = space.sections().into_iter();
                sections.find_map(|section| section.channels.first().map(|it| it.id))
            };
            let channel = channel.filter(is_there);
            let channel = channel.or_else(|| last(id).filter(is_there));
            Place::Space(id, channel.or_else(first))
        }
    }
}
