//! Who can see the channel that is open.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};

use crate::{
    account::{Account, use_view},
    place::use_place,
};

/// Who can see a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Viewers {
    /// The server was not asked yet.
    Unknown,
    /// There is no channel, or the server does not say.
    Everybody,
    Only(BTreeSet<UserId>),
}

/// What is known, and of which channel. That can be the one that was open before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sight {
    space: Option<SpaceId>,
    channel: Option<ConversationId>,
    viewers: Viewers,
}

impl Sight {
    /// Those who can see `channel`. `None` stands for everybody.
    pub(crate) fn of(&self, channel: ConversationId) -> Option<&BTreeSet<UserId>> {
        match &self.viewers {
            Viewers::Only(viewers) if self.channel == Some(channel) => Some(viewers),
            _ => None,
        }
    }

    /// Whom to list for the channel of `space` that is open. While another one is asked
    /// about, those of the one before.
    pub(crate) fn within(&self, space: SpaceId) -> &Viewers {
        if self.space == Some(space) {
            &self.viewers
        } else {
            &Viewers::Unknown
        }
    }
}

/// See [`use_viewers_provider`].
pub(crate) fn use_viewers() -> Signal<Sight> {
    use_context()
}

/// Asks who can see the channel that is open, and again after every change to its space.
/// What was there before stays until the answer comes.
pub(crate) fn use_viewers_provider() {
    let account: Account = use_context();
    let place = use_place();
    let mut sight = use_context_provider(|| {
        Signal::new(Sight {
            space: None,
            channel: None,
            viewers: Viewers::Unknown,
        })
    });
    let question = use_view(move |world| {
        let space = place().space()?;
        let channel = place().conversation();
        let channel = channel.filter(|channel| {
            let found = world.channel(*channel);
            found.is_some_and(|(home, _)| home.id() == space)
        });
        Some((space, channel, world.turn_of(space)))
    });
    let question = use_memo(use_reactive!(|question| question.flatten()));
    use_resource(move || {
        let (space, channel) =
            question().map_or((None, None), |(space, channel, _)| (Some(space), channel));
        let api = account.read().clone();
        async move {
            let answer = match (api, channel) {
                (Some(api), Some(channel)) => api.viewers(channel).await.ok(),
                _ => None,
            };
            let viewers = answer.map_or(Viewers::Everybody, |answer| {
                Viewers::Only(answer.user_ids.into_iter().collect())
            });
            let next = Sight {
                space,
                channel,
                viewers,
            };
            if *sight.peek() != next {
                sight.set(next);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_sees_another_channel_says_nothing_about_this_one() {
        let viewers = BTreeSet::from([UserId::new(1)]);
        let sight = Sight {
            space: Some(SpaceId::new(1)),
            channel: Some(ConversationId::new(10)),
            viewers: Viewers::Only(viewers.clone()),
        };
        assert_eq!(sight.of(ConversationId::new(10)), Some(&viewers));
        assert_eq!(sight.of(ConversationId::new(11)), None);
    }

    #[test]
    fn who_sees_a_channel_of_one_space_is_not_listed_in_another() {
        let sight = Sight {
            space: Some(SpaceId::new(1)),
            channel: None,
            viewers: Viewers::Everybody,
        };
        assert_eq!(sight.within(SpaceId::new(1)), &Viewers::Everybody);
        assert_eq!(sight.within(SpaceId::new(2)), &Viewers::Unknown);
    }
}
